//! Functions for the #781 `wasm:js/cast` instance. The host synthesizes any
//! import shaped `func(borrow<A>) -> B` (traps on a bad cast) or
//! `func(borrow<A>) -> result<B>` (never traps), by brand-checking the
//! handle's JS value against `B`.
//!
//! For every resource `r` and each of its ancestors `a`:
//! - `<a>-to-<r>`: a downcast.
//! - `<r>-to-<a>`, only without subtyping: an upcast.
//!
//! `object` acts as an ancestor of every resource, so there are also
//! `object-to-<r>` and `<r>-to-object`. Both are fallible, since the
//! `object` brand check is `instanceof Object`, which fails for objects from
//! other realms.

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

    fn label(&self, name: &str) -> &str {
        &self.resources[name].label
    }

    /// The cast functions for the interface `name`: downcasts from each of
    /// its ancestors, nearest first, then the matching upcasts, then the
    /// casts from and to `object`.
    pub(super) fn casts(&self, name: &str) -> Vec<Func> {
        if !self.features.casts || name == OBJECT {
            return Vec::new();
        }
        let label = self.label(name);
        let ancestors: Vec<&str> =
            std::iter::successors(self.emitted_parent(name), |n| self.emitted_parent(n))
                .map(|n| self.label(n))
                .collect();
        let mut out = Vec::new();
        for a in &ancestors {
            out.push(cast(a, label, true));
        }
        if !self.features.subtyping {
            for a in &ancestors {
                out.push(cast(label, a, false));
            }
        }
        if self.resources.contains_key(OBJECT) {
            let object = self.label(OBJECT);
            out.push(cast(object, label, true));
            out.push(cast(label, object, true));
        }
        out
    }
}
