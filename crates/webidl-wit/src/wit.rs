//! A WIT model covering what the generator emits, including the proposed
//! extensions, and a text printer for it.

use std::fmt::{self, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Bool,
    S8,
    U8,
    S16,
    U16,
    S32,
    U32,
    S64,
    U64,
    F32,
    F64,
    String,
    List(Box<Type>),
    Option(Box<Type>),
    Result(Option<Box<Type>>, Option<Box<Type>>),
    Map(Box<Type>, Box<Type>),
    /// A record, enum, alias or owned resource.
    Named(String),
    Borrow(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum FuncKind {
    Func,
    Static,
    Constructor,
    Get,
    Set,
    StaticGet,
    StaticSet,
}

impl FuncKind {
    pub fn is_static(&self) -> bool {
        matches!(
            self,
            FuncKind::Static | FuncKind::StaticGet | FuncKind::StaticSet
        )
    }
}

#[derive(Clone, Debug)]
pub struct Func {
    pub name: String,
    pub external_id: Option<String>,
    /// The suffix within an #742 overload set. The placeholder syntax
    /// `@overload(s) f: func()` desugars to `[overload]f.s`.
    pub overload: Option<String>,
    pub kind: FuncKind,
    pub params: Vec<(String, Type)>,
    pub result: Option<Type>,
    pub docs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Resource {
    pub name: String,
    pub external_id: Option<String>,
    pub parent: Option<String>,
    pub members: Vec<Func>,
    pub docs: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum TypeDef {
    Resource(Resource),
    Record {
        name: String,
        fields: Vec<(String, Type)>,
        docs: Vec<String>,
    },
    Enum {
        name: String,
        cases: Vec<String>,
        docs: Vec<String>,
    },
    Alias {
        name: String,
        ty: Type,
        docs: Vec<String>,
    },
    Union {
        name: String,
        cases: Vec<(String, Type)>,
        docs: Vec<String>,
    },
}

#[derive(Clone, Debug)]
pub struct Use {
    pub interface: String,
    /// `(name, alias)` pairs.
    pub names: Vec<(String, Option<String>)>,
}

#[derive(Clone, Debug, Default)]
pub struct Interface {
    pub name: String,
    pub docs: Vec<String>,
    pub uses: Vec<Use>,
    pub types: Vec<TypeDef>,
    pub funcs: Vec<Func>,
}

#[derive(Clone, Debug)]
pub struct WorldItem {
    /// A plain name, or `None` to use the interface's name.
    pub name: Option<String>,
    pub external_id: Option<String>,
    pub interface: String,
}

#[derive(Clone, Debug)]
pub struct World {
    pub name: String,
    pub imports: Vec<WorldItem>,
    /// Types the exported resources use.
    pub uses: Vec<Use>,
    /// Resources exported at the top level, for the #779 callbacks
    /// convention. WIT can't express these, so they're printed with the
    /// placeholder syntax `export resource r { ... }`.
    pub export_resources: Vec<Resource>,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub interfaces: Vec<Interface>,
    pub world: World,
}

const KEYWORDS: &[&str] = &[
    "use",
    "type",
    "func",
    "u8",
    "u16",
    "u32",
    "u64",
    "s8",
    "s16",
    "s32",
    "s64",
    "f32",
    "f64",
    "char",
    "resource",
    "own",
    "borrow",
    "record",
    "flags",
    "variant",
    "enum",
    "bool",
    "string",
    "option",
    "result",
    "future",
    "stream",
    "error-context",
    "list",
    "map",
    "as",
    "from",
    "static",
    "interface",
    "tuple",
    "world",
    "import",
    "export",
    "package",
    "constructor",
    "include",
    "with",
    "async",
    "union",
];

struct Id<'a>(&'a str);

impl fmt::Display for Id<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if KEYWORDS.contains(&self.0) {
            f.write_char('%')?;
        }
        f.write_str(self.0)
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Bool => f.write_str("bool"),
            Type::S8 => f.write_str("s8"),
            Type::U8 => f.write_str("u8"),
            Type::S16 => f.write_str("s16"),
            Type::U16 => f.write_str("u16"),
            Type::S32 => f.write_str("s32"),
            Type::U32 => f.write_str("u32"),
            Type::S64 => f.write_str("s64"),
            Type::U64 => f.write_str("u64"),
            Type::F32 => f.write_str("f32"),
            Type::F64 => f.write_str("f64"),
            Type::String => f.write_str("string"),
            Type::List(t) => write!(f, "list<{t}>"),
            Type::Option(t) => write!(f, "option<{t}>"),
            Type::Result(ok, err) => {
                let ok = ok.as_ref().map_or("_".to_string(), |t| t.to_string());
                match err {
                    Some(err) => write!(f, "result<{ok}, {err}>"),
                    None => write!(f, "result<{ok}>"),
                }
            }
            Type::Map(k, v) => write!(f, "map<{k}, {v}>"),
            Type::Named(n) => write!(f, "{}", Id(n)),
            Type::Borrow(n) => write!(f, "borrow<{}>", Id(n)),
        }
    }
}

