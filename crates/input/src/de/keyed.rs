//! An externally tagged enum read from and written as a single mapping whose
//! [`VariantKey::KEY`] entry names the variant.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, Unexpected,
    VariantAccess, Visitor,
};
use serde::ser::{
    self, Impossible, SerializeMap, SerializeStruct, SerializeStructVariant, Serializer,
};
use serde::{Deserialize, Serialize, forward_to_deserialize_any};

use super::error::Error;
use super::node::{NodeDe, Parent};
use crate::format::{Format, Resolved, Wanted};
use crate::tree::{Node, NodeKind};

/// The name a [`Keyed`] asks its struct read for, which only this crate's
/// Deserializer answers.
pub(super) const NAME: &str = "ctl_input::de::Keyed";

/// The mapping key that names the variant of an enum read through [`Keyed`].
///
/// The enum itself derives `serde::Deserialize` without `#[serde(tag = ...)]`,
/// so serde never buffers its fields through `Content`.
pub trait VariantKey {
    /// The key in the mapping that holds the variant name, such as `"type"` or
    /// `"kind"`.
    const KEY: &'static str;
}

/// An externally tagged enum read from a mapping whose [`VariantKey::KEY`]
/// entry names the variant and whose remaining entries hold that variant's
/// fields.
///
/// Unlike `#[serde(tag = "...")]`, `Keyed<T>` reads directly from the located
/// tree without serde's content buffer: each scalar follows its format's rules
/// and each fault sits on its own node.
///
/// Reading `Keyed<T>` through any other Deserializer fails with an error
/// naming `ctl-input`. Serializing `Keyed<T>` writes one mapping with
/// [`VariantKey::KEY`] first, followed by the variant's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Keyed<T>(
    /// The enum value.
    pub T,
);

struct KeyFields<T>(PhantomData<T>);

impl<T: VariantKey> KeyFields<T> {
    const FIELDS: &'static [&'static str] = &[T::KEY];
}

impl<'de, T: Deserialize<'de> + VariantKey> Deserialize<'de> for Keyed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_struct(NAME, KeyFields::<T>::FIELDS, KeyedVisitor(PhantomData))
    }
}

struct KeyedVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for KeyedVisitor<T> {
    type Value = Keyed<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a keyed enum read through ctl-input")
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Keyed<T>, D::Error> {
        T::deserialize(deserializer).map(Keyed)
    }

    fn visit_map<A: MapAccess<'de>>(self, _map: A) -> Result<Keyed<T>, A::Error> {
        Err(de::Error::custom(
            "Keyed<T> can only be deserialized through ctl-input",
        ))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, _seq: A) -> Result<Keyed<T>, A::Error> {
        Err(de::Error::custom(
            "Keyed<T> can only be deserialized through ctl-input",
        ))
    }
}

/// The Deserializer handed to `T` inside [`Keyed<T>`].
pub(super) struct KeyedDe<'de> {
    node: NodeDe<'de>,
    key: &'static str,
}

impl<'de> KeyedDe<'de> {
    pub(super) fn new(node: NodeDe<'de>, key: &'static str) -> Self {
        Self { node, key }
    }
}

impl<'de> Deserializer<'de> for KeyedDe<'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Error> {
        Err(de::Error::custom(
            "Keyed<T> requires an externally tagged enum",
        ))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let NodeKind::Mapping(entries) = self.node.node().kind() else {
            return Err(Error::expected_kind("a mapping", self.node.found()));
        };
        let Some(key_index) = find_key(entries, self.node.format(), self.key) else {
            return Err(de::Error::missing_field(self.key));
        };
        visitor.visit_enum(KeyedEnumAccess {
            format: self.node.format(),
            entries,
            key_index,
        })
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
        option unit unit_struct newtype_struct seq tuple tuple_struct map struct identifier
        ignored_any
    }
}

fn find_key(entries: &[(Node, Node)], format: &'static dyn Format, target: &str) -> Option<usize> {
    entries.iter().position(|(key, _)| {
        let NodeKind::Scalar(scalar) = key.kind() else {
            return false;
        };
        matches!(
            format.resolve(scalar, key.tag(), Wanted::Str),
            Ok(Resolved::Str(text)) if text == target
        )
    })
}

