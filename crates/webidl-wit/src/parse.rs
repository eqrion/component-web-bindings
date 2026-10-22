//! Parse WebIDL sources with weedle, convert to the IR, and merge partials and
//! mixins.

use std::collections::BTreeMap;

use weedle::Definition;
use weedle::argument::Argument as WArgument;
use weedle::attribute::{ExtendedAttribute, ExtendedAttributeList, ExtendedAttributeValue};
use weedle::interface::{
    AsyncIterableInterfaceMember, InterfaceMember, IterableInterfaceMember, Special as WSpecial,
    StringifierOrInheritOrStatic, StringifierOrStatic,
};
use weedle::literal::{ConstValue, DefaultValue, FloatLit, IntegerLit};
use weedle::mixin::MixinMember;
use weedle::namespace::NamespaceMember;
use weedle::term;
use weedle::types::{
    AttributedType, ConstType, FloatingPointType, IntegerType, MayBeNull, NonAnyType,
    RecordKeyType, ReturnType, SingleType, Type as WType, UnionMemberType, UnionType,
};

use crate::diag::Diagnostics;
use crate::idl::*;

pub struct Source {
    pub name: String,
    pub text: String,
}

#[derive(Default)]
struct Builder {
    defs: Defs,
    partial_interfaces: Vec<(String, Vec<Member>)>,
    partial_namespaces: Vec<(String, Vec<Member>)>,
    partial_dictionaries: Vec<(String, Vec<DictionaryMember>)>,
    mixins: BTreeMap<String, Vec<Member>>,
    partial_mixins: Vec<(String, Vec<Member>)>,
    includes: Vec<(String, String)>,
}

pub fn parse(sources: &[&Source], diags: &mut Diagnostics) -> Defs {
    let mut b = Builder::default();
    for source in sources {
        match weedle::parse(&source.text) {
            Ok(defs) => {
                for def in &defs {
                    b.definition(def, diags);
                }
            }
            Err(weedle::Err::Error(e) | weedle::Err::Failure(e)) => {
                let offset = source.text.len() - e.input.len();
                let line = source.text[..offset].lines().count();
                diags.error(
                    "parse",
                    format!("{}:{line}", source.name),
                    "failed to parse definition",
                );
            }
            Err(weedle::Err::Incomplete(_)) => {
                diags.error("parse", &source.name, "unexpected end of input")
            }
        }
    }
    b.finish(diags)
}

fn insert<T>(map: &mut BTreeMap<String, T>, name: &str, value: T, diags: &mut Diagnostics) {
    if map.contains_key(name) {
        diags.error("duplicate-definition", name, "defined more than once");
    } else {
        map.insert(name.to_string(), value);
    }
}

