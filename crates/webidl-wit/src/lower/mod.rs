//! Lowering resolved WebIDL definitions to the WIT model.

mod callbacks;
mod casts;
mod overloads;
mod promises;
mod unions;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use callbacks::{CALLBACKS, CallbackItems, Class};
use overloads::OverloadSet;
use promises::{PROMISE, PromiseType, promise_union};
use unions::{BUFFER_TYPEDEFS, Note, is_union};

use crate::Options;
use crate::diag::Diagnostics;
use crate::features::Features;
use crate::idl::{self, Argument, Defs, ExtAttrs, Member, MemberKind, Special};
use crate::names::{self, Case, Item, Name, Scope};
use crate::wit::{self, Func, FuncKind};

/// Prelude definitions for the ECMAScript `object` and `any` types.
const OBJECT: &str = "Object";
const JS_VALUE: &str = "JsValue";
/// The interface imported as `wasm:js/cast`.
const CAST: &str = "cast";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pos {
    Param,
    Result,
}

#[derive(Clone, Copy, Debug, Default)]
struct Usage {
    param: bool,
    result: bool,
}

impl Usage {
    fn add(&mut self, pos: Pos) -> bool {
        let flag = match pos {
            Pos::Param => &mut self.param,
            Pos::Result => &mut self.result,
        };
        !std::mem::replace(flag, true)
    }

    fn positions(self) -> impl Iterator<Item = Pos> {
        [(self.param, Pos::Param), (self.result, Pos::Result)]
            .into_iter()
            .filter_map(|(used, pos)| used.then_some(pos))
    }
}

/// Dictionaries, enums and callback types reachable from emitted signatures.
#[derive(Default)]
struct Uses {
    dictionaries: BTreeMap<String, Usage>,
    enums: BTreeMap<String, Usage>,
    callbacks: BTreeSet<String>,
    /// Promise resources, by label.
    promises: BTreeMap<String, PromiseType>,
    /// The `on-rejected` class, if any promise is used.
    rejected: Option<Class>,
}

/// Why a WebIDL type can't be lowered (yet).
#[derive(Clone, Debug)]
enum Unsupported {
    Undefined,
    Symbol,
    Promise,
    Union,
    Callbacks,
    Callback(String, Box<Unsupported>),
    CallbackShape(&'static str),
    AsyncSequence,
    RecordParam,
    BufferResult(String),
    BufferParam(String),
    SharedArrayBuffer,
    NotExposed(String),
    Unknown(String),
    RecursiveDictionary(String),
    EmptyDictionary(String),
    UnionConflict(String),
    Dictionary(String, Box<Unsupported>),
}

impl Unsupported {
    fn kind(&self) -> &'static str {
        match self {
            Unsupported::Dictionary(_, inner) | Unsupported::Callback(_, inner) => inner.kind(),
            Unsupported::Undefined => "undefined",
            Unsupported::Symbol => "symbol",
            Unsupported::Promise => "promise",
            Unsupported::Union => "union",
            Unsupported::Callbacks | Unsupported::CallbackShape(_) => "callback",
            Unsupported::AsyncSequence => "async-sequence",
            Unsupported::RecordParam => "record-param",
            Unsupported::BufferResult(_)
            | Unsupported::BufferParam(_)
            | Unsupported::SharedArrayBuffer => "buffer",
            Unsupported::NotExposed(_) => "not-exposed",
            Unsupported::Unknown(_) => "unknown-type",
            Unsupported::RecursiveDictionary(_) => "recursive-dictionary",
            Unsupported::EmptyDictionary(_) => "empty-dictionary",
            Unsupported::UnionConflict(_) => "union-conflict",
        }
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unsupported::Undefined => write!(f, "`undefined` is only supported as a return type"),
            Unsupported::Symbol => write!(f, "`symbol` is unsupported"),
            Unsupported::Promise => write!(f, "promises need the `promises` feature"),
            Unsupported::Union => write!(f, "unions need the `unions` feature"),
            Unsupported::UnionConflict(c) => write!(f, "returned union: {c}"),
            Unsupported::Callbacks => write!(f, "callbacks need the `callbacks` feature"),
            Unsupported::Callback(n, inner) => write!(f, "callback `{n}`: {inner}"),
            Unsupported::CallbackShape(reason) => f.write_str(reason),
            Unsupported::AsyncSequence => write!(f, "`async_sequence` is unsupported"),
            Unsupported::RecordParam => {
                write!(f, "`record<K, V>` params read an empty object (JS-API gap)")
            }
            Unsupported::BufferResult(n) => {
                write!(f, "returned `{n}` needs the buffer resource form")
            }
            Unsupported::BufferParam(n) => {
                write!(f, "no list lowers to the `{n}` that params expect")
            }
            Unsupported::SharedArrayBuffer => write!(f, "`SharedArrayBuffer` is unsupported"),
            Unsupported::NotExposed(n) => write!(f, "`{n}` isn't exposed to this global"),
            Unsupported::Unknown(n) => write!(f, "unknown type `{n}`"),
            Unsupported::RecursiveDictionary(n) => write!(f, "dictionary `{n}` is recursive"),
            Unsupported::EmptyDictionary(n) => {
                write!(f, "dictionary `{n}` has no representable fields")
            }
            Unsupported::Dictionary(n, inner) => write!(f, "dictionary `{n}`: {inner}"),
        }
    }
}

struct Signature {
    params: Vec<(String, wit::Type)>,
    result: wit::Type,
    marks: Vec<(idl::Type, Pos)>,
}

/// A lowered function, plus the WebIDL types it uses so we can mark
/// dictionaries and enums once it's kept.
struct Lowered {
    item: String,
    func: Func,
    marks: Vec<(idl::Type, Pos)>,
}

