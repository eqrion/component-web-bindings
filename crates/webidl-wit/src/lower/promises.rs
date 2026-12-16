//! Emulating promises with typed promise resources and callbacks, until the
//! JS-API converts `future<T>`.
//!
//! A returned `Promise<T>` is an `own<promise-<T>>`, a resource for global
//! `Promise`. Its `then` takes callbacks made from exported classes, whose
//! `call` signatures type the settled value: `fulfilled-<T>` takes a `T` and
//! `rejected` takes the reason as `any`.

use super::callbacks::Class;
use super::unions::case_label;
use super::{Lower, Pos, Unsupported};
use crate::idl::Type as T;
use crate::wit::{self, Func, FuncKind};

/// The resource for `Promise<undefined>`, which `then` returns.
pub(super) const PROMISE: &str = "promise";

/// The union a `Promise<T>` param lowers through. WebIDL converts the
/// argument with `PromiseResolve`, so the guest can pass a promise or a `T`.
pub(super) fn promise_union(t: &T) -> T {
    T::Union(vec![T::PromiseHandle(Box::new(t.clone())), t.clone()])
}

/// The promise resource for a `Promise<T>`, and the class its `then` takes
/// for fulfillment.
#[derive(Clone)]
pub(super) struct PromiseType {
    pub label: String,
    pub fulfilled: Class,
}

impl Lower<'_> {
    pub(super) fn promise(
        &self,
        t: &T,
        pos: Pos,
        stack: &mut Vec<String>,
    ) -> Result<wit::Type, Unsupported> {
        if !self.features.promises {
            return Err(Unsupported::Promise);
        }
        match pos {
            Pos::Param => self.ty_in(&promise_union(t), pos, stack),
            Pos::Result => self.promise_handle(t, pos),
        }
    }

    /// A handle to the promise resource for `Promise<t>`.
    pub(super) fn promise_handle(&self, t: &T, pos: Pos) -> Result<wit::Type, Unsupported> {
        let label = self.promise_type(t)?.label;
        self.rejected()?;
        self.promise_labels.borrow_mut().insert(label.clone());
        Ok(match pos {
            Pos::Param => wit::Type::Borrow(label),
            Pos::Result => wit::Type::Named(label),
        })
    }

    pub(super) fn promise_type(&self, t: &T) -> Result<PromiseType, Unsupported> {
        Ok(match t {
            T::Undefined => PromiseType {
                label: PROMISE.into(),
                fulfilled: Class {
                    label: "fulfilled".into(),
                    params: Vec::new(),
                    result: None,
                    marks: Vec::new(),
                },
            },
            t => {
                let ty = self.ty(t, Pos::Result)?;
                let suffix = match t {
                    T::Any => "any".into(),
                    _ => case_label(&ty),
                };
                PromiseType {
                    label: format!("{PROMISE}-{suffix}"),
                    fulfilled: Class {
                        label: format!("fulfilled-{suffix}"),
                        params: vec![("value".into(), ty)],
                        result: None,
                        marks: vec![(t.clone(), Pos::Result)],
                    },
                }
            }
        })
    }

    /// The class for `on-rejected` callbacks.
    pub(super) fn rejected(&self) -> Result<Class, Unsupported> {
        Ok(Class {
            label: "rejected".into(),
            params: vec![("reason".into(), self.ty(&T::Any, Pos::Result)?)],
            result: None,
            marks: Vec::new(),
        })
    }

    /// A promise resource. The promise `then` returns resolves once the
    /// callback returns, with `undefined`.
    pub(super) fn promise_resource(&self, p: &PromiseType) -> wit::Resource {
        let callback = |name: &str, class: &str| {
            (
                name.to_string(),
                wit::Type::Option(Box::new(wit::Type::Borrow(class.into()))),
            )
        };
        wit::Resource {
            name: p.label.clone(),
            external_id: (p.label != PROMISE).then(|| "Promise".into()),
            parent: None,
            members: vec![Func {
                name: "then".into(),
                external_id: None,
                overload: None,
                kind: FuncKind::Func,
                params: vec![
                    callback("on-fulfilled", &p.fulfilled.label),
                    callback("on-rejected", "rejected"),
                ],
                result: Some(wit::Type::Result(
                    Some(Box::new(wit::Type::Named(PROMISE.into()))),
                    self.error_type(),
                )),
                docs: Vec::new(),
            }],
            docs: Vec::new(),
        }
    }
}
