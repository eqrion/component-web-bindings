//! Emulating promises with a `promise` resource and callbacks, until the
//! JS-API converts `future<T>`.
//!
//! A returned `Promise<T>` is an `own<promise>`, and `T` is erased. The
//! guest calls `then` with `callback`s made from exported classes, whose
//! `call` signatures type the settled value: `fulfilled-<T>` takes a `T` and
//! `rejected` takes the reason as `any`.

use super::callbacks::{CALLBACK, Class};
use super::unions::case_label;
use super::{Lower, Pos, Unsupported};
use crate::idl::Type as T;
use crate::wit::{self, Func, FuncKind};

/// The resource for global `Promise`.
pub(super) const PROMISE: &str = "promise";
/// The WebIDL name of the `promise` case in a promise param's union.
/// `Promise` is a WebIDL keyword, so no definition can have this name.
pub(super) const PROMISE_IDL: &str = "Promise";

/// The union a `Promise<T>` param lowers through. WebIDL converts the
/// argument with `PromiseResolve`, so the guest can pass a promise or a `T`.
pub(super) fn promise_union(t: &T) -> T {
    T::Union(vec![T::Named(PROMISE_IDL.into()), t.clone()])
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
            Pos::Result => {
                self.fulfilled(t)?;
                self.rejected()?;
                Ok(self.promise_handle(pos))
            }
        }
    }

    pub(super) fn promise_handle(&self, pos: Pos) -> wit::Type {
        match pos {
            Pos::Param => wit::Type::Borrow(PROMISE.into()),
            Pos::Result => wit::Type::Named(PROMISE.into()),
        }
    }

    /// The class for `on-fulfilled` callbacks of a `Promise<t>`.
    pub(super) fn fulfilled(&self, t: &T) -> Result<Class, Unsupported> {
        Ok(match t {
            T::Undefined => Class {
                label: "fulfilled".into(),
                params: Vec::new(),
                result: None,
                marks: Vec::new(),
            },
            t => {
                let ty = self.ty(t, Pos::Result)?;
                let suffix = match t {
                    T::Any => "any".into(),
                    _ => case_label(&ty),
                };
                Class {
                    label: format!("fulfilled-{suffix}"),
                    params: vec![("value".into(), ty)],
                    result: None,
                    marks: vec![(t.clone(), Pos::Result)],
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

    /// The `promise` resource. The promise `then` returns resolves once the
    /// callback returns, with `undefined`.
    pub(super) fn promise_resource(&self) -> wit::Resource {
        let callback = |name: &str| {
            (
                name.to_string(),
                wit::Type::Option(Box::new(wit::Type::Borrow(CALLBACK.into()))),
            )
        };
        wit::Resource {
            name: PROMISE.into(),
            external_id: None,
            parent: None,
            members: vec![Func {
                name: "then".into(),
                external_id: None,
                overload: None,
                kind: FuncKind::Func,
                params: vec![callback("on-fulfilled"), callback("on-rejected")],
                result: Some(wit::Type::Result(
                    Some(Box::new(self.promise_handle(Pos::Result))),
                    self.error_type(),
                )),
                docs: vec![
                    "`on-fulfilled` expects the `fulfilled` class for the promise's type.".into(),
                    "`on-rejected` expects class `rejected`.".into(),
                ],
            }],
            docs: Vec::new(),
        }
    }
}
