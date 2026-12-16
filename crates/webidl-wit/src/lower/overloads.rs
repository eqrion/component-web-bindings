//! Lowering WebIDL overload sets and variadics to #742 overloads.
//!
//! Every overload resolves to the same JS function, which does WebIDL
//! overload resolution itself, so each one carries the operation's
//! identifier as its external-id.

use std::collections::HashSet;

use super::unions::case_label;
use super::{Lower, Lowered, Signature, to_string};
use crate::diag::Diagnostics;
use crate::idl::{self, Argument, Member, MemberKind};
use crate::names::{self, Case};
use crate::wit::{self, Func, FuncKind};

/// The overloads of one operation, or an interface's constructors.
pub(super) struct OverloadSet<'m> {
    /// `None` for constructors.
    pub name: Option<&'m str>,
    pub is_static: bool,
    pub overloads: Vec<&'m Member>,
}

/// One callable shape of an operation: an overload, or a variadic overload
/// unrolled to a fixed number of trailing arguments.
struct Variant {
    overload: usize,
    args: Vec<Argument>,
    ret: idl::Type,
    /// The number of unrolled variadic arguments.
    extra: Option<usize>,
}

impl Variant {
    fn describe(&self) -> String {
        match self.extra {
            Some(k) => format!("overload {} with {k} variadic arguments", self.overload + 1),
            None => format!("overload {}", self.overload + 1),
        }
    }
}

impl Lower<'_> {
    pub(super) fn operation_set(
        &self,
        owner: &str,
        set: &OverloadSet<'_>,
        diags: &mut Diagnostics,
    ) -> Vec<Lowered> {
        let OverloadSet {
            name,
            is_static,
            ref overloads,
        } = *set;
        let item = format!("{owner}.{}", name.unwrap_or("constructor"));
        let mut variants = Vec::new();
        let mut stringifier = false;
        for (overload, m) in overloads.iter().enumerate() {
            let (args, ret) = match &m.kind {
                MemberKind::Operation {
                    args,
                    ret,
                    stringifier: s,
                    ..
                } => {
                    stringifier |= s;
                    (args, ret.clone())
                }
                MemberKind::Constructor { args } => (args, idl::Type::Undefined),
                _ => unreachable!("not an operation"),
            };
            match args.split_last() {
                Some((last, fixed)) if last.variadic => {
                    for k in 0..=self.max_variadic {
                        let mut args = fixed.to_vec();
                        args.extend((1..=k).map(|i| Argument {
                            name: format!("{}{i}", last.name),
                            variadic: false,
                            ..last.clone()
                        }));
                        variants.push(Variant {
                            overload,
                            args,
                            ret: ret.clone(),
                            extra: Some(k),
                        });
                    }
                }
                _ => variants.push(Variant {
                    overload,
                    args: args.clone(),
                    ret,
                    extra: None,
                }),
            }
        }

        let mut lowered = Vec::new();
        for v in variants {
            match self.signature(&item, &v.args, &v.ret, diags) {
                Ok(mut sig) => {
                    // Constructors return their own resource, even one like
                    // `Uint8Array` that other signatures see as a list.
                    if name.is_none() {
                        let resource = wit::Type::Named(self.resources[owner].label.clone());
                        sig.result = wit::Type::Result(Some(Box::new(resource)), self.error_type());
                    }
                    lowered.push((v, sig))
                }
                Err(e) if overloads.len() > 1 => {
                    diags.dropped(e.kind(), &item, format!("{}: {e}", v.describe()))
                }
                Err(e) => diags.dropped(e.kind(), &item, e.to_string()),
            }
        }
        let mut lowered = self.distinguishable(&item, lowered, diags);
        if name.is_none() && !self.features.overloads && lowered.len() > 1 {
            for (v, _) in lowered.drain(1..) {
                diags.dropped(
                    "overload",
                    &item,
                    format!(
                        "{}: overloaded constructors need the `overloads` feature",
                        v.describe()
                    ),
                );
            }
        }

        // A lone overload needs no suffix, unless it's an unrolled variadic.
        let lone = matches!(lowered.as_slice(), [(v, _)] if v.extra.is_none() || name.is_none());
        let mut out = Vec::new();
        if lone {
            let (_, sig) = lowered.pop().unwrap();
            out.push(self.overload(&item, name, is_static, sig, None));
        } else {
            let suffixes = suffixes(&lowered);
            let mut seen = HashSet::new();
            for ((v, sig), suffix) in lowered.into_iter().zip(suffixes) {
                if !seen.insert(suffix.clone()) {
                    diags.dropped(
                        "overload-conflict",
                        &item,
                        format!("{}: no unique overload suffix", v.describe()),
                    );
                    continue;
                }
                out.push(self.overload(&item, name, is_static, sig, Some(suffix)));
            }
        }
        if stringifier {
            out.push(to_string(owner));
        }
        out
    }

    fn overload(
        &self,
        item: &str,
        name: Option<&str>,
        is_static: bool,
        sig: Signature,
        suffix: Option<String>,
    ) -> Lowered {
        let label = name.map(|n| names::observable(n, Case::Camel));
        let mut func = Func {
            name: label.as_ref().map(|l| l.label.clone()).unwrap_or_default(),
            external_id: label.and_then(|l| l.external_id),
            overload: None,
            kind: match name {
                None => FuncKind::Constructor,
                Some(_) if is_static => FuncKind::Static,
                Some(_) => FuncKind::Func,
            },
            params: sig.params,
            result: Some(sig.result),
            docs: Vec::new(),
        };
        if let Some(suffix) = suffix {
            func.external_id = name.map(Into::into);
            if self.features.overloads {
                func.overload = Some(suffix);
            } else {
                func.name = format!("{}-{suffix}", func.name);
            }
        }
        Lowered {
            item: item.into(),
            func,
            marks: sig.marks,
        }
    }

    /// Drops overloads that #742 can't tell apart from an earlier one: the
    /// same arity, and no param whose distinguishable kinds are disjoint.
    fn distinguishable(
        &self,
        item: &str,
        lowered: Vec<(Variant, Signature)>,
        diags: &mut Diagnostics,
    ) -> Vec<(Variant, Signature)> {
        let mut kept: Vec<(Variant, Signature)> = Vec::new();
        for (v, sig) in lowered {
            let arity = sig.params.len();
            let conflict = kept.iter().find(|(other, other_sig)| {
                other_sig.params.len() == arity
                    && (0..arity).all(|i| {
                        let kinds = self.kinds(&other.args[i].ty);
                        self.kinds(&v.args[i].ty).iter().any(|k| kinds.contains(k))
                    })
            });
            match conflict {
                Some((other, _)) => diags.dropped(
                    "overload-conflict",
                    item,
                    format!(
                        "{} is indistinguishable from {}",
                        v.describe(),
                        other.describe()
                    ),
                ),
                None => kept.push((v, sig)),
            }
        }
        kept
    }
}