impl Builder {
    fn definition(&mut self, def: &Definition<'_>, diags: &mut Diagnostics) {
        match def {
            Definition::Callback(d) => {
                let callback = Callback {
                    name: d.identifier.0.to_string(),
                    ret: return_type(&d.return_type),
                    args: arguments(&d.arguments.body.list),
                    constructor: d.constructor.is_some(),
                };
                insert(&mut self.defs.callbacks, d.identifier.0, callback, diags);
            }
            Definition::CallbackInterface(d) => {
                let interface = Interface {
                    name: d.identifier.0.to_string(),
                    parent: d.inheritance.map(|i| i.identifier.0.to_string()),
                    ext: ext_attrs(&d.attributes),
                    members: interface_members(&d.members.body, None),
                };
                insert(
                    &mut self.defs.callback_interfaces,
                    d.identifier.0,
                    interface,
                    diags,
                );
            }
            Definition::Interface(d) => {
                let interface = Interface {
                    name: d.identifier.0.to_string(),
                    parent: d.inheritance.map(|i| i.identifier.0.to_string()),
                    ext: ext_attrs(&d.attributes),
                    members: interface_members(&d.members.body, None),
                };
                insert(&mut self.defs.interfaces, d.identifier.0, interface, diags);
            }
            Definition::PartialInterface(d) => {
                let exposure = ext_attrs(&d.attributes).exposure();
                self.partial_interfaces.push((
                    d.identifier.0.to_string(),
                    interface_members(&d.members.body, exposure),
                ));
            }
            Definition::InterfaceMixin(d) => {
                let exposure = ext_attrs(&d.attributes).exposure();
                insert(
                    &mut self.mixins,
                    d.identifier.0,
                    mixin_members(&d.members.body, exposure),
                    diags,
                );
            }
            Definition::PartialInterfaceMixin(d) => {
                let exposure = ext_attrs(&d.attributes).exposure();
                self.partial_mixins.push((
                    d.identifier.0.to_string(),
                    mixin_members(&d.members.body, exposure),
                ));
            }
            Definition::Namespace(d) => {
                let namespace = Namespace {
                    name: d.identifier.0.to_string(),
                    ext: ext_attrs(&d.attributes),
                    members: namespace_members(&d.members.body, None),
                };
                insert(&mut self.defs.namespaces, d.identifier.0, namespace, diags);
            }
            Definition::PartialNamespace(d) => {
                let exposure = ext_attrs(&d.attributes).exposure();
                self.partial_namespaces.push((
                    d.identifier.0.to_string(),
                    namespace_members(&d.members.body, exposure),
                ));
            }
            Definition::Dictionary(d) => {
                let dictionary = Dictionary {
                    name: d.identifier.0.to_string(),
                    parent: d.inheritance.map(|i| i.identifier.0.to_string()),
                    members: dictionary_members(&d.members.body),
                };
                insert(
                    &mut self.defs.dictionaries,
                    d.identifier.0,
                    dictionary,
                    diags,
                );
            }
            Definition::PartialDictionary(d) => {
                self.partial_dictionaries.push((
                    d.identifier.0.to_string(),
                    dictionary_members(&d.members.body),
                ));
            }
            Definition::Enum(d) => {
                let e = Enum {
                    name: d.identifier.0.to_string(),
                    values: d
                        .values
                        .body
                        .list
                        .iter()
                        .map(|v| v.value.0.to_string())
                        .collect(),
                };
                insert(&mut self.defs.enums, d.identifier.0, e, diags);
            }
            Definition::Typedef(d) => {
                insert(
                    &mut self.defs.typedefs,
                    d.identifier.0,
                    ty(&d.type_.type_),
                    diags,
                );
            }
            Definition::IncludesStatement(d) => {
                self.includes.push((
                    d.lhs_identifier.0.to_string(),
                    d.rhs_identifier.0.to_string(),
                ));
            }
            Definition::Implements(d) => {
                diags.error(
                    "implements",
                    d.lhs_identifier.0,
                    "obsolete `implements` statement",
                );
            }
        }
    }

    fn finish(mut self, diags: &mut Diagnostics) -> Defs {
        for (name, members) in self.partial_mixins {
            match self.mixins.get_mut(&name) {
                Some(mixin) => mixin.extend(members),
                None => diags.error(
                    "missing-definition",
                    &name,
                    "partial interface mixin without a definition",
                ),
            }
        }
        for (name, members) in self.partial_interfaces {
            match self.defs.interfaces.get_mut(&name) {
                Some(interface) => interface.members.extend(members),
                None => diags.error(
                    "missing-definition",
                    &name,
                    "partial interface without a definition",
                ),
            }
        }
        for (interface, mixin) in self.includes {
            match (
                self.defs.interfaces.get_mut(&interface),
                self.mixins.get(&mixin),
            ) {
                (Some(interface), Some(mixin)) => interface.members.extend(mixin.iter().cloned()),
                (None, _) => diags.error(
                    "missing-definition",
                    &interface,
                    format!("includes {mixin}, but isn't defined"),
                ),
                (_, None) => diags.error(
                    "missing-definition",
                    &mixin,
                    format!("included by {interface}, but isn't defined"),
                ),
            }
        }
        for (name, members) in self.partial_namespaces {
            match self.defs.namespaces.get_mut(&name) {
                Some(namespace) => namespace.members.extend(members),
                None => diags.error(
                    "missing-definition",
                    &name,
                    "partial namespace without a definition",
                ),
            }
        }
        for (name, members) in self.partial_dictionaries {
            match self.defs.dictionaries.get_mut(&name) {
                Some(dictionary) => dictionary.members.extend(members),
                None => diags.error(
                    "missing-definition",
                    &name,
                    "partial dictionary without a definition",
                ),
            }
        }
        // Specs still refer to some interfaces by their legacy alias, e.g.
        // `SVGPoint` for `DOMPoint`.
        for interface in self.defs.interfaces.values() {
            for alias in interface.ext.list("LegacyWindowAlias").unwrap_or_default() {
                self.defs
                    .typedefs
                    .entry(alias)
                    .or_insert_with(|| Type::Named(interface.name.clone()));
            }
        }
        self.defs
    }
}

