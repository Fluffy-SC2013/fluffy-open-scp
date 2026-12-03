//! Reject duplicate keys before converting to the strongly typed manifest.
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::Value;
use std::fmt;

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON without duplicate keys")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Unique, M::Error> {
                let mut result = serde_json::Map::new();
                while let Some((key, Unique(value))) = map.next_entry::<String, Unique>()? {
                    if result.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate JSON key"));
                    }
                }
                Ok(Unique(Value::Object(result)))
            }
            fn visit_seq<S: SeqAccess<'de>>(
                self,
                mut seq: S,
            ) -> std::result::Result<Unique, S::Error> {
                let mut result = Vec::new();
                while let Some(Unique(value)) = seq.next_element()? {
                    result.push(value);
                }
                Ok(Unique(Value::Array(result)))
            }
            fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> std::result::Result<Unique, E> {
                Err(E::custom(
                    "SCMOD JSON does not accept floating-point numbers",
                ))
            }
            fn visit_unit<E: de::Error>(self) -> std::result::Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
        }
        d.deserialize_any(V)
    }
}

pub(crate) fn parse(bytes: &[u8]) -> crate::Result<crate::Manifest> {
    let Unique(value) = serde_json::from_slice(bytes)
        .map_err(|e| crate::Error::new("invalid_manifest_json", "manifest", e))?;
    serde_json::from_value(value).map_err(|e| crate::Error::new("invalid_manifest", "manifest", e))
}

pub(crate) fn canonical(manifest: &crate::Manifest) -> crate::Result<Vec<u8>> {
    // Explicit BTreeMap conversion is needed even when another workspace consumer
    // enables serde_json/preserve_order through Cargo feature unification.
    fn sorted(v: Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(
                m.into_iter()
                    .collect::<std::collections::BTreeMap<_, _>>()
                    .into_iter()
                    .map(|(k, v)| (k, sorted(v)))
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
            v => v,
        }
    }
    let value = serde_json::to_value(manifest)
        .map_err(|e| crate::Error::new("invalid_manifest", "manifest", e))?;
    serde_json::to_vec(&sorted(value))
        .map_err(|e| crate::Error::new("invalid_manifest", "manifest", e))
}
