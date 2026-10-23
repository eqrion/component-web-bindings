//! Lowering callback functions and single-operation callback interfaces to
//! revised #743 callback classes.
//!
//! Every callback type lowers to the untyped `callback` resource from
//! `wasm:js/callback`. The guest exports one class per callback type, and
//! `callback` has a static function per class that wraps an instance in a
//! JS function.

use std::collections::BTreeSet;

use super::{Lower, Pos, Unsupported, Uses, option};
use crate::diag::Diagnostics;
use crate::idl::{self, Argument, MemberKind};
use crate::names::{self, Item, Scope};
use crate::wit::{self, Func, FuncKind};

/// The imported resource, and its interface.
pub(super) const CALLBACK: &str = "callback";
/// The exported interface with the guest's classes.
pub(super) const CALLBACKS: &str = "callbacks";

/// The exported class for a callback type. The host converts the JS
/// arguments like results, so the guest gets `own` handles it can keep.
#[derive(Clone)]
pub(super) struct Class {
    pub label: String,
    pub params: Vec<(String, wit::Type)>,
    pub result: Option<wit::Type>,
    pub marks: Vec<(idl::Type, Pos)>,
}

impl Lower<'_> {
    /// Lowers the class of every callback type. Classes can reference each
    /// other, so this starts by assuming every class lowers, and relowers
    /// until no more fail.
    pub(super) fn lower_classes(&mut self) {
        let defs = self.defs;
        self.classes = defs
            .callbacks
            .keys()
            .chain(defs.callback_interfaces.keys())
            .map(|name| {
                let class = self.callback_signature(name).map(|_| Class {
                    label: names::unobservable(name),
                    params: Vec::new(),
                    result: None,
                    marks: Vec::new(),
                });
                (name.clone(), class)
            })
            .collect();
        loop {
            let lowered: Vec<_> = self
                .classes
                .iter()
                .filter(|(_, c)| c.is_ok())
                .map(|(name, _)| (name.clone(), self.class(name)))
                .collect();
            let failed = lowered.iter().any(|(_, c)| c.is_err());
            self.classes.extend(lowered);
            if !failed {
                break;
            }
        }
    }

    /// The arguments and return type of a callback type.
    fn callback_signature(&self, name: &str) -> Result<(&[Argument], &idl::Type), Unsupported> {
        if let Some(c) = self.defs.callbacks.get(name) {
            if c.constructor {
                return Err(Unsupported::CallbackShape("constructors aren't supported"));
            }
            return Ok((&c.args, &c.ret));
        }
        let ops: Vec<_> = self.defs.callback_interfaces[name]
            .members
            .iter()
            .filter_map(|m| match &m.kind {
                MemberKind::Operation {
                    args,
                    ret,
                    is_static: false,
                    ..
                } => Some((args.as_slice(), ret)),
                _ => None,
            })
            .collect();
        match ops.as_slice() {
            [op] => Ok(*op),
            _ => Err(Unsupported::CallbackShape(
                "callback interfaces need exactly one operation",
            )),
        }
    }

    fn class(&self, name: &str) -> Result<Class, Unsupported> {
        let (args, ret) = self.callback_signature(name)?;
        let mut params = Vec::new();
        let mut marks = Vec::new();
        for a in args {
            if a.variadic {
                return Err(Unsupported::CallbackShape(
                    "variadic arguments aren't supported",
                ));
            }
            let t = self.ty(&a.ty, Pos::Result)?;
            params.push((
                names::unobservable(&a.name),
                if a.optional { option(t) } else { t },
            ));
            marks.push((a.ty.clone(), Pos::Result));
        }
        let result = match ret {
            idl::Type::Undefined => None,
            t => {
                marks.push((t.clone(), Pos::Result));
                Some(self.ty(t, Pos::Result)?)
            }
        };
        Ok(Class {
            label: names::unobservable(name),
            params,
            result,
            marks,
        })
    }

    /// Lowers a reference to the callback type `name`.
    pub(super) fn callback(&self, name: &str, pos: Pos) -> Result<wit::Type, Unsupported> {
        if !self.features.callbacks {
            return Err(Unsupported::Callbacks);
        }
        match &self.classes[name] {
            Ok(_) => Ok(match pos {
                Pos::Param => wit::Type::Borrow(CALLBACK.into()),
                Pos::Result => wit::Type::Named(CALLBACK.into()),
            }),
            Err(e) => Err(Unsupported::Callback(name.into(), Box::new(e.clone()))),
        }
    }

    /// A doc line naming the classes `subject` expects, so bindings can
    /// type the `callback` and `promise` handles.
    pub(super) fn class_doc(&self, subject: &str, t: &idl::Type, pos: Pos) -> Option<String> {
        let mut classes = BTreeSet::new();
        self.classes_in(t, pos, &mut classes);
        if classes.is_empty() {
            return None;
        }
        let classes = classes.into_iter().collect::<Vec<_>>().join(" or ");
        Some(format!("{subject} {classes}."))
    }

    /// The classes of the callback types and returned promises in `t`, not
    /// counting dictionary fields.
    fn classes_in(&self, t: &idl::Type, pos: Pos, out: &mut BTreeSet<String>) {
        use idl::Type as T;
        match t {
            T::Sequence(t) | T::FrozenArray(t) | T::ObservableArray(t) | T::Nullable(t) => {
                self.classes_in(t, pos, out)
            }
            T::Record(_, t) => self.classes_in(t, pos, out),
            T::Union(ts) => {
                for t in ts {
                    self.classes_in(t, pos, out);
                }
            }
            T::Promise(t) => match pos {
                Pos::Param => self.classes_in(t, pos, out),
                Pos::Result => {
                    if let Ok(class) = self.fulfilled(t) {
                        out.insert(format!("a promise for class `{}`", class.label));
                    }
                }
            },
            T::Named(n) => match (self.classes.get(n), self.defs.typedefs.get(n)) {
                (Some(Ok(class)), _) => {
                    out.insert(format!("class `{}`", class.label));
                }
                (_, Some(t)) => self.classes_in(t, pos, out),
                _ => {}
            },
            _ => {}
        }
    }

    /// The `callback` import and the `callbacks` export for the classes
    /// kept members use, if any, plus the export's names.
    pub(super) fn callback_interfaces(
        &self,
        uses: &Uses,
        diags: &mut Diagnostics,
    ) -> Option<(wit::Interface, wit::Interface, Scope)> {
        let callbacks = uses.callbacks.iter().map(|name| {
            let class = self.classes[name].as_ref().expect("marked classes lower");
            (name.as_str(), class)
        });
        let promises = uses.promises.values().map(|c| (c.label.as_str(), c));
        let classes: Vec<(&str, &Class)> = callbacks.chain(promises).collect();
        if classes.is_empty() {
            return None;
        }
        let mut resource = wit::Resource {
            name: CALLBACK.into(),
            external_id: None,
            parent: None,
            members: Vec::new(),
            docs: Vec::new(),
        };
        let mut import_names = Scope::default();
        import_names.insert(Item::Plain(CALLBACK));
        let mut export = wit::Interface {
            name: CALLBACKS.into(),
            ..Default::default()
        };
        let mut export_names = Scope::default();
        let rep = || vec![("rep".to_string(), wit::Type::U64)];
        for (name, class) in classes {
            let label = &class.label;
            if !import_names.insert(Item::Member {
                resource: CALLBACK,
                name: label,
                set: false,
            }) || !export_names.insert(Item::Plain(label))
            {
                diags.error(
                    "name-conflict",
                    name,
                    format!("class `{label}` conflicts with another name"),
                );
                continue;
            }
            for (t, pos) in &class.marks {
                self.report_unions(name, t, *pos, diags);
            }
            resource.members.push(Func {
                name: label.clone(),
                external_id: None,
                overload: None,
                kind: FuncKind::Static,
                params: rep(),
                result: Some(wit::Type::Named(CALLBACK.into())),
                docs: Vec::new(),
            });
            let constructor = Func {
                name: String::new(),
                external_id: None,
                overload: None,
                kind: FuncKind::Constructor,
                params: rep(),
                result: None,
                docs: Vec::new(),
            };
            let call = Func {
                name: "call".into(),
                external_id: None,
                overload: None,
                kind: FuncKind::Func,
                params: class.params.clone(),
                result: class.result.clone(),
                docs: Vec::new(),
            };
            export.types.push(wit::TypeDef::Resource(wit::Resource {
                name: label.clone(),
                external_id: None,
                parent: None,
                members: vec![constructor, call],
                docs: Vec::new(),
            }));
        }
        let import = wit::Interface {
            name: CALLBACK.into(),
            types: vec![wit::TypeDef::Resource(resource)],
            ..Default::default()
        };
        Some((import, export, export_names))
    }
}
