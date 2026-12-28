//! Conversion to the value tree used by koris-protocol.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::Error, Deserialize, Deserializer, Serializer};
pub fn zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}
pub mod bytes {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(v))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(d)?)
            .map_err(D::Error::custom)
    }
}
pub mod keys {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[Vec<u8>], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|v| STANDARD.encode(v)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Vec<u8>>, D::Error> {
        Vec::<String>::deserialize(d)?
            .iter()
            .map(|v| STANDARD.decode(v).map_err(D::Error::custom))
            .collect()
    }
}
pub mod number {
    use super::*;
    pub fn serialize<S: Serializer, T: std::fmt::Display>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(v)
    }
    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de> + std::str::FromStr>(
        d: D,
    ) -> Result<T, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Input<T> {
            Text(String),
            Number(T),
        }
        match Input::deserialize(d)? {
            Input::Number(v) => Ok(v),
            Input::Text(v) => v.parse().map_err(|_| D::Error::custom("invalid integer")),
        }
    }
}
macro_rules! symbols {
    ($module:ident,$ty:ty) => {
        pub mod $module {
            use super::*;
            pub fn serialize<S: Serializer>(v: &i32, s: S) -> Result<S::Ok, S::Error> {
                let t =
                    <$ty>::try_from(*v).map_err(|_| serde::ser::Error::custom("invalid enum"))?;
                s.serialize_str(t.as_str_name())
            }
            pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
                #[derive(Deserialize)]
                #[serde(untagged)]
                enum Input {
                    Text(String),
                    Number(i32),
                }
                match Input::deserialize(d)? {
                    Input::Number(v) => <$ty>::try_from(v).ok(),
                    Input::Text(v) => <$ty>::from_str_name(&v),
                }
                .map(|v| v as i32)
                .ok_or_else(|| D::Error::custom("invalid enum"))
            }
        }
    };
}
symbols!(permission_perm_type, crate::permissions::permission::Type);
symbols!(
    rangerequest_sort_order,
    crate::api::range_request::SortOrder
);
symbols!(
    rangerequest_sort_target,
    crate::api::range_request::SortTarget
);
symbols!(compare_result, crate::api::compare::CompareResult);
symbols!(compare_target, crate::api::compare::CompareTarget);
symbols!(alarmrequest_action, crate::api::alarm_request::AlarmAction);
symbols!(alarmrequest_alarm, crate::api::AlarmType);
symbols!(alarmmember_alarm, crate::api::AlarmType);
symbols!(
    downgraderequest_action,
    crate::api::downgrade_request::DowngradeAction
);
symbols!(event_type, crate::records::event::EventType);
