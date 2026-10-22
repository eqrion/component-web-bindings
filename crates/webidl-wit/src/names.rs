//! Mapping WebIDL identifiers to WIT labels, per the JS-API's `CamelCase` and
//! `PascalCase`.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Case {
    /// Members and fields, read with `CamelCase`.
    Camel,
    /// Types, read with `PascalCase`.
    Pascal,
}

/// A WIT label, plus the external-id needed when `JSName` can't produce the
/// original identifier from the label.
#[derive(Clone, Debug, PartialEq)]
pub struct Name {
    pub label: String,
    pub external_id: Option<String>,
}

/// The label for a name JS looks up. Falls back to a sanitized label with an
/// external-id when the identifier doesn't round-trip.
pub fn observable(ident: &str, case: Case) -> Name {
    match exact(ident, case) {
        Some(label) => Name {
            label,
            external_id: None,
        },
        None => Name {
            label: sanitize(ident),
            external_id: Some(ident.to_string()),
        },
    }
}

/// The label for a name JS never sees.
pub fn unobservable(ident: &str) -> String {
    let label = fragments(ident)
        .iter()
        .map(|f| classify(f))
        .collect::<Vec<_>>()
        .join("-");
    if is_label(&label) {
        label
    } else {
        sanitize(ident)
    }
}

/// The label that round-trips to `ident` through `case`, if any.
pub fn exact(ident: &str, case: Case) -> Option<String> {
    let label = fragments(ident)
        .iter()
        .map(|f| classify(f))
        .collect::<Vec<_>>()
        .join("-");
    let round_trip = match case {
        Case::Camel => camel_case(&label),
        Case::Pascal => pascal_case(&label),
    };
    (is_label(&label) && round_trip == ident).then_some(label)
}

/// A sanitized label: every fragment lowercased, `_` and `-` treated as
/// boundaries.
pub fn sanitize(ident: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for part in ident.split(['_', '-']) {
        for f in fragments(part) {
            let f = f.to_ascii_lowercase();
            match out.last_mut() {
                Some(last) if f.starts_with(|c: char| c.is_ascii_digit()) => last.push_str(&f),
                _ => out.push(f),
            }
        }
    }
    let label = out.join("-");
    if label.starts_with(|c: char| c.is_ascii_lowercase()) {
        label
    } else {
        format!("x-{label}")
    }
}

/// Splits at lowercase-to-uppercase and acronym-to-word boundaries. Digits
/// stay attached to the fragment before them.
fn fragments(ident: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = ident.char_indices().collect();
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        let (pos, c) = chars[i];
        let prev = chars[i - 1].1;
        let next = chars.get(i + 1).map(|&(_, c)| c);
        let boundary = c.is_ascii_uppercase()
            && (prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase())));
        if boundary {
            out.push(&ident[start..pos]);
            start = pos;
        }
    }
    if start < ident.len() {
        out.push(&ident[start..]);
    }
    out
}

fn classify(fragment: &str) -> String {
    if is_acronym(fragment) {
        fragment.to_string()
    } else {
        fragment.to_ascii_lowercase()
    }
}

fn is_acronym(f: &str) -> bool {
    f.starts_with(|c: char| c.is_ascii_uppercase())
        && f.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn is_word(f: &str) -> bool {
    f.starts_with(|c: char| c.is_ascii_lowercase())
        && f.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

pub fn is_label(label: &str) -> bool {
    !label.is_empty() && label.split('-').all(|f| is_word(f) || is_acronym(f))
}

fn capitalize(fragment: &str) -> String {
    let mut chars = fragment.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

pub fn pascal_case(label: &str) -> String {
    label.split('-').map(capitalize).collect()
}

pub fn camel_case(label: &str) -> String {
    let mut parts = label.split('-');
    let first = parts.next().unwrap_or_default().to_ascii_lowercase();
    first + &parts.map(capitalize).collect::<String>()
}

/// A name in an instance type, for strong-uniqueness checking.
pub enum Item<'a> {
    /// A type, plain function or `[get]`.
    Plain(&'a str),
    /// A `[set]`.
    Set(&'a str),
    Constructor(&'a str),
    /// A `[method]` or `[static]` member, with `set` for `[set]` accessors.
    Member {
        resource: &'a str,
        name: &'a str,
        set: bool,
    },
    /// An #742 overload, of a resource member if `resource` is set. #742
    /// doesn't specify canonicalization yet, so the suffix just has to be
    /// unique within the set.
    Overload {
        resource: Option<&'a str>,
        name: &'a str,
        suffix: &'a str,
    },
}

/// Tracks the canonicalized names of one scope.
#[derive(Default)]
pub struct Scope(HashSet<String>);

impl Scope {
    /// Returns false if `item` isn't strongly-unique against what's already
    /// in the scope.
    pub fn insert(&mut self, item: Item<'_>) -> bool {
        let canon = |s: &str| s.replace('-', "").to_ascii_lowercase();
        let key = match item {
            Item::Plain(l) => canon(l),
            Item::Set(l) => format!("[set]{}", canon(l)),
            Item::Constructor(r) => format!("[constructor]{}", canon(r)),
            Item::Member {
                resource,
                name,
                set,
            } => {
                let (r, n) = (canon(resource), canon(name));
                if r == n {
                    n
                } else if set {
                    format!("[set]{r}.{n}")
                } else {
                    format!("{r}.{n}")
                }
            }
            Item::Overload {
                resource,
                name,
                suffix,
            } => {
                let r = resource.map(|r| canon(r) + ".").unwrap_or_default();
                format!("[overload]{r}{}.{}", canon(name), canon(suffix))
            }
        };
        self.0.insert(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for (ident, case, label) in [
            ("getElementById", Case::Camel, "get-element-by-id"),
            ("innerHTML", Case::Camel, "inner-HTML"),
            ("XMLHttpRequest", Case::Pascal, "XML-http-request"),
            (
                "WebGL2RenderingContext",
                Case::Pascal,
                "web-GL2-rendering-context",
            ),
            ("texImage2D", Case::Camel, "tex-image2-D"),
            ("Float32Array", Case::Pascal, "float32-array"),
            ("URL", Case::Pascal, "URL"),
            ("iOS", Case::Camel, "i-OS"),
        ] {
            assert_eq!(exact(ident, case).as_deref(), Some(label), "{ident}");
        }
    }

    #[test]
    fn falls_back_to_external_id() {
        assert_eq!(
            observable("URL", Case::Camel),
            Name {
                label: "url".into(),
                external_id: Some("URL".into())
            }
        );
        assert_eq!(
            observable("COLOR_BUFFER_BIT", Case::Camel),
            Name {
                label: "color-buffer-bit".into(),
                external_id: Some("COLOR_BUFFER_BIT".into())
            }
        );
        assert_eq!(sanitize("a_1"), "a1");
    }

    #[test]
    fn strong_uniqueness() {
        let mut scope = Scope::default();
        assert!(scope.insert(Item::Plain("document")));
        assert!(!scope.insert(Item::Plain("document")));
        assert!(scope.insert(Item::Set("document")));
        assert!(scope.insert(Item::Member {
            resource: "node",
            name: "append-child",
            set: false
        }));
        assert!(!scope.insert(Item::Member {
            resource: "node",
            name: "appendChild",
            set: false
        }));
        assert!(scope.insert(Item::Plain("window")));
        assert!(!scope.insert(Item::Member {
            resource: "window",
            name: "window",
            set: false
        }));
        assert!(scope.insert(Item::Plain("inner-HTML")));
        assert!(!scope.insert(Item::Plain("innerhtml")));
    }
}