struct Lower<'a> {
    defs: &'a Defs,
    features: Features,
    max_variadic: usize,
    global_names: Vec<String>,
    /// Emitted resources, by WebIDL name.
    resources: BTreeMap<String, Name>,
    error: String,
    /// Union definitions by name, registered as types are lowered.
    unions: RefCell<BTreeMap<String, Vec<(String, wit::Type)>>>,
    /// Names that two structurally different unions lowered to.
    union_conflicts: RefCell<BTreeSet<String>>,
    /// Callback classes, by WebIDL callback name.
    classes: BTreeMap<String, Result<Class, Unsupported>>,
    /// Labels of the promise resources lowered so far.
    promise_labels: RefCell<BTreeSet<String>>,
}

pub fn lower(
    defs: &Defs,
    global: &str,
    options: Options,
    diags: &mut Diagnostics,
) -> Option<wit::Package> {
    let features = options.features;
    let Some(global_names) = defs
        .interfaces
        .get(global)
        .and_then(|i| i.ext.list("Global"))
    else {
        diags.error(
            "unknown-global",
            global,
            "no interface with a [Global] attribute has this name",
        );
        return None;
    };
    let mut lower = Lower {
        defs,
        features,
        max_variadic: options.max_variadic,
        global_names,
        resources: BTreeMap::new(),
        error: String::new(),
        unions: RefCell::default(),
        union_conflicts: RefCell::default(),
        classes: BTreeMap::new(),
        promise_labels: RefCell::default(),
    };
    let mut global_scope = Scope::default();
    if features.promises {
        global_scope.insert(Item::Plain(PROMISE));
    }
    for (name, interface) in &defs.interfaces {
        if !lower.exposed(&interface.ext) {
            continue;
        }
        if interface.ext.has("LegacyNoInterfaceObject") {
            diags.dropped(
                "no-interface-object",
                name,
                "a resource import needs an interface object",
            );
            continue;
        }
        if interface.ext.has("LegacyNamespace") {
            diags.dropped(
                "legacy-namespace",
                name,
                "[LegacyNamespace] interfaces aren't supported yet",
            );
            continue;
        }
        if interface.ext.has("LegacyFactoryFunction") {
            diags.dropped(
                "legacy-factory-function",
                name,
                "[LegacyFactoryFunction] isn't emitted",
            );
        }
        let label = names::observable(name, Case::Pascal);
        if !global_scope.insert(Item::Plain(&label.label)) {
            diags.dropped(
                "name-conflict",
                name,
                format!("`{}` conflicts with another name", label.label),
            );
            continue;
        }
        lower.resources.insert(name.clone(), label);
    }
    let Some(error) = lower.resources.get("Error") else {
        diags.error(
            "missing-prelude",
            "Error",
            "the prelude's `Error` interface isn't exposed",
        );
        return None;
    };
    lower.error = error.label.clone();
    if features.callbacks {
        lower.lower_classes();
    }

    let mut uses = Uses::default();
    let mut global_interface = wit::Interface {
        name: "global".into(),
        ..Default::default()
    };
    let mut scope = wit::Interface {
        name: "scope".into(),
        ..Default::default()
    };
    let mut scope_names = Scope::default();

    let mut resources = BTreeMap::new();
    for (name, label) in &lower.resources {
        let interface = &defs.interfaces[name];
        let (lowered, docs) = lower.members(name, &interface.members, diags);
        let parent = interface
            .parent
            .as_ref()
            .and_then(|p| match lower.resources.get(p) {
                Some(p) => Some(p.label.clone()),
                None => {
                    diags.warning(
                        "missing-parent",
                        name,
                        format!("parent `{p}` isn't emitted"),
                    );
                    None
                }
            });
        let mut resource = wit::Resource {
            name: label.label.clone(),
            external_id: label.external_id.clone(),
            parent: parent.filter(|_| features.subtyping),
            members: Vec::new(),
            docs,
        };
        for l in &lowered {
            if global_scope.insert(member_item(&label.label, &l.func)) {
                lower.keep(&mut uses, l, diags);
                resource.members.push(l.func.clone());
            } else {
                diags.dropped(
                    "name-conflict",
                    &l.item,
                    format!("`{}` conflicts with another name", l.func.name),
                );
            }
        }
        if name == global {
            for l in lowered {
                if l.func.kind.is_static() || l.func.kind == FuncKind::Constructor {
                    continue;
                }
                if scope_names.insert(plain_item(&l.func)) {
                    uses.mark_all(&lower, &l.marks);
                    scope.funcs.push(l.func);
                } else {
                    diags.dropped(
                        "name-conflict",
                        &l.item,
                        format!("`{}` conflicts with another name in scope", l.func.name),
                    );
                }
            }
            scope.docs = resource.docs.clone();
        }
        resources.insert(name.clone(), resource);
    }
    if !features.subtyping {
        lower.copy_inherited(&mut resources, &mut global_scope, diags);
    }
    global_interface
        .types
        .extend(resources.into_values().map(wit::TypeDef::Resource));

    let mut cast = wit::Interface {
        name: CAST.into(),
        ..Default::default()
    };
    let mut cast_names = Scope::default();
    for name in lower.resources.keys() {
        for f in lower.casts(name) {
            if cast_names.insert(plain_item(&f)) {
                cast.funcs.push(f);
            } else {
                diags.error(
                    "name-conflict",
                    name,
                    format!("cast `{}` conflicts with another name", f.name),
                );
            }
        }
    }

    let mut namespaces = Vec::new();
    for (name, namespace) in &defs.namespaces {
        if !lower.exposed(&namespace.ext) {
            continue;
        }
        let (lowered, docs) = lower.members(name, &namespace.members, diags);
        let mut interface = wit::Interface {
            name: names::unobservable(name),
            docs,
            ..Default::default()
        };
        let mut names = Scope::default();
        for l in lowered {
            if names.insert(plain_item(&l.func)) {
                lower.keep(&mut uses, &l, diags);
                interface.funcs.push(l.func);
            } else {
                diags.dropped(
                    "name-conflict",
                    &l.item,
                    format!("`{}` conflicts with another name", l.func.name),
                );
            }
        }
        namespaces.push((name.clone(), interface, names));
    }

    uses.propagate(&lower);
    lower.dictionaries(&uses, &mut global_interface, &mut global_scope, diags);
    lower.enums(&uses, &mut global_interface, &mut global_scope, diags);
    for p in uses.promises.values() {
        // `promise` is reserved up front.
        if p.label != PROMISE && !global_scope.insert(Item::Plain(&p.label)) {
            diags.error(
                "name-conflict",
                &p.label,
                format!("promise resource `{}` conflicts with another name", p.label),
            );
            continue;
        }
        global_interface
            .types
            .push(wit::TypeDef::Resource(lower.promise_resource(p)));
    }
    let callbacks = lower.callback_items(&uses, &mut global_scope, diags);
    // The guest's classes, as an interface so `use_types` can process them.
    let mut exports_block = wit::Interface::default();
    let mut exports_names = Scope::default();
    let mut class_labels = BTreeSet::new();
    let mut callbacks_import = None;
    if let Some(CallbackItems {
        import,
        exports,
        labels,
    }) = callbacks
    {
        for r in &exports {
            exports_names.insert(Item::Plain(&r.name));
        }
        exports_block.types = exports.into_iter().map(wit::TypeDef::Resource).collect();
        class_labels = labels;
        callbacks_import = Some(import);
    }

    // Unions are registered while lowering, including for members that were
    // later dropped, so only emit the referenced ones.
    let mut referenced = BTreeSet::new();
    let namespace_interfaces = namespaces.iter().map(|(_, i, _)| i);
    for i in [&global_interface, &scope, &exports_block]
        .into_iter()
        .chain(namespace_interfaces)
    {
        interface_refs(i, &mut referenced);
    }
    for conflict in lower.union_conflicts.borrow().iter() {
        diags.error(
            "union-name",
            conflict,
            "two different unions lower to this name",
        );
    }
    for (name, cases) in lower.referenced_unions(referenced) {
        if !global_scope.insert(Item::Plain(&name)) {
            diags.error(
                "name-conflict",
                &name,
                format!("union `{name}` conflicts with another name"),
            );
            continue;
        }
        global_interface.types.push(wit::TypeDef::Union {
            name,
            cases,
            docs: Vec::new(),
        });
    }

    let mut global_refs = BTreeSet::new();
    interface_refs(&global_interface, &mut global_refs);
    let global_classes: Vec<_> = global_refs
        .into_iter()
        .filter(|n| class_labels.contains(n))
        .map(|n| (n, None))
        .collect();
    if !global_classes.is_empty() {
        global_interface.uses.push(wit::Use {
            interface: CALLBACKS.into(),
            names: global_classes,
        });
    }

    let mut imports = vec![
        wit::WorldItem {
            name: None,
            external_id: None,
            interface: "global".into(),
        },
        wit::WorldItem {
            name: Some("scope".into()),
            external_id: Some("wasm:js/global".into()),
            interface: "scope".into(),
        },
    ];
    use_types(&mut scope, &mut scope_names, &class_labels);
    let mut interfaces = vec![global_interface, scope];
    for (name, mut interface, mut names) in namespaces {
        use_types(&mut interface, &mut names, &class_labels);
        imports.push(wit::WorldItem {
            name: Some(interface.name.clone()),
            external_id: Some(format!("wasm:js/global/{name}")),
            interface: interface.name.clone(),
        });
        interfaces.push(interface);
    }
    if let Some(import) = callbacks_import {
        imports.push(wit::WorldItem {
            name: None,
            external_id: None,
            interface: CALLBACKS.into(),
        });
        interfaces.push(import);
    }
    if !cast.funcs.is_empty() {
        use_types(&mut cast, &mut cast_names, &class_labels);
        imports.push(wit::WorldItem {
            name: None,
            external_id: None,
            interface: CAST.into(),
        });
        interfaces.push(cast);
    }
    // `call` signatures name the imported classes, which the exported
    // classes shadow, so those get aliased.
    use_types(&mut exports_block, &mut exports_names, &class_labels);
    let export_resources = exports_block
        .types
        .into_iter()
        .map(|t| match t {
            wit::TypeDef::Resource(r) => r,
            _ => unreachable!("the exports block only has resources"),
        })
        .collect();

    Some(wit::Package {
        name: "wasm:js".into(),
        interfaces,
        world: wit::World {
            name: names::unobservable(global),
            imports,
            uses: exports_block.uses,
            export_resources,
        },
    })
}