fn docs(out: &mut String, indent: &str, docs: &[String]) {
    for line in docs {
        if line.is_empty() {
            writeln!(out, "{indent}///").unwrap();
        } else {
            writeln!(out, "{indent}/// {line}").unwrap();
        }
    }
}

fn external_id(out: &mut String, indent: &str, id: &Option<String>) {
    if let Some(id) = id {
        writeln!(out, "{indent}@external-id({id:?})").unwrap();
    }
}

fn func(out: &mut String, indent: &str, f: &Func) {
    docs(out, indent, &f.docs);
    if let Some(suffix) = &f.overload {
        writeln!(out, "{indent}@overload({suffix})").unwrap();
    }
    external_id(out, indent, &f.external_id);
    let params = f
        .params
        .iter()
        .map(|(n, t)| format!("{}: {t}", Id(n)))
        .collect::<Vec<_>>()
        .join(", ");
    let result = f
        .result
        .as_ref()
        .map(|t| format!(" -> {t}"))
        .unwrap_or_default();
    let name = Id(&f.name);
    let line = match f.kind {
        FuncKind::Func => format!("{name}: func({params}){result};"),
        FuncKind::Static => format!("{name}: static func({params}){result};"),
        FuncKind::Constructor => format!("constructor({params}){result};"),
        FuncKind::Get => format!("{name}: get(){result};"),
        FuncKind::Set => format!("{name}: set({params}){result};"),
        FuncKind::StaticGet => format!("{name}: static get(){result};"),
        FuncKind::StaticSet => format!("{name}: static set({params}){result};"),
    };
    writeln!(out, "{indent}{line}").unwrap();
}

/// Prints `r`, with `keyword` being `resource` or `export resource`.
fn resource(out: &mut String, keyword: &str, r: &Resource) {
    docs(out, "  ", &r.docs);
    external_id(out, "  ", &r.external_id);
    let parent = r
        .parent
        .as_ref()
        .map(|p| format!(": {}", Id(p)))
        .unwrap_or_default();
    if r.members.is_empty() {
        writeln!(out, "  {keyword} {}{parent};", Id(&r.name)).unwrap();
    } else {
        writeln!(out, "  {keyword} {}{parent} {{", Id(&r.name)).unwrap();
        for m in &r.members {
            func(out, "    ", m);
        }
        writeln!(out, "  }}").unwrap();
    }
}

fn uses(out: &mut String, uses: &[Use]) {
    for u in uses {
        let names = u
            .names
            .iter()
            .map(|(n, alias)| match alias {
                Some(a) => format!("{} as {}", Id(n), Id(a)),
                None => Id(n).to_string(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(out, "  use {}.{{{names}}};", Id(&u.interface)).unwrap();
    }
}

fn type_def(out: &mut String, t: &TypeDef) {
    match t {
        TypeDef::Resource(r) => resource(out, "resource", r),
        TypeDef::Record {
            name,
            fields,
            docs: d,
        } => {
            docs(out, "  ", d);
            writeln!(out, "  record {} {{", Id(name)).unwrap();
            for (n, t) in fields {
                writeln!(out, "    {}: {t},", Id(n)).unwrap();
            }
            writeln!(out, "  }}").unwrap();
        }
        TypeDef::Enum {
            name,
            cases,
            docs: d,
        } => {
            docs(out, "  ", d);
            writeln!(out, "  enum {} {{", Id(name)).unwrap();
            for c in cases {
                writeln!(out, "    {},", Id(c)).unwrap();
            }
            writeln!(out, "  }}").unwrap();
        }
        TypeDef::Alias { name, ty, docs: d } => {
            docs(out, "  ", d);
            writeln!(out, "  type {} = {ty};", Id(name)).unwrap();
        }
        TypeDef::Union {
            name,
            cases,
            docs: d,
        } => {
            docs(out, "  ", d);
            writeln!(out, "  union {} {{", Id(name)).unwrap();
            for (c, t) in cases {
                writeln!(out, "    {}({t}),", Id(c)).unwrap();
            }
            writeln!(out, "  }}").unwrap();
        }
    }
}

impl fmt::Display for Package {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::new();
        writeln!(out, "package {};", self.name).unwrap();
        for i in &self.interfaces {
            writeln!(out).unwrap();
            docs(&mut out, "", &i.docs);
            writeln!(out, "interface {} {{", Id(&i.name)).unwrap();
            uses(&mut out, &i.uses);
            for t in &i.types {
                type_def(&mut out, t);
            }
            for fun in &i.funcs {
                func(&mut out, "  ", fun);
            }
            writeln!(out, "}}").unwrap();
        }
        writeln!(out).unwrap();
        writeln!(out, "world {} {{", Id(&self.world.name)).unwrap();
        for item in &self.world.imports {
            external_id(&mut out, "  ", &item.external_id);
            match &item.name {
                Some(name) => {
                    writeln!(out, "  import {}: {};", Id(name), Id(&item.interface)).unwrap()
                }
                None => writeln!(out, "  import {};", Id(&item.interface)).unwrap(),
            }
        }
        uses(&mut out, &self.world.uses);
        for r in &self.world.export_resources {
            resource(&mut out, "export resource", r);
        }
        writeln!(out, "}}").unwrap();
        f.write_str(&out)
    }
}
