//! Functions for the #781 `wasm:js/cast` instance. The host synthesizes any
//! import shaped `func(borrow<A>) -> B` (traps on a bad cast) or
//! `func(borrow<A>) -> result<B>` (never traps), by brand-checking the
//! handle's JS value against `B`.
//!
//! - `<root>-to-<r>`, for resources with a parent: a downcast from the
//!   hierarchy root.
//! - `<r>-to-<parent>`, for resources with a parent, only without subtyping:
//!   an upcast.
//! - `<root>-to-object`, for every other root, so any resource can be passed
//!   as `any`.

use super::{Lower, OBJECT};
use crate::wit::{self, Func, FuncKind};

fn cast(from: &str, to: &str, fallible: bool) -> Func {
    let to_ty = wit::Type::Named(to.into());
    Func {
        name: format!("{from}-to-{to}"),
        external_id: None,
        overload: None,
        kind: FuncKind::Func,
        params: vec![("value".into(), wit::Type::Borrow(from.into()))],
        result: Some(if fallible {
            wit::Type::Result(Some(Box::new(to_ty)), None)
        } else {
            to_ty
        }),
        docs: Vec::new(),
    }
}

impl Lower<'_> {
    /// The parent of the interface `name`, if it's emitted.
    pub(super) fn emitted_parent(&self, name: &str) -> Option<&str> {
        let parent = self.defs.interfaces[name].parent.as_deref()?;
        self.resources.contains_key(parent).then_some(parent)
    }

    fn root<'n>(&'n self, name: &'n str) -> &'n str {
        std::iter::successors(Some(name), |n| self.emitted_parent(n))
            .last()
            .unwrap()
    }

    fn label(&self, name: &str) -> &str {
        &self.resources[name].label
    }

    /// The cast functions for the interface `name`.
    pub(super) fn casts(&self, name: &str) -> Vec<Func> {
        if !self.features.casts {
            return Vec::new();
        }
        let label = self.label(name);
        let mut out = Vec::new();
        if let Some(parent) = self.emitted_parent(name) {
            out.push(cast(self.label(self.root(name)), label, true));
            if !self.features.subtyping {
                out.push(cast(label, self.label(parent), false));
            }
        } else if name != OBJECT && self.resources.contains_key(OBJECT) {
            // The `object` brand check is `instanceof Object`, which fails
            // for objects from other realms.
            out.push(cast(label, self.label(OBJECT), true));
        }
        out
    }
}