/// Adds a `use` for every type `interface` references, from `callbacks` for
/// the callback classes in `class_labels` and `global` otherwise. Types whose
/// names conflict with the interface's own names are aliased.
fn use_types(interface: &mut wit::Interface, scope: &mut Scope, class_labels: &BTreeSet<String>) {
    let mut referenced = BTreeSet::new();
    interface_refs(interface, &mut referenced);
    let mut renames = HashMap::new();
    let mut uses: BTreeMap<&str, Vec<(String, Option<String>)>> = BTreeMap::new();
    for name in referenced {
        let source = if class_labels.contains(&name) {
            CALLBACKS
        } else {
            "global"
        };
        let names = uses.entry(source).or_default();
        if scope.insert(Item::Plain(&name)) {
            names.push((name, None));
            continue;
        }
        let alias = (0..)
            .map(|i| {
                if i == 0 {
                    format!("{name}-type")
                } else {
                    format!("{name}-type{i}")
                }
            })
            .find(|alias| scope.insert(Item::Plain(alias)))
            .unwrap();
        renames.insert(name.clone(), alias.clone());
        names.push((name, Some(alias)));
    }
    let members = interface.types.iter_mut().flat_map(|t| match t {
        wit::TypeDef::Resource(r) => r.members.as_mut_slice(),
        _ => &mut [],
    });
    for f in members.chain(&mut interface.funcs) {
        for t in f.params.iter_mut().map(|(_, t)| t).chain(&mut f.result) {
            rename_types(t, &renames);
        }
    }
    interface
        .uses
        .extend(uses.into_iter().map(|(source, names)| wit::Use {
            interface: source.into(),
            names,
        }));
}