/// The overload suffix for each variant: its param names after the prefix
/// every overload shares, plus `n<k>` for unrolled variadics. If the names
/// don't tell the variants apart, their param types are used instead.
fn suffixes(lowered: &[(Variant, Signature)]) -> Vec<String> {
    let fixed = |v: &Variant| -> Vec<String> {
        let len = v.args.len() - v.extra.unwrap_or(0);
        v.args[..len]
            .iter()
            .map(|a| names::unobservable(&a.name))
            .collect()
    };
    let mut overloads: Vec<(usize, Vec<String>)> = Vec::new();
    for (v, _) in lowered {
        if !overloads.iter().any(|(i, _)| *i == v.overload) {
            overloads.push((v.overload, fixed(v)));
        }
    }
    let shared = match overloads.as_slice() {
        [(_, only)] => only.len(),
        [(_, first), rest @ ..] => (0..first.len())
            .take_while(|&i| rest.iter().all(|(_, names)| names.get(i) == first.get(i)))
            .count(),
        [] => 0,
    };
    let join = |parts: Vec<String>| {
        let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join("-")
        }
    };
    let by_name: Vec<String> = lowered
        .iter()
        .map(|(v, _)| {
            let names = fixed(v);
            let rest = names[shared.min(names.len())..].join("-");
            join(vec![
                rest,
                v.extra.map(|k| format!("n{k}")).unwrap_or_default(),
            ])
        })
        .collect();
    if by_name.iter().collect::<HashSet<_>>().len() == by_name.len() {
        return by_name;
    }
    lowered
        .iter()
        .map(|(_, sig)| join(sig.params.iter().map(|(_, t)| case_label(t)).collect()))
        .collect()
}
