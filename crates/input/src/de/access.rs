//! What the Deserializer hands a visitor to walk a mapping, a sequence or an
//! enum.

use std::marker::PhantomData;
use std::slice;

use serde::de::{
    DeserializeSeed, Deserializer, EnumAccess, Error as DeError, MapAccess, SeqAccess, Unexpected,
    VariantAccess, Visitor,
};

use super::error::Error;
use super::node::{NodeDe, Parent};
use crate::format::Format;
use crate::tree::Node;

/// The entries of a mapping, in the order written.
pub(super) struct Entries<'de> {
    rest: slice::Iter<'de, (Node, Node)>,
    format: &'static dyn Format,
    key: Option<&'de Node>,
    node: Option<&'de Node>,
}

impl<'de> Entries<'de> {
    pub(super) fn new(entries: &'de [(Node, Node)], format: &'static dyn Format) -> Self {
        Self {
            rest: entries.iter(),
            format,
            key: None,
            node: None,
        }
    }

    /// The key read last, which a field written twice is placed on.
    pub(super) fn last_key(&self) -> Option<&'de Node> {
        self.key
    }
}

impl<'de> MapAccess<'de> for Entries<'de> {
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some((key, value)) = self.rest.next() else {
            return Ok(None);
        };
        self.key = Some(key);
        self.node = Some(value);
        NodeDe::new(key, self.format, Parent::Element)
            .seeded(seed)
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        next_map_value_seed(self.key, self.node.take(), self.format, seed)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.rest.len())
    }
}

/// Deserialize the pending value of a mapping entry once its key has been read.
pub(super) fn next_map_value_seed<'de, V: DeserializeSeed<'de>>(
    key: Option<&'de Node>,
    value: Option<&'de Node>,
    format: &'static dyn Format,
    seed: V,
) -> Result<V::Value, Error> {
    let (Some(key), Some(value)) = (key, value) else {
        return Err(DeError::custom("a value was read before its key"));
    };
    NodeDe::new(value, format, Parent::Key(key)).seeded(seed)
}

/// The elements of a sequence, in the order written.
pub(super) struct Elements<'de> {
    rest: slice::Iter<'de, Node>,
    format: &'static dyn Format,
    total: usize,
    length: Option<usize>,
}

impl<'de> Elements<'de> {
    /// The elements of a sequence, which a tuple of `length` elements reads, or
    /// else any number.
    pub(super) fn new(
        items: &'de [Node],
        format: &'static dyn Format,
        length: Option<usize>,
    ) -> Self {
        Self {
            rest: items.iter(),
            format,
            total: items.len(),
            length,
        }
    }

    /// Refuses a sequence the visitor left items of, as a tuple shorter than
    /// the sequence does.
    pub(super) fn finish(&self) -> Result<(), Error> {
        if self.rest.as_slice().is_empty() {
            return Ok(());
        }
        Err(self.length.map_or_else(
            || DeError::invalid_length(self.total, &"a shorter sequence"),
            |length| DeError::invalid_length(self.total, &format!("{length} items").as_str()),
        ))
    }
}

impl<'de> SeqAccess<'de> for Elements<'de> {
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        match self.rest.next() {
            Some(item) => NodeDe::new(item, self.format, Parent::Element)
                .seeded(seed)
                .map(Some),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.rest.len())
    }
}

/// The variant an enum is written as: a name, or a name with its content.
pub(super) struct Variant<'de> {
    name: NodeDe<'de>,
    content: Option<NodeDe<'de>>,
}

impl<'de> Variant<'de> {
    /// A variant written as its name alone.
    pub(super) fn unit(name: NodeDe<'de>) -> Self {
        Self {
            name,
            content: None,
        }
    }

    /// A variant written as a one-entry mapping: its name, then its content.
    pub(super) fn new(name: NodeDe<'de>, content: NodeDe<'de>) -> Self {
        Self {
            name,
            content: Some(content),
        }
    }
}

impl<'de> EnumAccess<'de> for Variant<'de> {
    type Error = Error;
    type Variant = Content<'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Content<'de>), Error> {
        let name = self.name.seeded(seed)?;
        Ok((name, Content(self.content)))
    }
}

/// What a variant carries, if anything.
pub(super) struct Content<'de>(Option<NodeDe<'de>>);

impl<'de> VariantAccess<'de> for Content<'de> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        self.0.map_or(Ok(()), |content| content.seeded(PhantomData))
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        self.0.map_or_else(
            || {
                Err(DeError::invalid_type(
                    Unexpected::UnitVariant,
                    &"newtype variant",
                ))
            },
            |content| content.seeded(seed),
        )
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        self.0.map_or_else(
            || {
                Err(DeError::invalid_type(
                    Unexpected::UnitVariant,
                    &"tuple variant",
                ))
            },
            |content| Deserializer::deserialize_tuple(content, len, visitor),
        )
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.0.map_or_else(
            || {
                Err(DeError::invalid_type(
                    Unexpected::UnitVariant,
                    &"struct variant",
                ))
            },
            |content| Deserializer::deserialize_struct(content, "", fields, visitor),
        )
    }
}