fn member(
    kind: MemberKind,
    attributes: &Option<ExtendedAttributeList<'_>>,
    container: &Option<Exposure>,
) -> Member {
    let ext = ext_attrs(attributes);
    let exposure = ext.exposure().or_else(|| container.clone());
    Member {
        kind,
        ext,
        exposure,
    }
}

fn interface_members(members: &[InterfaceMember<'_>], exposure: Option<Exposure>) -> Vec<Member> {
    members
        .iter()
        .map(|m| match m {
            InterfaceMember::Const(c) => member(const_member(c), &c.attributes, &exposure),
            InterfaceMember::Attribute(a) => {
                let kind = MemberKind::Attribute {
                    name: a.identifier.0.to_string(),
                    ty: ty(&a.type_.type_),
                    readonly: a.readonly.is_some(),
                    is_static: matches!(a.modifier, Some(StringifierOrInheritOrStatic::Static(_))),
                    stringifier: matches!(
                        a.modifier,
                        Some(StringifierOrInheritOrStatic::Stringifier(_))
                    ),
                };
                member(kind, &a.attributes, &exposure)
            }
            InterfaceMember::Constructor(c) => member(
                MemberKind::Constructor {
                    args: arguments(&c.args.body.list),
                },
                &c.attributes,
                &exposure,
            ),
            InterfaceMember::Operation(o) => {
                let kind = MemberKind::Operation {
                    name: o.identifier.map(|i| i.0.to_string()),
                    args: arguments(&o.args.body.list),
                    ret: return_type(&o.return_type),
                    is_static: matches!(o.modifier, Some(StringifierOrStatic::Static(_))),
                    special: o.special.map(|s| match s {
                        WSpecial::Getter(_) => Special::Getter,
                        WSpecial::Setter(_) => Special::Setter,
                        WSpecial::Deleter(_) => Special::Deleter,
                        WSpecial::LegacyCaller(_) => Special::LegacyCaller,
                    }),
                    stringifier: matches!(o.modifier, Some(StringifierOrStatic::Stringifier(_))),
                };
                member(kind, &o.attributes, &exposure)
            }
            InterfaceMember::Iterable(IterableInterfaceMember::Single(i)) => {
                let kind = MemberKind::Iterable {
                    key: None,
                    value: ty(&i.generics.body.type_),
                    is_async: false,
                };
                member(kind, &i.attributes, &exposure)
            }
            InterfaceMember::Iterable(IterableInterfaceMember::Double(i)) => {
                let (k, _, v) = &i.generics.body;
                let kind = MemberKind::Iterable {
                    key: Some(ty(&k.type_)),
                    value: ty(&v.type_),
                    is_async: false,
                };
                member(kind, &i.attributes, &exposure)
            }
            InterfaceMember::AsyncIterable(AsyncIterableInterfaceMember::Single(i)) => {
                let kind = MemberKind::Iterable {
                    key: None,
                    value: ty(&i.generics.body.type_),
                    is_async: true,
                };
                member(kind, &i.attributes, &exposure)
            }
            InterfaceMember::AsyncIterable(AsyncIterableInterfaceMember::Double(i)) => {
                let (k, _, v) = &i.generics.body;
                let kind = MemberKind::Iterable {
                    key: Some(ty(&k.type_)),
                    value: ty(&v.type_),
                    is_async: true,
                };
                member(kind, &i.attributes, &exposure)
            }
            InterfaceMember::Maplike(m) => {
                let (k, _, v) = &m.generics.body;
                let kind = MemberKind::Maplike {
                    key: ty(&k.type_),
                    value: ty(&v.type_),
                    readonly: m.readonly.is_some(),
                };
                member(kind, &m.attributes, &exposure)
            }
            InterfaceMember::Setlike(s) => {
                let kind = MemberKind::Setlike {
                    value: ty(&s.generics.body.type_),
                    readonly: s.readonly.is_some(),
                };
                member(kind, &s.attributes, &exposure)
            }
            InterfaceMember::Stringifier(s) => {
                member(MemberKind::Stringifier, &s.attributes, &exposure)
            }
        })
        .collect()
}

fn mixin_members(members: &[MixinMember<'_>], exposure: Option<Exposure>) -> Vec<Member> {
    members
        .iter()
        .map(|m| match m {
            MixinMember::Const(c) => member(const_member(c), &c.attributes, &exposure),
            MixinMember::Operation(o) => {
                let kind = MemberKind::Operation {
                    name: o.identifier.map(|i| i.0.to_string()),
                    args: arguments(&o.args.body.list),
                    ret: return_type(&o.return_type),
                    is_static: false,
                    special: None,
                    stringifier: o.stringifier.is_some(),
                };
                member(kind, &o.attributes, &exposure)
            }
            MixinMember::Attribute(a) => {
                let kind = MemberKind::Attribute {
                    name: a.identifier.0.to_string(),
                    ty: ty(&a.type_.type_),
                    readonly: a.readonly.is_some(),
                    is_static: false,
                    stringifier: a.stringifier.is_some(),
                };
                member(kind, &a.attributes, &exposure)
            }
            MixinMember::Stringifier(s) => {
                member(MemberKind::Stringifier, &s.attributes, &exposure)
            }
        })
        .collect()
}

fn namespace_members(members: &[NamespaceMember<'_>], exposure: Option<Exposure>) -> Vec<Member> {
    members
        .iter()
        .map(|m| match m {
            NamespaceMember::Operation(o) => {
                let kind = MemberKind::Operation {
                    name: o.identifier.map(|i| i.0.to_string()),
                    args: arguments(&o.args.body.list),
                    ret: return_type(&o.return_type),
                    is_static: false,
                    special: None,
                    stringifier: false,
                };
                member(kind, &o.attributes, &exposure)
            }
            NamespaceMember::Attribute(a) => {
                let kind = MemberKind::Attribute {
                    name: a.identifier.0.to_string(),
                    ty: ty(&a.type_.type_),
                    readonly: true,
                    is_static: false,
                    stringifier: false,
                };
                member(kind, &a.attributes, &exposure)
            }
            NamespaceMember::Const(c) => member(const_member(c), &c.attributes, &exposure),
        })
        .collect()
}

fn dictionary_members(
    members: &[weedle::dictionary::DictionaryMember<'_>],
) -> Vec<DictionaryMember> {
    members
        .iter()
        .map(|m| DictionaryMember {
            name: m.identifier.0.to_string(),
            ty: ty(&m.type_.type_),
            required: m.required.is_some(),
            default: m.default.as_ref().map(|d| default(&d.value)),
        })
        .collect()
}

fn const_member(c: &weedle::interface::ConstMember<'_>) -> MemberKind {
    let ty = match &c.const_type {
        ConstType::Integer(i) => nullable(integer(&i.type_), &i.q_mark),
        ConstType::FloatingPoint(f) => nullable(float(&f.type_), &f.q_mark),
        ConstType::Boolean(b) => nullable(Type::Boolean, &b.q_mark),
        ConstType::Byte(b) => nullable(Type::Byte, &b.q_mark),
        ConstType::Octet(o) => nullable(Type::Octet, &o.q_mark),
        ConstType::Identifier(i) => nullable(Type::Named(i.type_.0.to_string()), &i.q_mark),
    };
    let value = match &c.const_value {
        ConstValue::Boolean(b) => b.0.to_string(),
        ConstValue::Float(f) => float_lit(f).to_string(),
        ConstValue::Integer(i) => integer_lit(i).to_string(),
        ConstValue::Null(_) => "null".to_string(),
    };
    MemberKind::Const {
        name: c.identifier.0.to_string(),
        ty,
        value,
    }
}

fn arguments(args: &[WArgument<'_>]) -> Vec<Argument> {
    args.iter()
        .map(|a| match a {
            WArgument::Single(a) => Argument {
                name: a.identifier.0.to_string(),
                ty: ty(&a.type_.type_),
                optional: a.optional.is_some(),
                variadic: false,
                default: a.default.as_ref().map(|d| default(&d.value)),
            },
            WArgument::Variadic(a) => Argument {
                name: a.identifier.0.to_string(),
                ty: ty(&a.type_),
                optional: false,
                variadic: true,
                default: None,
            },
        })
        .collect()
}

fn default(value: &DefaultValue<'_>) -> Default {
    match value {
        DefaultValue::Null(_) => Default::Null,
        _ => Default::Other,
    }
}

fn ext_attrs(list: &Option<ExtendedAttributeList<'_>>) -> ExtAttrs {
    let Some(list) = list else {
        return ExtAttrs::default();
    };
    ExtAttrs(
        list.body
            .list
            .iter()
            .map(|a| match a {
                ExtendedAttribute::ArgList(a) => ExtAttr {
                    name: a.identifier.0.to_string(),
                    value: ExtAttrValue::Args,
                },
                ExtendedAttribute::NamedArgList(a) => ExtAttr {
                    name: a.lhs_identifier.0.to_string(),
                    value: ExtAttrValue::Value(a.rhs_identifier.0.to_string()),
                },
                ExtendedAttribute::IdentList(a) => ExtAttr {
                    name: a.identifier.0.to_string(),
                    value: ExtAttrValue::List(
                        a.list.body.list.iter().map(ext_attr_value).collect(),
                    ),
                },
                ExtendedAttribute::Wildcard(a) => ExtAttr {
                    name: a.identifier.0.to_string(),
                    value: ExtAttrValue::Wildcard,
                },
                ExtendedAttribute::Ident(a) => ExtAttr {
                    name: a.lhs_identifier.0.to_string(),
                    value: ExtAttrValue::Value(ext_attr_value(&a.rhs)),
                },
                ExtendedAttribute::NoArgs(a) => ExtAttr {
                    name: a.0.0.to_string(),
                    value: ExtAttrValue::None,
                },
            })
            .collect(),
    )
}

fn ext_attr_value(v: &ExtendedAttributeValue<'_>) -> String {
    match v {
        ExtendedAttributeValue::Float(f) => float_lit(f).to_string(),
        ExtendedAttributeValue::Integer(i) => integer_lit(i).to_string(),
        ExtendedAttributeValue::String(s) => s.0.to_string(),
        ExtendedAttributeValue::Identifier(i) => i.0.to_string(),
    }
}

fn integer_lit<'a>(i: &IntegerLit<'a>) -> &'a str {
    match i {
        IntegerLit::Dec(d) => d.0,
        IntegerLit::Hex(h) => h.0,
        IntegerLit::Oct(o) => o.0,
    }
}

fn float_lit<'a>(f: &FloatLit<'a>) -> &'a str {
    match f {
        FloatLit::Value(v) => v.0,
        FloatLit::NegInfinity(_) => "-Infinity",
        FloatLit::Infinity(_) => "Infinity",
        FloatLit::NaN(_) => "NaN",
    }
}

fn nullable(ty: Type, q_mark: &Option<term::QMark>) -> Type {
    match q_mark {
        Some(_) => Type::Nullable(Box::new(ty)),
        None => ty,
    }
}

fn may_be_null<T>(t: &MayBeNull<T>, f: impl FnOnce(&T) -> Type) -> Type {
    nullable(f(&t.type_), &t.q_mark)
}

fn return_type(r: &ReturnType<'_>) -> Type {
    match r {
        ReturnType::Undefined(_) => Type::Undefined,
        ReturnType::Type(t) => ty(t),
    }
}

fn ty(t: &WType<'_>) -> Type {
    match t {
        WType::Single(SingleType::Any(_)) => Type::Any,
        WType::Single(SingleType::NonAny(n)) => non_any(n),
        WType::Union(u) => may_be_null(u, union),
    }
}

fn union(u: &UnionType<'_>) -> Type {
    Type::Union(
        u.body
            .list
            .iter()
            .map(|m| match m {
                UnionMemberType::Single(s) => non_any(&s.type_),
                UnionMemberType::Union(u) => may_be_null(u, union),
            })
            .collect(),
    )
}

fn attributed(t: &AttributedType<'_>) -> Box<Type> {
    Box::new(ty(&t.type_))
}

fn integer(i: &IntegerType) -> Type {
    match i {
        IntegerType::LongLong(l) if l.unsigned.is_some() => Type::UnsignedLongLong,
        IntegerType::LongLong(_) => Type::LongLong,
        IntegerType::Long(l) if l.unsigned.is_some() => Type::UnsignedLong,
        IntegerType::Long(_) => Type::Long,
        IntegerType::Short(s) if s.unsigned.is_some() => Type::UnsignedShort,
        IntegerType::Short(_) => Type::Short,
    }
}

fn float(f: &FloatingPointType) -> Type {
    match f {
        FloatingPointType::Float(_) => Type::Float,
        FloatingPointType::Double(_) => Type::Double,
    }
}

fn named(name: &str, q_mark: &Option<term::QMark>) -> Type {
    nullable(Type::Named(name.to_string()), q_mark)
}

fn non_any(n: &NonAnyType<'_>) -> Type {
    match n {
        NonAnyType::Promise(p) => Type::Promise(Box::new(return_type(&p.generics.body))),
        NonAnyType::Integer(i) => may_be_null(i, integer),
        NonAnyType::FloatingPoint(f) => may_be_null(f, float),
        NonAnyType::Boolean(b) => nullable(Type::Boolean, &b.q_mark),
        NonAnyType::Byte(b) => nullable(Type::Byte, &b.q_mark),
        NonAnyType::Octet(o) => nullable(Type::Octet, &o.q_mark),
        NonAnyType::ByteString(s) => nullable(Type::ByteString, &s.q_mark),
        NonAnyType::DOMString(s) => nullable(Type::DOMString, &s.q_mark),
        NonAnyType::USVString(s) => nullable(Type::USVString, &s.q_mark),
        NonAnyType::Sequence(s) => may_be_null(s, |s| Type::Sequence(attributed(&s.generics.body))),
        NonAnyType::AsyncSequence(s) => {
            may_be_null(s, |s| Type::AsyncSequence(attributed(&s.generics.body)))
        }
        NonAnyType::Object(o) => nullable(Type::Object, &o.q_mark),
        NonAnyType::Symbol(s) => nullable(Type::Symbol, &s.q_mark),
        NonAnyType::BigInt(b) => nullable(Type::BigInt, &b.q_mark),
        NonAnyType::Error(e) => named("Error", &e.q_mark),
        NonAnyType::ArrayBuffer(b) => named("ArrayBuffer", &b.q_mark),
        NonAnyType::DataView(b) => named("DataView", &b.q_mark),
        NonAnyType::Int8Array(b) => named("Int8Array", &b.q_mark),
        NonAnyType::Int16Array(b) => named("Int16Array", &b.q_mark),
        NonAnyType::Int32Array(b) => named("Int32Array", &b.q_mark),
        NonAnyType::Uint8Array(b) => named("Uint8Array", &b.q_mark),
        NonAnyType::Uint16Array(b) => named("Uint16Array", &b.q_mark),
        NonAnyType::Uint32Array(b) => named("Uint32Array", &b.q_mark),
        NonAnyType::Uint8ClampedArray(b) => named("Uint8ClampedArray", &b.q_mark),
        NonAnyType::Float32Array(b) => named("Float32Array", &b.q_mark),
        NonAnyType::Float64Array(b) => named("Float64Array", &b.q_mark),
        NonAnyType::ArrayBufferView(b) => named("ArrayBufferView", &b.q_mark),
        NonAnyType::BufferSource(b) => named("BufferSource", &b.q_mark),
        NonAnyType::FrozenArrayType(f) => {
            may_be_null(f, |f| Type::FrozenArray(attributed(&f.generics.body)))
        }
        NonAnyType::ObservableArrayType(o) => {
            may_be_null(o, |o| Type::ObservableArray(attributed(&o.generics.body)))
        }
        NonAnyType::RecordType(r) => may_be_null(r, |r| {
            let (key, _, value) = &r.generics.body;
            let key = match key.as_ref() {
                RecordKeyType::Byte(_) => Type::ByteString,
                RecordKeyType::DOM(_) => Type::DOMString,
                RecordKeyType::USV(_) => Type::USVString,
                RecordKeyType::NonAny(n) => non_any(n),
            };
            Type::Record(Box::new(key), attributed(value))
        }),
        NonAnyType::Undefined(u) => nullable(Type::Undefined, &u.q_mark),
        NonAnyType::Identifier(i) => named(i.type_.0, &i.q_mark),
    }
}