/// Every type name `interface` references.
fn interface_refs(interface: &wit::Interface, out: &mut BTreeSet<String>) {
    let func_refs = |f: &Func, out: &mut BTreeSet<String>| {
        for t in f.params.iter().map(|(_, t)| t).chain(&f.result) {
            referenced_types(t, out);
        }
    };
    for f in &interface.funcs {
        func_refs(f, out);
    }
    for t in &interface.types {
        match t {
            wit::TypeDef::Resource(r) => {
                for f in &r.members {
                    func_refs(f, out);
                }
            }
            wit::TypeDef::Record { fields: types, .. }
            | wit::TypeDef::Union { cases: types, .. } => {
                for (_, t) in types {
                    referenced_types(t, out);
                }
            }
            wit::TypeDef::Enum { .. } | wit::TypeDef::Alias { .. } => {}
        }
    }
}

fn referenced_types(t: &wit::Type, out: &mut BTreeSet<String>) {
    match t {
        wit::Type::List(t) | wit::Type::Option(t) => referenced_types(t, out),
        wit::Type::Result(ok, err) => {
            for t in [ok, err].into_iter().flatten() {
                referenced_types(t, out);
            }
        }
        wit::Type::Map(k, v) => {
            referenced_types(k, out);
            referenced_types(v, out);
        }
        wit::Type::Named(n) | wit::Type::Borrow(n) => {
            out.insert(n.clone());
        }
        _ => {}
    }
}

fn rename_types(t: &mut wit::Type, renames: &HashMap<String, String>) {
    match t {
        wit::Type::List(t) | wit::Type::Option(t) => rename_types(t, renames),
        wit::Type::Result(ok, err) => {
            for t in [ok, err].into_iter().flatten() {
                rename_types(t, renames);
            }
        }
        wit::Type::Map(k, v) => {
            rename_types(k, renames);
            rename_types(v, renames);
        }
        wit::Type::Named(n) | wit::Type::Borrow(n) => {
            if let Some(alias) = renames.get(n) {
                *n = alias.clone();
            }
        }
        _ => {}
    }
}

/// The strong-uniqueness name of a member of `resource`.
fn member_item<'a>(resource: &'a str, f: &'a Func) -> Item<'a> {
    if let Some(suffix) = &f.overload {
        let name = match f.kind {
            FuncKind::Constructor => "[constructor]",
            _ => &f.name,
        };
        return Item::Overload {
            resource: Some(resource),
            name,
            suffix,
        };
    }
    match f.kind {
        FuncKind::Constructor => Item::Constructor(resource),
        FuncKind::Set | FuncKind::StaticSet => Item::Member {
            resource,
            name: &f.name,
            set: true,
        },
        _ => Item::Member {
            resource,
            name: &f.name,
            set: false,
        },
    }
}

/// The strong-uniqueness name of a function outside a resource.
fn plain_item(f: &Func) -> Item<'_> {
    match (&f.overload, &f.kind) {
        (Some(suffix), _) => Item::Overload {
            resource: None,
            name: &f.name,
            suffix,
        },
        (None, FuncKind::Set) => Item::Set(&f.name),
        (None, _) => Item::Plain(&f.name),
    }
}

fn option(t: wit::Type) -> wit::Type {
    match t {
        wit::Type::Option(_) => t,
        t => wit::Type::Option(Box::new(t)),
    }
}

fn to_string(owner: &str) -> Lowered {
    Lowered {
        item: format!("{owner}.toString"),
        func: Func {
            name: "to-string".into(),
            external_id: None,
            overload: None,
            kind: FuncKind::Func,
            params: Vec::new(),
            result: Some(wit::Type::String),
            docs: Vec::new(),
        },
        marks: Vec::new(),
    }
}

impl Uses {
    fn mark_all(&mut self, lower: &Lower<'_>, marks: &[(idl::Type, Pos)]) {
        for (t, pos) in marks {
            self.mark(lower, t, *pos);
        }
    }

    /// Records the dictionaries, enums, callbacks and promise classes `t`
    /// references directly. Returns whether anything new was recorded.
    fn mark(&mut self, lower: &Lower<'_>, t: &idl::Type, pos: Pos) -> bool {
        use idl::Type as T;
        match t {
            T::Sequence(t) | T::FrozenArray(t) | T::ObservableArray(t) | T::Nullable(t) => {
                self.mark(lower, t, pos)
            }
            T::Record(k, v) => self.mark(lower, k, pos) | self.mark(lower, v, pos),
            // Cases a param union dropped don't mark anything.
            T::Union(members) => members
                .iter()
                .filter(|m| lower.ty(m, pos).is_ok())
                .fold(false, |changed, m| self.mark(lower, m, pos) | changed),
            T::Named(n) if lower.defs.dictionaries.contains_key(n) => {
                self.dictionaries.entry(n.clone()).or_default().add(pos)
            }
            T::Named(n) if lower.defs.enums.contains_key(n) => {
                self.enums.entry(n.clone()).or_default().add(pos)
            }
            T::Named(n) if lower.classes.get(n).is_some_and(Result::is_ok) => {
                self.callbacks.insert(n.clone())
            }
            T::Promise(t) => match pos {
                Pos::Param => self.mark(lower, &promise_union(t), pos),
                Pos::Result => self.mark_promise(lower, t),
            },
            T::PromiseHandle(t) => self.mark_promise(lower, t),
            T::Named(n) => match lower.defs.typedefs.get(n) {
                Some(t) => self.mark(lower, t, pos),
                None => false,
            },
            _ => false,
        }
    }

