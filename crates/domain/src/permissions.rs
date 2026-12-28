#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct UserAddOptions {
    #[serde(skip_serializing_if = "crate::values::zero")]
    #[serde(alias = "noPassword")]
    pub no_password: bool,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct User {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub name: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub password: Vec<u8>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub roles: Vec<String>,
    #[serde(skip_serializing_if = "crate::values::zero")]
    pub options: Option<UserAddOptions>,
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Permission {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "permType",
        alias = "perm_type",
        with = "crate::values::permission_perm_type"
    )]
    pub perm_type: i32,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub key: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    #[serde(alias = "rangeEnd")]
    pub range_end: Vec<u8>,
}
pub mod permission {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
    #[repr(i32)]
    pub enum Type {
        #[default]
        Read = 0,
        Write = 1,
        Readwrite = 2,
    }
    impl TryFrom<i32> for Type {
        type Error = i32;
        fn try_from(value: i32) -> Result<Self, i32> {
            match value {
                0 => Ok(Self::Read),
                1 => Ok(Self::Write),
                2 => Ok(Self::Readwrite),
                _ => Err(value),
            }
        }
    }
    impl Type {
        pub fn as_str_name(&self) -> &'static str {
            match self {
                Self::Read => "READ",
                Self::Write => "WRITE",
                Self::Readwrite => "READWRITE",
            }
        }
        pub fn from_str_name(value: &str) -> Option<Self> {
            match value {
                "READ" => Some(Self::Read),
                "WRITE" => Some(Self::Write),
                "READWRITE" => Some(Self::Readwrite),
                _ => None,
            }
        }
    }
}
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Role {
    #[serde(
        skip_serializing_if = "crate::values::zero",
        with = "crate::values::bytes"
    )]
    pub name: Vec<u8>,
    #[serde(
        skip_serializing_if = "crate::values::zero",
        rename = "keyPermission",
        alias = "key_permission"
    )]
    pub key_permission: Vec<Permission>,
}