struct KeyedEnumAccess<'de> {
    format: &'static dyn Format,
    entries: &'de [(Node, Node)],
    key_index: usize,
}

impl<'de> EnumAccess<'de> for KeyedEnumAccess<'de> {
    type Error = Error;
    type Variant = KeyedVariant<'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), Error> {
        let (key_node, value_node) = &self.entries[self.key_index];
        let variant = NodeDe::new(value_node, self.format, Parent::Key(key_node)).seeded(seed)?;
        Ok((
            variant,
            KeyedVariant {
                format: self.format,
                entries: self.entries,
                key_index: self.key_index,
            },
        ))
    }
}

struct KeyedVariant<'de> {
    format: &'static dyn Format,
    entries: &'de [(Node, Node)],
    key_index: usize,
}

impl<'de> VariantAccess<'de> for KeyedVariant<'de> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(RestMappingDe {
            format: self.format,
            entries: self.entries,
            key_index: self.key_index,
        })
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, _visitor: V) -> Result<V::Value, Error> {
        Err(Error::expected_kind(
            "a struct, newtype, or unit variant",
            "a tuple variant".to_owned(),
        ))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let mut access = RestEntries::new(self.entries, self.key_index, self.format);
        visitor
            .visit_map(&mut access)
            .map_err(|error| NodeDe::claim_duplicate(error, access.last_key()))
    }
}

/// The remaining entries of a keyed enum mapping, skipping the variant key.
struct RestEntries<'de> {
    entries: &'de [(Node, Node)],
    index: usize,
    skip: usize,
    format: &'static dyn Format,
    key: Option<&'de Node>,
    value: Option<&'de Node>,
}

impl<'de> RestEntries<'de> {
    fn new(entries: &'de [(Node, Node)], skip: usize, format: &'static dyn Format) -> Self {
        Self {
            entries,
            index: 0,
            skip,
            format,
            key: None,
            value: None,
        }
    }

    fn last_key(&self) -> Option<&'de Node> {
        self.key
    }
}

impl<'de> MapAccess<'de> for RestEntries<'de> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        if self.index == self.skip {
            self.index += 1;
        }
        let Some((key, value)) = self.entries.get(self.index) else {
            return Ok(None);
        };
        self.index += 1;
        self.key = Some(key);
        self.value = Some(value);
        NodeDe::new(key, self.format, Parent::Item)
            .seeded(seed)
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let (Some(key), Some(value)) = (self.key, self.value.take()) else {
            return Err(de::Error::custom("a value was read before its key"));
        };
        NodeDe::new(value, self.format, Parent::Key(key)).seeded(seed)
    }

    fn size_hint(&self) -> Option<usize> {
        let remaining = self.entries.len().saturating_sub(self.index);
        let adjust = usize::from(self.index <= self.skip && self.skip < self.entries.len());
        Some(remaining.saturating_sub(adjust))
    }
}

/// Deserializes a newtype variant's payload from the mapping's remaining
/// entries, rejecting scalar or sequence payloads on the mapping node.
struct RestMappingDe<'de> {
    format: &'static dyn Format,
    entries: &'de [(Node, Node)],
    key_index: usize,
}

impl<'de> RestMappingDe<'de> {
    fn mapping<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let mut access = RestEntries::new(self.entries, self.key_index, self.format);
        visitor
            .visit_map(&mut access)
            .map_err(|error| NodeDe::claim_duplicate(error, access.last_key()))
    }
}

macro_rules! expect_mapping_only {
    ($($method:ident),* $(,)?) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            Err(de::Error::invalid_type(Unexpected::Other("a mapping"), &visitor))
        }
    )*};
}

impl<'de> Deserializer<'de> for RestMappingDe<'de> {
    type Error = Error;

    expect_mapping_only! {
        deserialize_bool,
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_i128,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_u128,
        deserialize_f32,
        deserialize_f64,
        deserialize_char,
        deserialize_str,
        deserialize_string,
        deserialize_bytes,
        deserialize_byte_buf,
        deserialize_option,
        deserialize_unit,
        deserialize_seq,
        deserialize_identifier,
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.mapping(visitor)
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        Err(de::Error::invalid_type(
            Unexpected::Other("a mapping"),
            &visitor,
        ))
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        Err(de::Error::invalid_type(
            Unexpected::Other("a mapping"),
            &visitor,
        ))
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        Err(de::Error::invalid_type(
            Unexpected::Other("a mapping"),
            &visitor,
        ))
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.mapping(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.mapping(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        Err(de::Error::invalid_type(
            Unexpected::Other("a mapping"),
            &visitor,
        ))
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }
}

impl<T: Serialize + VariantKey> Serialize for Keyed<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(KeyedSerializer {
            inner: serializer,
            key: T::KEY,
        })
    }
}

