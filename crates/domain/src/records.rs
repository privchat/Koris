#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct KeyValue {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "createRevision")]
    pub create_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    #[serde(alias = "modRevision")]
    pub mod_revision: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub version: i64,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub value: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::number"
    )]
    pub lease: i64,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Event {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::event_type"
    )]
    pub r#type: i32,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub kv: Option<KeyValue>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "prevKv")]
    pub prev_kv: Option<KeyValue>,
}
pub mod event {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum EventType {
        #[default]
        Put = 0,
        Delete = 1,
    }
    impl TryFrom<i32> for EventType {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Put),
                1 => Ok(Self::Delete),
                _ => Err(value),
            }
        }
    }
    impl EventType {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Put => "PUT",
                Self::Delete => "DELETE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "PUT" => Some(Self::Put),
                "DELETE" => Some(Self::Delete),
                _ => None,
            }
        }
    }
}
