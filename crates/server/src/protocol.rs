//! Koris v1 msgtrans payloads. No storage or transport dependencies.
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const REQUEST: u8 = 1;
pub const WATCH_PUSH: u8 = 2;
pub const SESSION_PROBE: u8 = 3;
pub const LIMIT: usize = 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub op: String,
    pub body: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Error {
    pub code: i32,
    pub message: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reply {
    Result(Value),
    Error(Error),
}

impl Reply {
    pub fn too_large(kind: &str) -> Self {
        Self::Error(Error {
            code: 8,
            message: format!("{kind} too large"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn v1_vectors() {
        let input = json!({"op":"kv.range","body":{"key":"YQ=="}});
        let cmd: Command = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(cmd).unwrap(), input);
        assert!(
            serde_json::from_value::<Command>(json!({"op":"kv.range","body":{},"extra":1}))
                .is_err()
        );
        for value in [
            json!({"result":{}}),
            json!({"error":{"code":8,"message":"request too large"}}),
        ] {
            let reply: Reply = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(reply).unwrap(), value);
        }
    }
}