struct KeyedSerializer<S> {
    inner: S,
    key: &'static str,
}

macro_rules! unsupported_ser_primitives {
    ($msg:expr, $($method:ident($ty:ty)),* $(,)?) => {$(
        fn $method(self, _v: $ty) -> Result<Self::Ok, Self::Error> {
            Err(ser::Error::custom($msg))
        }
    )*};
}

const NOT_ENUM_MSG: &str = "Keyed<T> can only serialize an externally tagged enum with unit, struct, or newtype-struct variants";

impl<S: Serializer> Serializer for KeyedSerializer<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = Impossible<S::Ok, S::Error>;
    type SerializeTuple = Impossible<S::Ok, S::Error>;
    type SerializeTupleStruct = Impossible<S::Ok, S::Error>;
    type SerializeTupleVariant = Impossible<S::Ok, S::Error>;
    type SerializeMap = Impossible<S::Ok, S::Error>;
    type SerializeStruct = Impossible<S::Ok, S::Error>;
    type SerializeStructVariant = KeyedMap<S::SerializeMap>;

    unsupported_ser_primitives! {
        NOT_ENUM_MSG,
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_str(&str),
        serialize_bytes(&[u8]),
    }

    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_some<T: ?Sized + Serialize>(self, _value: &T) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        let mut map = self.inner.serialize_map(Some(1))?;
        map.serialize_entry(self.key, variant)?;
        map.end()
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        value.serialize(NewtypePayloadSerializer {
            inner: self.inner,
            key: self.key,
            variant,
        })
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Err(ser::Error::custom(NOT_ENUM_MSG))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        let mut map = self.inner.serialize_map(Some(len + 1))?;
        map.serialize_entry(self.key, variant)?;
        Ok(KeyedMap(map))
    }
}

struct NewtypePayloadSerializer<S> {
    inner: S,
    key: &'static str,
    variant: &'static str,
}

const NOT_STRUCT_PAYLOAD_MSG: &str =
    "Keyed<T> newtype variant payload must serialize as a struct or map";

impl<S: Serializer> Serializer for NewtypePayloadSerializer<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = Impossible<S::Ok, S::Error>;
    type SerializeTuple = Impossible<S::Ok, S::Error>;
    type SerializeTupleStruct = Impossible<S::Ok, S::Error>;
    type SerializeTupleVariant = Impossible<S::Ok, S::Error>;
    type SerializeMap = KeyedMap<S::SerializeMap>;
    type SerializeStruct = KeyedMap<S::SerializeMap>;
    type SerializeStructVariant = Impossible<S::Ok, S::Error>;

    unsupported_ser_primitives! {
        NOT_STRUCT_PAYLOAD_MSG,
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_str(&str),
        serialize_bytes(&[u8]),
    }

    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_some<T: ?Sized + Serialize>(self, _value: &T) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<Self::Ok, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        let mut map = self.inner.serialize_map(len.map(|count| count + 1))?;
        map.serialize_entry(self.key, self.variant)?;
        Ok(KeyedMap(map))
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        let mut map = self.inner.serialize_map(Some(len + 1))?;
        map.serialize_entry(self.key, self.variant)?;
        Ok(KeyedMap(map))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(ser::Error::custom(NOT_STRUCT_PAYLOAD_MSG))
    }
}

struct KeyedMap<M>(M);

impl<M: SerializeMap> SerializeStructVariant for KeyedMap<M> {
    type Ok = M::Ok;
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.0.serialize_entry(key, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<M: SerializeMap> SerializeStruct for KeyedMap<M> {
    type Ok = M::Ok;
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.0.serialize_entry(key, value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}

impl<M: SerializeMap> SerializeMap for KeyedMap<M> {
    type Ok = M::Ok;
    type Error = M::Error;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.0.serialize_key(key)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_value(value)
    }

    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}
