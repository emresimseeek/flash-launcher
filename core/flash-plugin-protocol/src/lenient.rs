//! Per-element lenient deserialization wrappers for plugin protocol replies.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{self, DeserializeOwned, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// A sequence decoded one element at a time: each of the first `CAP` elements is kept as its own
/// result, and the rest are only counted.
#[derive(Debug, Clone, PartialEq)]
pub struct Lenient<T, const CAP: usize> {
    /// The first `CAP` elements, each decoded on its own.
    pub items: Vec<Result<T, String>>,
    /// Elements past `CAP`, never decoded.
    pub skipped: usize,
}

impl<T, const CAP: usize> Default for Lenient<T, CAP> {
    fn default() -> Self {
        Lenient {
            items: Vec::new(),
            skipped: 0,
        }
    }
}

impl<T, const CAP: usize> Lenient<T, CAP> {
    /// A sequence of good elements, for encoding.
    #[must_use]
    pub fn of(items: Vec<T>) -> Self {
        Lenient {
            items: items.into_iter().map(Ok).collect(),
            skipped: 0,
        }
    }

    /// True when it holds no element at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.skipped == 0
    }
}

impl<'de, T: DeserializeOwned, const CAP: usize> Deserialize<'de> for Lenient<T, CAP> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SeqVisitor<T, const CAP: usize>(PhantomData<T>);
        impl<'de, T: DeserializeOwned, const CAP: usize> Visitor<'de> for SeqVisitor<T, CAP> {
            type Value = Lenient<T, CAP>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an array")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Lenient::default();
                while out.items.len() < CAP {
                    let Some(value) = seq.next_element::<Value>()? else {
                        return Ok(out);
                    };
                    // serde reads a struct from an array too, field by field; an element must be an object.
                    out.items.push(if value.is_object() {
                        serde_json::from_value::<T>(value).map_err(|e| e.to_string())
                    } else {
                        Err("not an object".to_owned())
                    });
                }
                while seq.next_element::<IgnoredAny>()?.is_some() {
                    out.skipped += 1;
                }
                Ok(out)
            }
        }
        deserializer.deserialize_seq(SeqVisitor::<T, CAP>(PhantomData))
    }
}

impl<T: Serialize, const CAP: usize> Serialize for Lenient<T, CAP> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.items.iter().filter_map(|item| item.as_ref().ok()))
    }
}

/// One value that must be a JSON object, decoded on its own: a non-object fails the enclosing
/// value, a bad object is kept as its error.
#[derive(Debug, Clone, PartialEq)]
pub struct LenientObject<T>(pub Result<T, String>);

impl<'de, T: DeserializeOwned> Deserialize<'de> for LenientObject<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if !value.is_object() {
            return Err(de::Error::custom("not an object"));
        }
        Ok(LenientObject(
            serde_json::from_value::<T>(value).map_err(|e| e.to_string()),
        ))
    }
}

impl<T: Serialize> Serialize for LenientObject<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Ok(value) => value.serialize(serializer),
            Err(_) => serializer.serialize_unit(),
        }
    }
}
