//! The JS-API's special-cased cast members. All of them are brand checks on
//! the handle's JS value, so none of them throw.
//!
//! - `[static]r.cast-from`, on resources with a parent: a downcast from the
//!   hierarchy root.
//! - `[method]r.cast`, on roots with subtypes: the most specific subtype.
//! - `[method]r.upcast`, on resources with a parent, only without subtyping:
//!   the same value as the parent type.
//! - `[static]object.cast-from`, overloaded per root, so any resource can be
//!   passed as `any`.

use std::cmp::Reverse;

use super::{Lower, OBJECT, Unsupported};
use crate::diag::Diagnostics;
use crate::wit::{self, Func, FuncKind};

fn member(name: &str, kind: FuncKind, params: Vec<(String, wit::Type)>, result: wit::Type) -> Func {
    Func {
        name: name.into(),
        external_id: None,
        overload: None,
        kind,
        params,
        result: Some(result),
        docs: Vec::new(),
    }
}

impl Lower<'_> {
    /// The parent of the interface `name`, if it's emitted.
    pub(super) fn emitted_parent(&self, name: &str) -> Option<&str> {
        let parent = self.defs.interfaces[name].parent.as_deref()?;
        self.resources.contains_key(parent).then_some(parent)
    }

    fn ancestors<'n>(&'n self, name: &'n str) -> impl Iterator<Item = &'n str> {
        std::iter::successors(Some(name), |n| self.emitted_parent(n))
    }

    fn root<'n>(&'n self, name: &'n str) -> &'n str {
        self.ancestors(name).last().unwrap()
    }

    fn label(&self, name: &str) -> String {
        self.resources[name].label.clone()
    }

    /// The cast members of the resource for the interface `name`.
    pub(super) fn casts(&self, name: &str, diags: &mut Diagnostics) -> Vec<Func> {
        if !self.features.casts {
            return Vec::new();
        }
        let borrow = |n: &str| vec![("value".to_string(), wit::Type::Borrow(self.label(n)))];
        let some = |n: &str| wit::Type::Option(Box::new(wit::Type::Named(self.label(n))));
        let mut out = Vec::new();
        if let Some(parent) = self.emitted_parent(name) {
            out.push(member(
                "cast-from",
                FuncKind::Static,
                borrow(self.root(name)),
                some(name),
            ));
            if !self.features.subtyping {
                out.push(member(
                    "upcast",
                    FuncKind::Func,
                    Vec::new(),
                    wit::Type::Named(self.label(parent)),
                ));
            }
            return out;
        }

        // WebIDL has single inheritance, so the cases that match a value
        // form a chain, and most-derived first makes the first match the
        // most specific.
        let mut subtypes: Vec<&str> = self
            .resources
            .keys()
            .map(String::as_str)
            .filter(|n| *n != name && self.root(n) == name)
            .collect();
        if !subtypes.is_empty() {
            if self.features.unions {
                subtypes.sort_by_key(|n| Reverse(self.ancestors(n).count()));
                subtypes.push(name);
                let cases = subtypes
                    .iter()
                    .map(|n| (self.label(n), wit::Type::Named(self.label(n))))
                    .collect();
                let union = format!("{}-cast", self.label(name));
                self.register_union(&union, cases);
                out.push(member(
                    "cast",
                    FuncKind::Func,
                    Vec::new(),
                    wit::Type::Named(union),
                ));
            } else {
                diags.dropped(
                    "union",
                    format!("{name}.cast"),
                    Unsupported::Union.to_string(),
                );
            }
        }

        if name == OBJECT {
            if !self.features.overloads {
                diags.dropped(
                    "overload",
                    format!("{name}.castFrom"),
                    "`cast-from` overloads need the `overloads` feature",
                );
                return out;
            }
            for root in self.resources.keys() {
                if root == OBJECT || self.emitted_parent(root).is_some() {
                    continue;
                }
                let mut f = member("cast-from", FuncKind::Static, borrow(root), some(name));
                f.overload = Some(self.label(root));
                out.push(f);
            }
        }
        out
    }
}