    /// Records the promise resource for `Promise<t>`, plus `promise` (which
    /// `then` returns) and the `rejected` class.
    fn mark_promise(&mut self, lower: &Lower<'_>, t: &idl::Type) -> bool {
        let mut changed = false;
        for t in [t, &idl::Type::Undefined] {
            if let Ok(p) = lower.promise_type(t) {
                changed |= self.promises.insert(p.label.clone(), p).is_none();
            }
        }
        if self.rejected.is_none()
            && let Ok(class) = lower.rejected()
        {
            self.rejected = Some(class);
            changed = true;
        }
        changed
    }

    /// Marks everything reachable through dictionary fields and class
    /// signatures.
    fn propagate(&mut self, lower: &Lower<'_>) {
        loop {
            let mut changed = false;
            for (name, usage) in self.dictionaries.clone() {
                for member in lower.flatten(&name) {
                    for pos in usage.positions() {
                        if lower.ty(&member.ty, pos).is_ok() {
                            changed |= self.mark(lower, &member.ty, pos);
                        }
                    }
                }
            }
            let callbacks = self
                .callbacks
                .iter()
                .filter_map(|name| lower.classes[name].as_ref().ok());
            let marks: Vec<_> = callbacks
                .chain(self.promises.values().map(|p| &p.fulfilled))
                .chain(&self.rejected)
                .flat_map(|c| c.marks.clone())
                .collect();
            for (t, pos) in marks {
                changed |= self.mark(lower, &t, pos);
            }
            if !changed {
                break;
            }
        }
    }
}

