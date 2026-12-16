//! Lowering callback functions and single-operation callback interfaces to
//! the #779 `wasm:js/callbacks` convention.
//!
//! Every callback type gets a class: a resource imported from
//! `wasm:js/callbacks` with a `u64` constructor, and a resource of the same
//! name the guest exports, with a `u64` constructor and a `call` method.
//! Constructing the import constructs the export and wraps its `call` in a
//! JS function.

use std::collections::BTreeSet;

use super::{Lower, Pos, Unsupported, Uses, option};
use crate::diag::Diagnostics;
use crate::idl::{self, Argument, MemberKind};
use crate::names::{self, Item, Scope};
use crate::wit::{self, Func, FuncKind};

/// The interface imported as `wasm:js/callbacks`.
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

/// The `wasm:js/callbacks` import, the guest's exported classes, and the
/// class labels.
pub(super) struct CallbackItems {
    pub import: wit::Interface,
    pub exports: Vec<wit::Resource>,
    pub labels: BTreeSet<String>,
}

fn constructor() -> Func {
    Func {
        name: String::new(),
        external_id: None,
        overload: None,
        kind: FuncKind::Constructor,
        params: vec![("rep".to_string(), wit::Type::U64)],
        result: None,
        docs: Vec::new(),
    }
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
            Ok(class) => Ok(match pos {
                Pos::Param => wit::Type::Borrow(class.label.clone()),
                Pos::Result => wit::Type::Named(class.label.clone()),
            }),
            Err(e) => Err(Unsupported::Callback(name.into(), Box::new(e.clone()))),
        }
    }

    /// The classes kept members use, if any. `global` uses the imported
    /// resources, so their labels go in `global_scope`.
    pub(super) fn callback_items(
        &self,
        uses: &Uses,
        global_scope: &mut Scope,
        diags: &mut Diagnostics,
    ) -> Option<CallbackItems> {
        let callbacks = uses.callbacks.iter().map(|name| {
            let class = self.classes[name].as_ref().expect("marked classes lower");
            (name.as_str(), class)
        });
        let fulfilled = uses
            .promises
            .values()
            .map(|p| (p.fulfilled.label.as_str(), &p.fulfilled));
        let rejected = uses.rejected.iter().map(|c| (c.label.as_str(), c));
        let classes: Vec<(&str, &Class)> = callbacks.chain(fulfilled).chain(rejected).collect();
        if classes.is_empty() {
            return None;
        }
        let mut import = wit::Interface {
            name: CALLBACKS.into(),
            ..Default::default()
        };
        let mut exports = Vec::new();
        let mut labels = BTreeSet::new();
        for (name, class) in classes {
            let label = &class.label;
            if !global_scope.insert(Item::Plain(label)) {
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
            labels.insert(label.clone());
            import.types.push(wit::TypeDef::Resource(wit::Resource {
                name: label.clone(),
                external_id: None,
                parent: None,
                members: vec![constructor()],
                docs: Vec::new(),
            }));
            let call = Func {
                name: "call".into(),
                external_id: None,
                overload: None,
                kind: FuncKind::Func,
                params: class.params.clone(),
                result: class.result.clone(),
                docs: Vec::new(),
            };
            exports.push(wit::Resource {
                name: label.clone(),
                external_id: None,
                parent: None,
                members: vec![constructor(), call],
                docs: Vec::new(),
            });
        }
        Some(CallbackItems {
            import,
            exports,
            labels,
        })
    }
}
