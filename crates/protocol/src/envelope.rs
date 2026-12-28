//! The `{"Event": ..., "Data": ...}` wrapper around every message.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A message as the game sent it, before its content is interpreted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawMessage {
    #[serde(rename = "Event")]
    pub event: String,
    #[serde(rename = "Data", default)]
    pub data: Value,
}

/// How `Data` is written.
///
/// The official documentation shows an object. Captures of the real game show
/// the same object written as JSON text inside a string. Both are accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DataEncoding {
    /// What the game has been seen sending.
    #[default]
    Text,
    /// What the documentation shows.
    Object,
}

#[derive(Debug, thiserror::Error)]
pub enum EnvelopeError {
    #[error("the message is not an object with an `Event` name: {0}")]
    Envelope(#[source] serde_json::Error),
    #[error("the `Data` of `{event}` is not valid JSON: {source}")]
    Data {
        event: String,
        source: serde_json::Error,
    },
}

impl RawMessage {
    pub fn new(event: impl Into<String>, data: Value) -> Self {
        Self {
            event: event.into(),
            data,
        }
    }

    /// Reads one JSON object. Invalid UTF-8 is replaced rather than refused, so
    /// that a strange player name never costs a whole message.
    pub fn parse(bytes: &[u8]) -> Result<Self, EnvelopeError> {
        let text = String::from_utf8_lossy(bytes);
        let mut message: Self = serde_json::from_str(&text).map_err(EnvelopeError::Envelope)?;

        if let Value::String(inner) = &message.data {
            message.data = if inner.trim().is_empty() {
                Value::Null
            } else {
                serde_json::from_str(inner).map_err(|source| EnvelopeError::Data {
                    event: message.event.clone(),
                    source,
                })?
            };
        }
        if message.data.is_null() {
            message.data = Value::Object(Map::new());
        }
        Ok(message)
    }

    /// Writes the message the way the game would.
    pub fn encode(&self, encoding: DataEncoding) -> String {
        let data = match encoding {
            DataEncoding::Text => Value::String(self.data.to_string()),
            DataEncoding::Object => self.data.clone(),
        };
        serde_json::json!({ "Event": self.event, "Data": data }).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_data_as_text_and_as_an_object() {
        let expected = RawMessage::new("RoundStarted", json!({ "MatchGuid": "ABC" }));
        for encoding in [DataEncoding::Text, DataEncoding::Object] {
            let bytes = expected.encode(encoding);
            assert_eq!(RawMessage::parse(bytes.as_bytes()).unwrap(), expected);
        }
    }

    #[test]
    fn missing_or_empty_data_becomes_an_empty_object() {
        for text in [
            r#"{"Event":"PodiumStart"}"#,
            r#"{"Event":"PodiumStart","Data":null}"#,
            r#"{"Event":"PodiumStart","Data":""}"#,
        ] {
            assert_eq!(
                RawMessage::parse(text.as_bytes()).unwrap().data,
                json!({}),
                "{text}"
            );
        }
    }

    #[test]
    fn invalid_utf8_only_damages_the_character() {
        let message =
            RawMessage::parse(b"{\"Event\":\"PlayerLeft\",\"Data\":{\"PlayerName\":\"a\xffb\"}}")
                .unwrap();
        assert_eq!(message.data["PlayerName"], "a\u{fffd}b");
    }
}
