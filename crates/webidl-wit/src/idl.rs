//! Owned WebIDL IR, decoupled from the weedle AST.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    Any,
    Undefined,
    Boolean,
    Byte,
    Octet,
    Short,
    UnsignedShort,
    Long,
    UnsignedLong,
    LongLong,
    UnsignedLongLong,
    Float,
    Double,
    BigInt,
    DOMString,
    USVString,
    ByteString,
    Object,
    Symbol,
    /// An interface, dictionary, enum, typedef or callback, or a buffer type
    /// like `ArrayBuffer` and `Uint8Array`.
    Named(String),
    Sequence(Box<Type>),
    FrozenArray(Box<Type>),
    ObservableArray(Box<Type>),
    AsyncSequence(Box<Type>),
    Record(Box<Type>, Box<Type>),
    Promise(Box<Type>),
    /// The promise resource for `Promise<T>`, as a case of the union a
    /// promise param lowers through. Never parsed.
    PromiseHandle(Box<Type>),
    Union(Vec<Type>),
    Nullable(Box<Type>),
}

#[derive(Clone, Debug, Default)]
pub struct ExtAttrs(pub Vec<ExtAttr>);

#[derive(Clone, Debug)]
pub struct ExtAttr {
    pub name: String,
    pub value: ExtAttrValue,
}

#[derive(Clone, Debug)]
pub enum ExtAttrValue {
    None,
    Wildcard,
    Value(String),
    List(Vec<String>),
    Args,
}

impl ExtAttrs {
    pub fn get(&self, name: &str) -> Option<&ExtAttrValue> {
        self.0.iter().find(|a| a.name == name).map(|a| &a.value)
    }

    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// The value of `[name=x]` or `[name=(x, y)]` as a list.
    pub fn list(&self, name: &str) -> Option<Vec<String>> {
        match self.get(name)? {
            ExtAttrValue::Value(v) => Some(vec![v.clone()]),
            ExtAttrValue::List(l) => Some(l.clone()),
            _ => None,
        }
    }

    pub fn exposure(&self) -> Option<Exposure> {
        match self.get("Exposed")? {
            ExtAttrValue::Wildcard => Some(Exposure::All),
            _ => self.list("Exposed").map(Exposure::Globals),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Exposure {
    All,
    Globals(Vec<String>),
}

impl Exposure {
    pub fn includes(&self, global_names: &[String]) -> bool {
        match self {
            Exposure::All => true,
            Exposure::Globals(names) => names.iter().any(|n| global_names.contains(n)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Default {
    Null,
    Other,
}

#[derive(Clone, Debug)]
pub struct Argument {
    pub name: String,
    pub ty: Type,
    pub optional: bool,
    pub variadic: bool,
    pub default: Option<Default>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Special {
    Getter,
    Setter,
    Deleter,
    LegacyCaller,
}

#[derive(Clone, Debug)]
pub enum MemberKind {
    Const {
        name: String,
        ty: Type,
        value: String,
    },
    Attribute {
        name: String,
        ty: Type,
        readonly: bool,
        is_static: bool,
        stringifier: bool,
    },
    Operation {
        name: Option<String>,
        args: Vec<Argument>,
        ret: Type,
        is_static: bool,
        special: Option<Special>,
        stringifier: bool,
    },
    Constructor {
        args: Vec<Argument>,
    },
    Stringifier,
    Iterable {
        key: Option<Type>,
        value: Type,
        is_async: bool,
    },
    Maplike {
        key: Type,
        value: Type,
        readonly: bool,
    },
    Setlike {
        value: Type,
        readonly: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Member {
    pub kind: MemberKind,
    pub ext: ExtAttrs,
    /// The member's effective exposure, if it narrows the containing
    /// definition's (from the member itself, a partial or a mixin).
    pub exposure: Option<Exposure>,
}

impl Member {
    pub fn name(&self) -> Option<&str> {
        match &self.kind {
            MemberKind::Const { name, .. } | MemberKind::Attribute { name, .. } => Some(name),
            MemberKind::Operation { name, .. } => name.as_deref(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Interface {
    pub name: String,
    pub parent: Option<String>,
    pub ext: ExtAttrs,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug)]
pub struct Namespace {
    pub name: String,
    pub ext: ExtAttrs,
    pub members: Vec<Member>,
}

#[derive(Clone, Debug)]
pub struct DictionaryMember {
    pub name: String,
    pub ty: Type,
    pub required: bool,
    pub default: Option<Default>,
}

#[derive(Clone, Debug)]
pub struct Dictionary {
    pub name: String,
    pub parent: Option<String>,
    pub members: Vec<DictionaryMember>,
}

#[derive(Clone, Debug)]
pub struct Enum {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Callback {
    pub name: String,
    pub ret: Type,
    pub args: Vec<Argument>,
    pub constructor: bool,
}

/// All definitions after merging partials and mixins.
#[derive(Debug, Default)]
pub struct Defs {
    pub interfaces: BTreeMap<String, Interface>,
    pub namespaces: BTreeMap<String, Namespace>,
    pub dictionaries: BTreeMap<String, Dictionary>,
    pub enums: BTreeMap<String, Enum>,
    pub typedefs: BTreeMap<String, Type>,
    pub callbacks: BTreeMap<String, Callback>,
    pub callback_interfaces: BTreeMap<String, Interface>,
}
