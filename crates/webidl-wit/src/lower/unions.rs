//! Lowering WebIDL unions to #766 `union`s.

use std::collections::{BTreeMap, BTreeSet};

use super::promises::{PROMISE, promise_union};
use super::{JS_VALUE, Lower, OBJECT, Pos, Unsupported, option, referenced_types};
use crate::idl::Type as T;
use crate::names;
use crate::wit;

/// A #766 distinguishable kind. A case payload has one or more.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Numeric,
    String,
    List,
    Object,
    Resource(String),
}

pub(super) struct LoweredUnion {
    pub ty: wit::Type,
    pub notes: Vec<Note>,
}

pub(super) enum Note {
    /// A param union case the guest can't pass.
    Dropped(String),
    /// A result union case whose values convert to another case, lossily.
    Lossy(String),
}

/// Typedefs that lower to a single list rather than a union of buffer types.
pub(super) const BUFFER_TYPEDEFS: &[&str] =
    &["BufferSource", "ArrayBufferView", "AllowSharedBufferSource"];

const TYPED_ARRAYS: &[&str] = &[
    "Int8Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "Int16Array",
    "Uint16Array",
    "Int32Array",
    "Uint32Array",
    "Float16Array",
    "Float32Array",
    "Float64Array",
    "BigInt64Array",
    "BigUint64Array",
];