impl Lower<'_> {
    /// Without subtyping, copies each ancestor's members (except
    /// constructors) into its descendants. JS finds them through the
    /// prototype chain. A property the descendant redeclares shadows the
    /// whole inherited property, accessor pairs included.
    fn copy_inherited(
        &self,
        resources: &mut BTreeMap<String, wit::Resource>,
        scope: &mut Scope,
        diags: &mut Diagnostics,
    ) {
        let own: BTreeMap<String, Vec<Func>> = resources
            .iter()
            .map(|(name, r)| (name.clone(), r.members.clone()))
            .collect();
        for (name, resource) in resources.iter_mut() {
            let mut next = self.defs.interfaces[name].parent.as_deref();
            while let Some(parent) = next {
                for f in own.get(parent).into_iter().flatten() {
                    let shadowed = resource
                        .members
                        .iter()
                        .any(|m| m.name == f.name && m.kind.is_static() == f.kind.is_static());
                    if f.kind == FuncKind::Constructor || shadowed {
                        continue;
                    }
                    if scope.insert(member_item(&resource.name, f)) {
                        resource.members.push(f.clone());
                    } else {
                        diags.dropped(
                            "name-conflict",
                            format!("{name}.{} (inherited from {parent})", f.name),
                            format!("`{}` conflicts with another name", f.name),
                        );
                    }
                }
                next = self
                    .defs
                    .interfaces
                    .get(parent)
                    .and_then(|i| i.parent.as_deref());
            }
        }
    }

    /// Records the dictionaries and enums a kept function uses, and reports
    /// the cases its param unions dropped.
    fn keep(&self, uses: &mut Uses, l: &Lowered, diags: &mut Diagnostics) {
        uses.mark_all(self, &l.marks);
        for (t, pos) in &l.marks {
            self.report_unions(&l.item, t, *pos, diags);
            if *pos == Pos::Result {
                self.report_any(&l.item, t, diags);
            }
        }
    }

    /// Warns about a returned `any`, since `js-value` has no case for
    /// booleans and bigints.
    fn report_any(&self, item: &str, t: &idl::Type, diags: &mut Diagnostics) {
        if self.has_any(t) {
            diags.warning(
                "any-result",
                item,
                "a returned boolean or bigint `any` traps, or never reaches a promise's callback",
            );
        }
    }

    /// Whether `t` contains `any`, including what a promise resolves to but
    /// not counting dictionary fields.
    fn has_any(&self, t: &idl::Type) -> bool {
        use idl::Type as T;
        match t {
            T::Any => true,
            T::Sequence(t)
            | T::FrozenArray(t)
            | T::ObservableArray(t)
            | T::Nullable(t)
            | T::Promise(t) => self.has_any(t),
            T::Record(_, t) => self.has_any(t),
            T::Union(ts) => ts.iter().any(|t| self.has_any(t)),
            T::Named(n) => self.defs.typedefs.get(n).is_some_and(|t| self.has_any(t)),
            _ => false,
        }
    }

    fn report_unions(&self, item: &str, t: &idl::Type, pos: Pos, diags: &mut Diagnostics) {
        let mut notes = Vec::new();
        self.union_notes(t, pos, &mut notes);
        for note in notes {
            match note {
                Note::Dropped(n) => diags.dropped("union-case", item, n),
                Note::Lossy(n) => diags.warning("union-lossy", item, n),
            }
        }
    }

    fn exposed(&self, ext: &ExtAttrs) -> bool {
        ext.exposure()
            .is_some_and(|e| e.includes(&self.global_names))
    }

    fn member_exposed(&self, member: &Member) -> bool {
        member
            .exposure
            .as_ref()
            .is_none_or(|e| e.includes(&self.global_names))
    }

    fn error_type(&self) -> Option<Box<wit::Type>> {
        Some(Box::new(wit::Type::Named(self.error.clone())))
    }

    /// Dictionary members with inherited members first.
    fn flatten(&self, name: &str) -> Vec<&idl::DictionaryMember> {
        let mut chain = Vec::new();
        let mut next = Some(name);
        while let Some(name) = next {
            let Some(d) = self.defs.dictionaries.get(name) else {
                break;
            };
            chain.push(d);
            next = d.parent.as_deref();
        }
        chain.iter().rev().flat_map(|d| &d.members).collect()
    }

    /// Whether `t` contains the dictionary `target`, directly or through
    /// other dictionaries' members.
    fn reaches(&self, t: &idl::Type, target: &str, seen: &mut HashSet<String>) -> bool {
        use idl::Type as T;
        match t {
            T::Sequence(t) | T::FrozenArray(t) | T::ObservableArray(t) | T::Nullable(t) => {
                self.reaches(t, target, seen)
            }
            T::Record(k, v) => self.reaches(k, target, seen) || self.reaches(v, target, seen),
            T::Union(ts) => ts.iter().any(|t| self.reaches(t, target, seen)),
            T::Named(n) if n == target => true,
            T::Named(n) if self.defs.dictionaries.contains_key(n) => {
                seen.insert(n.clone())
                    && self
                        .flatten(n)
                        .iter()
                        .any(|m| self.reaches(&m.ty, target, seen))
            }
            T::Named(n) => self
                .defs
                .typedefs
                .get(n)
                .is_some_and(|t| self.reaches(t, target, seen)),
            _ => false,
        }
    }

    fn ty(&self, t: &idl::Type, pos: Pos) -> Result<wit::Type, Unsupported> {
        self.ty_in(t, pos, &mut Vec::new())
    }

    fn ty_in(
        &self,
        t: &idl::Type,
        pos: Pos,
        stack: &mut Vec<String>,
    ) -> Result<wit::Type, Unsupported> {
        use idl::Type as T;
        Ok(match t {
            T::Any => self.named(JS_VALUE, pos, stack)?,
            T::Undefined => return Err(Unsupported::Undefined),
            T::Boolean => wit::Type::Bool,
            T::Byte => wit::Type::S8,
            T::Octet => wit::Type::U8,
            T::Short => wit::Type::S16,
            T::UnsignedShort => wit::Type::U16,
            T::Long => wit::Type::S32,
            T::UnsignedLong => wit::Type::U32,
            T::LongLong | T::UnsignedLongLong => wit::Type::F64,
            T::Float => wit::Type::F32,
            T::Double => wit::Type::F64,
            T::BigInt => wit::Type::S64,
            T::DOMString | T::USVString | T::ByteString => wit::Type::String,
            T::Object => self.named(OBJECT, pos, stack)?,
            T::Symbol => return Err(Unsupported::Symbol),
            T::Sequence(t) | T::FrozenArray(t) | T::ObservableArray(t) => {
                wit::Type::List(Box::new(self.ty_in(t, pos, stack)?))
            }
            T::AsyncSequence(_) => return Err(Unsupported::AsyncSequence),
            T::Record(_, _) if pos == Pos::Param => return Err(Unsupported::RecordParam),
            T::Record(k, v) => wit::Type::Map(
                Box::new(self.ty_in(k, pos, stack)?),
                Box::new(self.ty_in(v, pos, stack)?),
            ),
            T::Promise(t) => self.promise(t, pos, stack)?,
            T::PromiseHandle(t) => self.promise_handle(t, pos)?,
            T::Union(_) => self.union(t, None, pos, stack)?.ty,
            T::Nullable(t) => option(self.ty_in(t, pos, stack)?),
            T::Named(n) => self.named(n, pos, stack)?,
        })
    }

    fn named(
        &self,
        name: &str,
        pos: Pos,
        stack: &mut Vec<String>,
    ) -> Result<wit::Type, Unsupported> {
        let scalar = |t| Ok(wit::Type::List(Box::new(t)));
        match name {
            _ if BUFFER_TYPEDEFS.contains(&name) => {
                return match pos {
                    Pos::Param => scalar(wit::Type::U8),
                    Pos::Result => Err(Unsupported::BufferResult(name.into())),
                };
            }
            "Int8Array" => return scalar(wit::Type::S8),
            "Uint8Array" => return scalar(wit::Type::U8),
            "Int16Array" => return scalar(wit::Type::S16),
            "Uint16Array" => return scalar(wit::Type::U16),
            "Int32Array" => return scalar(wit::Type::S32),
            "Uint32Array" => return scalar(wit::Type::U32),
            "Float32Array" => return scalar(wit::Type::F32),
            "Float64Array" => return scalar(wit::Type::F64),
            "BigInt64Array" => return scalar(wit::Type::S64),
            "BigUint64Array" => return scalar(wit::Type::U64),
            // No list lowers to these, but results convert through the
            // iterable path.
            "Uint8ClampedArray" | "Float16Array" if pos == Pos::Param => {
                return Err(Unsupported::BufferParam(name.into()));
            }
            "Uint8ClampedArray" => return scalar(wit::Type::U8),
            "Float16Array" => return scalar(wit::Type::F32),
            "SharedArrayBuffer" => return Err(Unsupported::SharedArrayBuffer),
            "WindowProxy" => return self.named("Window", pos, stack),
            _ => {}
        }
        if let Some(r) = self.resources.get(name) {
            return Ok(match pos {
                Pos::Param => wit::Type::Borrow(r.label.clone()),
                Pos::Result => wit::Type::Named(r.label.clone()),
            });
        }
        if self.defs.interfaces.contains_key(name) {
            return Err(Unsupported::NotExposed(name.into()));
        }
        if self.defs.dictionaries.contains_key(name) {
            if stack.iter().any(|n| n == name) {
                return Err(Unsupported::RecursiveDictionary(name.into()));
            }
            stack.push(name.into());
            let result = self.check_dictionary(name, pos, stack);
            let has_fields = self.has_fields(name, pos, stack);
            stack.pop();
            result.map_err(|e| Unsupported::Dictionary(name.into(), Box::new(e)))?;
            if !has_fields {
                return Err(Unsupported::EmptyDictionary(name.into()));
            }
            return Ok(wit::Type::Named(names::unobservable(name)));
        }
        if self.defs.enums.contains_key(name) {
            return Ok(wit::Type::Named(names::unobservable(name)));
        }
        if let Some(t) = self.defs.typedefs.get(name) {
            if is_union(t) {
                return Ok(self.union(t, Some(name), pos, stack)?.ty);
            }
            return self.ty_in(t, pos, stack);
        }
        if self.defs.callbacks.contains_key(name)
            || self.defs.callback_interfaces.contains_key(name)
        {
            return self.callback(name, pos);
        }
        Err(Unsupported::Unknown(name.into()))
    }

    /// A dictionary is usable if all its required members are. Optional
    /// members that can't be lowered are dropped instead.
    fn check_dictionary(
        &self,
        name: &str,
        pos: Pos,
        stack: &mut Vec<String>,
    ) -> Result<(), Unsupported> {
        for member in self.flatten(name).into_iter().filter(|m| m.required) {
            if names::exact(&member.name, Case::Camel).is_none() {
                return Err(Unsupported::Unknown(format!(
                    "{name}.{} (unrepresentable field name)",
                    member.name
                )));
            }
            self.ty_in(&member.ty, pos, stack)?;
        }
        Ok(())
    }

    /// Whether the dictionary `name` lowers to a record with at least one
    /// field. The component model has no empty records.
    fn has_fields(&self, name: &str, pos: Pos, stack: &mut Vec<String>) -> bool {
        self.flatten(name).iter().any(|m| {
            names::exact(&m.name, Case::Camel).is_some()
                && !self.reaches(&m.ty, name, &mut HashSet::new())
                && self.ty_in(&m.ty, pos, stack).is_ok()
        })
    }

    /// Whether `t` is a dictionary with no representable fields.
    fn is_empty_dictionary(&self, t: &idl::Type) -> bool {
        match t {
            idl::Type::Nullable(t) => self.is_empty_dictionary(t),
            idl::Type::Named(n) if self.defs.dictionaries.contains_key(n) => {
                !self.has_fields(n, Pos::Param, &mut vec![n.clone()])
            }
            idl::Type::Named(n) => self
                .defs
                .typedefs
                .get(n)
                .is_some_and(|t| self.is_empty_dictionary(t)),
            _ => false,
        }
    }

    fn arg(
        &self,
        owner: &str,
        a: &Argument,
        diags: &mut Diagnostics,
    ) -> Result<(String, wit::Type), Unsupported> {
        let t = self.ty(&a.ty, Pos::Param)?;
        if a.optional
            && matches!(a.ty, idl::Type::Nullable(_))
            && a.default == Some(idl::Default::Other)
        {
            diags.warning(
                "optional-nullable",
                format!("{owner}({})", a.name),
                "an explicit null can't be passed",
            );
        }
        Ok((
            names::unobservable(&a.name),
            if a.optional { option(t) } else { t },
        ))
    }

    fn signature(
        &self,
        item: &str,
        args: &[Argument],
        ret: &idl::Type,
        diags: &mut Diagnostics,
    ) -> Result<Signature, Unsupported> {
        // Trailing optional arguments that can't carry any value are omitted,
        // so WebIDL applies their defaults.
        let mut end = args.len();
        while end > 0 && args[end - 1].optional && self.is_empty_dictionary(&args[end - 1].ty) {
            end -= 1;
        }
        let mut params = Vec::new();
        let mut marks = Vec::new();
        for a in &args[..end] {
            params.push(self.arg(item, a, diags)?);
            marks.push((a.ty.clone(), Pos::Param));
        }
        let ok = match ret {
            idl::Type::Undefined => None,
            t => {
                marks.push((t.clone(), Pos::Result));
                Some(Box::new(self.ty(t, Pos::Result)?))
            }
        };
        Ok(Signature {
            params,
            result: wit::Type::Result(ok, self.error_type()),
            marks,
        })
    }

    /// Lowers the exposed members of an interface or namespace. Returns the
    /// functions and doc lines.
    fn members(
        &self,
        owner: &str,
        members: &[Member],
        diags: &mut Diagnostics,
    ) -> (Vec<Lowered>, Vec<String>) {
        let members: Vec<&Member> = members.iter().filter(|m| self.member_exposed(m)).collect();
        let mut sets: Vec<OverloadSet> = Vec::new();
        for m in &members {
            let (name, is_static) = match &m.kind {
                MemberKind::Operation {
                    name: Some(name),
                    is_static,
                    special,
                    ..
                } if *special != Some(Special::LegacyCaller) => (Some(name.as_str()), *is_static),
                MemberKind::Constructor { .. } => (None, false),
                _ => continue,
            };
            match sets
                .iter_mut()
                .find(|s| s.name == name && s.is_static == is_static)
            {
                Some(set) => set.overloads.push(m),
                None => sets.push(OverloadSet {
                    name,
                    is_static,
                    overloads: vec![m],
                }),
            }
        }
        let mut out = Vec::new();
        let mut docs = Vec::new();
        for m in members {
            let item = format!("{owner}.{}", m.name().unwrap_or("constructor"));
            if m.ext.has("LegacyUnforgeable") {
                diags.warning(
                    "unforgeable",
                    &item,
                    "[LegacyUnforgeable] members aren't on the prototype",
                );
            }
            match &m.kind {
                MemberKind::Const { name, value, .. } => {
                    docs.push(format!("const {name} = {value}"))
                }
                MemberKind::Attribute {
                    name,
                    ty,
                    readonly,
                    is_static,
                    stringifier,
                } => {
                    let label = names::observable(name, Case::Camel);
                    let t = match self.ty(ty, Pos::Result) {
                        Ok(t) => t,
                        Err(e) => {
                            diags.dropped(e.kind(), &item, e.to_string());
                            continue;
                        }
                    };
                    out.push(Lowered {
                        item: item.clone(),
                        func: Func {
                            name: label.label.clone(),
                            external_id: label.external_id.clone(),
                            overload: None,
                            kind: if *is_static {
                                FuncKind::StaticGet
                            } else {
                                FuncKind::Get
                            },
                            params: Vec::new(),
                            result: Some(t.clone()),
                            docs: Vec::new(),
                        },
                        marks: vec![(ty.clone(), Pos::Result)],
                    });
                    // A setter's param type must equal its getter's result
                    // type, so setters take `own` handles.
                    if !readonly {
                        match self.ty(ty, Pos::Param) {
                            Ok(_) => out.push(Lowered {
                                item: item.clone(),
                                func: Func {
                                    name: label.label,
                                    external_id: label.external_id,
                                    overload: None,
                                    kind: if *is_static {
                                        FuncKind::StaticSet
                                    } else {
                                        FuncKind::Set
                                    },
                                    params: vec![("value".into(), t)],
                                    result: Some(wit::Type::Result(None, self.error_type())),
                                    docs: Vec::new(),
                                },
                                marks: vec![(ty.clone(), Pos::Param), (ty.clone(), Pos::Result)],
                            }),
                            Err(e) => {
                                diags.dropped(e.kind(), format!("{item} (setter)"), e.to_string())
                            }
                        }
                    }
                    if *stringifier {
                        out.push(to_string(owner));
                    }
                }
                MemberKind::Operation { name: None, .. } => {
                    diags.dropped(
                        "anonymous-special",
                        format!("{owner}.<anonymous>"),
                        "anonymous special operations are skipped",
                    );
                }
                MemberKind::Operation {
                    special: Some(Special::LegacyCaller),
                    ..
                } => {
                    diags.dropped(
                        "legacy-caller",
                        &item,
                        "legacycaller operations are skipped",
                    );
                }
                MemberKind::Operation { .. } | MemberKind::Constructor { .. } => {
                    // Each overload set is lowered at its first member.
                    if let Some(set) = sets.iter().find(|s| std::ptr::eq(s.overloads[0], m)) {
                        out.extend(self.operation_set(owner, set, diags));
                    }
                }
                MemberKind::Stringifier => out.push(to_string(owner)),
                MemberKind::Iterable { .. }
                | MemberKind::Maplike { .. }
                | MemberKind::Setlike { .. } => {
                    diags.dropped(
                        "iterable",
                        format!("{owner}.<iterable>"),
                        "iterable, maplike and setlike aren't supported yet",
                    );
                }
            }
        }
        (out, docs)
    }

    fn dictionaries(
        &self,
        uses: &Uses,
        interface: &mut wit::Interface,
        scope: &mut Scope,
        diags: &mut Diagnostics,
    ) {
        for (name, usage) in &uses.dictionaries {
            let label = names::unobservable(name);
            if !scope.insert(Item::Plain(&label)) {
                diags.error(
                    "name-conflict",
                    name,
                    format!("`{label}` conflicts with another name"),
                );
                continue;
            }
            let pos = if usage.result {
                Pos::Result
            } else {
                Pos::Param
            };
            let mut fields = Vec::new();
            for member in self.flatten(name) {
                let item = format!("{name}.{}", member.name);
                let Some(field) = names::exact(&member.name, Case::Camel) else {
                    diags.dropped(
                        "field-name",
                        &item,
                        "the field name doesn't round-trip through CamelCase",
                    );
                    continue;
                };
                if self.reaches(&member.ty, name, &mut HashSet::new()) {
                    diags.dropped(
                        "recursive-dictionary",
                        &item,
                        "WIT records can't be recursive",
                    );
                    continue;
                }
                let lowered = usage
                    .positions()
                    .try_for_each(|p| self.ty(&member.ty, p).map(drop))
                    .and_then(|()| self.ty(&member.ty, pos));
                let t = match lowered {
                    Ok(t) => t,
                    Err(e) if member.required => {
                        diags.error(
                            e.kind(),
                            &item,
                            format!("required member can't be lowered: {e}"),
                        );
                        continue;
                    }
                    Err(e) => {
                        diags.dropped(e.kind(), &item, e.to_string());
                        continue;
                    }
                };
                if !member.required
                    && matches!(member.ty, idl::Type::Nullable(_))
                    && member.default == Some(idl::Default::Other)
                {
                    diags.warning(
                        "optional-nullable",
                        &item,
                        "an explicit null can't be passed",
                    );
                }
                self.report_unions(&item, &member.ty, pos, diags);
                if usage.result {
                    self.report_any(&item, &member.ty, diags);
                }
                fields.push((field, if member.required { t } else { option(t) }));
            }
            if fields.is_empty() {
                diags.error("empty-dictionary", name, "no fields left to emit");
                continue;
            }
            interface.types.push(wit::TypeDef::Record {
                name: label,
                fields,
                docs: Vec::new(),
            });
        }
    }

    fn enums(
        &self,
        uses: &Uses,
        interface: &mut wit::Interface,
        scope: &mut Scope,
        diags: &mut Diagnostics,
    ) {
        for (name, usage) in &uses.enums {
            let label = names::unobservable(name);
            if !scope.insert(Item::Plain(&label)) {
                diags.error(
                    "name-conflict",
                    name,
                    format!("`{label}` conflicts with another name"),
                );
                continue;
            }
            let values = &self.defs.enums[name].values;
            if usage.result || !values.iter().all(|v| names::is_label(v)) {
                let list = values
                    .iter()
                    .map(|v| format!("{v:?}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                interface.types.push(wit::TypeDef::Alias {
                    name: label,
                    ty: wit::Type::String,
                    docs: vec![format!("One of {list}.")],
                });
            } else {
                interface.types.push(wit::TypeDef::Enum {
                    name: label,
                    cases: values.clone(),
                    docs: Vec::new(),
                });
            }
        }
    }
}