impl Lower<'_> {
    /// Lowers `t`, a union or a typedef `typedef` of one (possibly nullable).
    /// #766 rejects `option`, `result` and `union` cases, so those are
    /// handled like unlowerable cases.
    ///
    /// Members are flattened, lowered and deduped by WIT type. Nullable
    /// members and `undefined` become an outer `option`. A param union drops
    /// the cases it can't represent, since the guest just can't pass them. A
    /// result union mostly can't: the host would return a value that fails to
    /// convert, which traps. The exception is an indistinguishable case whose
    /// values always convert to the kept case.
    pub(super) fn union(
        &self,
        t: &T,
        typedef: Option<&str>,
        pos: Pos,
        stack: &mut Vec<String>,
    ) -> Result<LoweredUnion, Unsupported> {
        let mut members = Vec::new();
        let mut nullable = false;
        self.flatten_union(t, &mut members, &mut nullable);

        let mut cases: Vec<(String, wit::Type, Vec<Kind>)> = Vec::new();
        let mut notes = Vec::new();
        let mut first_error = None;
        for member in members {
            let ty = match self.ty_in(member, pos, stack) {
                Ok(ty) => ty,
                Err(e) if pos == Pos::Param => {
                    notes.push(Note::Dropped(format!("case dropped: {e}")));
                    first_error.get_or_insert(e);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if cases.iter().any(|(_, t, _)| *t == ty) {
                continue;
            }
            let label = case_label(&ty);
            if !self.can_be_case(&ty) {
                let reason = format!("`{label}` can't be a union case");
                match pos {
                    Pos::Param => notes.push(Note::Dropped(format!("case dropped: {reason}"))),
                    Pos::Result => return Err(Unsupported::UnionConflict(reason)),
                }
                continue;
            }
            let kinds = self.kinds_of(member, pos);
            let conflict = cases.iter().find_map(|(other, kept, other_kinds)| {
                let kind = kinds.iter().find(|k| other_kinds.contains(k))?;
                Some((other, kept, kind))
            });
            if let Some((other, kept, kind)) = conflict {
                let conflict = format!("`{label}` is indistinguishable from `{other}`");
                match pos {
                    Pos::Param => notes.push(Note::Dropped(format!("case dropped: {conflict}"))),
                    Pos::Result if converts(kind, kept, &ty) => notes.push(Note::Lossy(format!(
                        "{conflict}, so it converts to `{other}`"
                    ))),
                    Pos::Result => return Err(Unsupported::UnionConflict(conflict)),
                }
                continue;
            }
            cases.push((label, ty, kinds));
        }

        let ty = match cases.len() {
            0 => return Err(first_error.unwrap_or(Unsupported::Union)),
            1 => cases.pop().unwrap().1,
            _ if !self.features.unions => return Err(Unsupported::Union),
            _ => {
                let cases: Vec<(String, wit::Type)> =
                    cases.into_iter().map(|(l, t, _)| (l, t)).collect();
                let mut name = match typedef {
                    Some(typedef) => names::unobservable(typedef),
                    None => cases
                        .iter()
                        .map(|(l, _)| l.as_str())
                        .collect::<Vec<_>>()
                        .join("-or-"),
                };
                // Resource cases are `borrow` in params and `own` in results,
                // so the two forms need different names.
                if pos == Pos::Result && cases.iter().any(|(_, t)| self.has_resource(t)) {
                    name.push_str("-own");
                }
                self.register_union(&name, cases);
                wit::Type::Named(name)
            }
        };
        Ok(LoweredUnion {
            ty: if nullable { option(ty) } else { ty },
            notes,
        })
    }

    /// Notes for the unions in `t`.
    pub(super) fn union_notes(&self, t: &T, pos: Pos, out: &mut Vec<Note>) {
        match t {
            T::Sequence(t) | T::FrozenArray(t) | T::ObservableArray(t) | T::Nullable(t) => {
                self.union_notes(t, pos, out)
            }
            T::Record(_, v) => self.union_notes(v, pos, out),
            T::Promise(t) if pos == Pos::Param => self.union_notes(&promise_union(t), pos, out),
            T::Union(_) => {
                if let Ok(u) = self.union(t, None, pos, &mut Vec::new()) {
                    out.extend(u.notes);
                }
            }
            T::Named(n) if BUFFER_TYPEDEFS.contains(&n.as_str()) => {}
            T::Named(n) => match self.defs.typedefs.get(n) {
                Some(target) if is_union(target) => {
                    if let Ok(u) = self.union(target, Some(n), pos, &mut Vec::new()) {
                        out.extend(u.notes);
                    }
                }
                Some(target) => self.union_notes(target, pos, out),
                None => {}
            },
            _ => {}
        }
    }

    fn flatten_union<'t>(&'t self, t: &'t T, out: &mut Vec<&'t T>, nullable: &mut bool) {
        match t {
            T::Union(members) => {
                for m in members {
                    self.flatten_union(m, out, nullable);
                }
            }
            T::Nullable(t) => {
                *nullable = true;
                self.flatten_union(t, out, nullable);
            }
            T::Undefined => *nullable = true,
            T::Any => self.flatten_union(&self.defs.typedefs[JS_VALUE], out, nullable),
            T::Named(n) if !BUFFER_TYPEDEFS.contains(&n.as_str()) => {
                match self.defs.typedefs.get(n) {
                    Some(target @ (T::Union(_) | T::Nullable(_) | T::Named(_))) => {
                        self.flatten_union(target, out, nullable)
                    }
                    _ => out.push(t),
                }
            }
            t => out.push(t),
        }
    }

    /// The kinds of a param of type `t`, over all members if it's a union.
    pub(super) fn kinds(&self, t: &T) -> Vec<Kind> {
        let mut members = Vec::new();
        self.flatten_union(t, &mut members, &mut false);
        let mut out = Vec::new();
        for m in members {
            for k in self.kinds_of(m, Pos::Param) {
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        out
    }

    /// The kinds of a member that lowered successfully.
    fn kinds_of(&self, t: &T, pos: Pos) -> Vec<Kind> {
        let one = |k| vec![k];
        match t {
            T::Boolean
            | T::Byte
            | T::Octet
            | T::Short
            | T::UnsignedShort
            | T::Long
            | T::UnsignedLong
            | T::LongLong
            | T::UnsignedLongLong
            | T::Float
            | T::Double
            | T::BigInt => one(Kind::Numeric),
            T::DOMString | T::USVString | T::ByteString => one(Kind::String),
            T::Sequence(_) | T::FrozenArray(_) | T::ObservableArray(_) => one(Kind::List),
            T::Named(n)
                if BUFFER_TYPEDEFS.contains(&n.as_str()) || TYPED_ARRAYS.contains(&n.as_str()) =>
            {
                one(Kind::List)
            }
            T::Named(n) if n == "WindowProxy" => one(Kind::Resource("Window".into())),
            T::Object => one(Kind::Resource(OBJECT.into())),
            // Every promise resource has the same brand.
            T::Promise(_) | T::PromiseHandle(_) => one(Kind::Resource(PROMISE.into())),
            T::Named(n) if self.resources.contains_key(n) => one(Kind::Resource(n.clone())),
            T::Named(n) if self.classes.contains_key(n) => one(Kind::Resource(n.clone())),
            // A param enum may be a WIT `enum`, which is numeric and string.
            // Result enums are always `string`.
            T::Named(n) if self.defs.enums.contains_key(n) => match pos {
                Pos::Param => vec![Kind::Numeric, Kind::String],
                Pos::Result => one(Kind::String),
            },
            T::Named(n) => match self.defs.typedefs.get(n) {
                Some(target) => self.kinds_of(target, pos),
                None => one(Kind::Object),
            },
            _ => one(Kind::Object),
        }
    }

    /// Whether #766 allows a value of WIT type `t` as a union case.
    fn can_be_case(&self, t: &wit::Type) -> bool {
        match t {
            wit::Type::Option(_) | wit::Type::Result(..) => false,
            wit::Type::Named(n) => !self.unions.borrow().contains_key(n),
            _ => true,
        }
    }

    fn has_resource(&self, t: &wit::Type) -> bool {
        match t {
            wit::Type::List(t) | wit::Type::Option(t) => self.has_resource(t),
            wit::Type::Map(k, v) => self.has_resource(k) || self.has_resource(v),
            wit::Type::Borrow(_) => true,
            wit::Type::Named(n) => {
                self.promise_labels.borrow().contains(n)
                    || self.resources.values().any(|r| r.label == *n)
                    || self
                        .classes
                        .values()
                        .any(|c| c.as_ref().is_ok_and(|c| c.label == *n))
                    || self
                        .unions
                        .borrow()
                        .get(n)
                        .is_some_and(|cases| cases.iter().any(|(_, t)| self.has_resource(t)))
            }
            _ => false,
        }
    }

    /// The registered unions reachable from `referenced`, sorted by name.
    pub(super) fn referenced_unions(
        &self,
        referenced: BTreeSet<String>,
    ) -> Vec<(String, Vec<(String, wit::Type)>)> {
        let unions = self.unions.borrow();
        let mut out = BTreeMap::new();
        let mut work: Vec<String> = referenced.into_iter().collect();
        while let Some(name) = work.pop() {
            let Some(cases) = unions.get(&name) else {
                continue;
            };
            if out.contains_key(&name) {
                continue;
            }
            let mut refs = BTreeSet::new();
            for (_, t) in cases {
                referenced_types(t, &mut refs);
            }
            work.extend(refs);
            out.insert(name, cases.clone());
        }
        out.into_iter().collect()
    }

    pub(super) fn register_union(&self, name: &str, cases: Vec<(String, wit::Type)>) {
        let mut unions = self.unions.borrow_mut();
        match unions.get(name) {
            Some(existing) if *existing != cases => {
                self.union_conflicts.borrow_mut().insert(name.to_string());
            }
            Some(_) => {}
            None => {
                unions.insert(name.to_string(), cases);
            }
        }
    }
}

/// Whether every value `ToJSValue` produces for `dropped` converts to `kept`
/// without throwing, given both have `kind`.
fn converts(kind: &Kind, kept: &wit::Type, dropped: &wit::Type) -> bool {
    let bigint = |t: &wit::Type| matches!(t, wit::Type::S64 | wit::Type::U64);
    match kind {
        // Result enums are emitted as `string`, so any string converts.
        Kind::String => true,
        // `ToBoolean` never throws. `ToNumber` throws on BigInts, and
        // `ToBigInt64` on Numbers.
        Kind::Numeric => *kept == wit::Type::Bool || (!bigint(kept) && !bigint(dropped)),
        Kind::List | Kind::Object | Kind::Resource(_) => false,
    }
}

/// Whether a typedef target lowers through [`Lower::union`].
pub(super) fn is_union(t: &T) -> bool {
    match t {
        T::Union(_) => true,
        T::Nullable(t) => matches!(t.as_ref(), T::Union(_)),
        _ => false,
    }
}

/// A label derived from a WIT type, so distinct types get distinct labels.
/// Used for union cases and overload suffixes.
pub(super) fn case_label(t: &wit::Type) -> String {
    match t {
        wit::Type::Bool => "bool".into(),
        wit::Type::S8 => "s8".into(),
        wit::Type::U8 => "u8".into(),
        wit::Type::S16 => "s16".into(),
        wit::Type::U16 => "u16".into(),
        wit::Type::S32 => "s32".into(),
        wit::Type::U32 => "u32".into(),
        wit::Type::S64 => "s64".into(),
        wit::Type::U64 => "u64".into(),
        wit::Type::F32 => "f32".into(),
        wit::Type::F64 => "f64".into(),
        wit::Type::String => "string".into(),
        wit::Type::List(t) => format!("{}-list", case_label(t)),
        wit::Type::Option(t) => format!("optional-{}", case_label(t)),
        wit::Type::Result(..) => "result".into(),
        wit::Type::Map(k, v) => format!("{}-{}-map", case_label(k), case_label(v)),
        wit::Type::Named(n) | wit::Type::Borrow(n) => n.clone(),
    }
}
