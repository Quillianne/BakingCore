//! Recorded matches, one JSON object per line.
//!
//! The first line describes the file. Each following line is a message with the
//! time it arrived, in milliseconds since the start of the recording:
//!
//! ```json
//! {"format":"bakingcore-recording","version":1}
//! {"t":0,"Event":"MatchCreated","Data":{"MatchGuid":"..."}}
//! ```

use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::envelope::RawMessage;

const FORMAT: &str = "bakingcore-recording";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Header {
    format: String,
    version: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedMessage {
    /// Milliseconds since the start of the recording.
    #[serde(rename = "t")]
    pub at_ms: u64,
    #[serde(flatten)]
    pub message: RawMessage,
}

#[derive(Debug, thiserror::Error)]
pub enum RecordingError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("this file is not a BakingCore recording")]
    NotARecording,
    #[error("this recording uses version {0} of the format, which this app cannot read")]
    Version(u32),
    #[error("line {line} of the recording is damaged: {source}")]
    Line {
        line: usize,
        source: serde_json::Error,
    },
}

/// Writes a recording message by message.
pub struct RecordingWriter<W: Write> {
    output: W,
    anonymizer: Option<Anonymizer>,
}

impl<W: Write> RecordingWriter<W> {
    /// Player names and identifiers are replaced unless `keep_names` is set.
    pub fn new(mut output: W, keep_names: bool) -> io::Result<Self> {
        let header = Header {
            format: FORMAT.into(),
            version: VERSION,
        };
        writeln!(output, "{}", serde_json::to_string(&header)?)?;
        Ok(Self {
            output,
            anonymizer: (!keep_names).then(Anonymizer::default),
        })
    }

    pub fn write(&mut self, at: Duration, message: &RawMessage) -> io::Result<()> {
        let mut message = message.clone();
        if let Some(anonymizer) = &mut self.anonymizer {
            anonymizer.apply(&mut message);
        }
        let line = RecordedMessage {
            at_ms: at.as_millis() as u64,
            message,
        };
        writeln!(self.output, "{}", serde_json::to_string(&line)?)
    }

    /// Makes sure what was written so far survives a crash of the app.
    pub fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.output.flush()?;
        Ok(self.output)
    }
}

/// Reads a whole recording. A last line cut short, as left by a crash, is
/// ignored; damage anywhere else is an error.
pub fn read_recording(input: impl BufRead) -> Result<Vec<RecordedMessage>, RecordingError> {
    let mut lines = input.lines();
    let header: Header = match lines.next() {
        Some(line) => serde_json::from_str(&line?).map_err(|_| RecordingError::NotARecording)?,
        None => return Err(RecordingError::NotARecording),
    };
    if header.format != FORMAT {
        return Err(RecordingError::NotARecording);
    }
    if header.version != VERSION {
        return Err(RecordingError::Version(header.version));
    }

    let mut messages = Vec::new();
    let mut lines = lines.enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str(&line) {
            Ok(message) => messages.push(message),
            Err(source) if source.is_eof() && lines.peek().is_none() => break,
            Err(source) => {
                return Err(RecordingError::Line {
                    line: index + 2,
                    source,
                });
            }
        }
    }
    Ok(messages)
}

/// Replaces what identifies people, always the same way within a recording, so
/// that a player can still be followed from one message to the next.
#[derive(Debug, Default)]
pub struct Anonymizer {
    players: HashMap<String, String>,
    ids: HashMap<String, String>,
    matches: HashMap<String, String>,
    teams: HashMap<String, String>,
}

impl Anonymizer {
    pub fn apply(&mut self, message: &mut RawMessage) {
        self.visit(&mut message.data);
    }

    fn visit(&mut self, value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(|item| self.visit(item)),
            Value::Object(fields) => {
                // Teams carry a colour, players do not. A team can bear the name
                // of a club, which identifies people too.
                let is_team = fields.contains_key("ColorPrimary");
                for (key, field) in fields.iter_mut() {
                    let Value::String(text) = field else {
                        self.visit(field);
                        continue;
                    };
                    if text.is_empty() {
                        continue;
                    }
                    match key.as_str() {
                        "Name" if is_team => *text = self.team(text),
                        "Winner" => *text = self.team(text),
                        "Name" | "PlayerName" => {
                            *text = alias(&mut self.players, text, |n| format!("Player {n}"));
                        }
                        "PrimaryId" => *text = self.id(text),
                        "MatchGuid" => {
                            *text = alias(&mut self.matches, text, |n| format!("{n:032X}"));
                        }
                        "FileName" | "Path" => *text = "replay".into(),
                        "Date" => *text = "2026-01-01 00-00-00".into(),
                        // A field added by a later game update may repeat a name.
                        _ => {
                            let known = self.players.get(text).or_else(|| self.ids.get(text));
                            if let Some(alias) = known {
                                *text = alias.clone();
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn team(&mut self, name: &str) -> String {
        if matches!(name, "Blue" | "Orange") {
            return name.into();
        }
        alias(&mut self.teams, name, |n| format!("Team {n}"))
    }

    /// Keeps the platform and the split screen number around the identifier.
    fn id(&mut self, id: &str) -> String {
        let mut parts = id.splitn(3, '|');
        let platform = parts.next().unwrap_or_default();
        let screen = parts.nth(1).unwrap_or("0");
        alias(&mut self.ids, id, |n| format!("{platform}|{n}|{screen}"))
    }
}

fn alias(
    known: &mut HashMap<String, String>,
    original: &str,
    make: impl FnOnce(usize) -> String,
) -> String {
    let next = known.len() + 1;
    known
        .entry(original.to_owned())
        .or_insert_with(|| make(next))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(messages: &[RawMessage], keep_names: bool) -> String {
        let mut writer = RecordingWriter::new(Vec::new(), keep_names).unwrap();
        for (index, message) in messages.iter().enumerate() {
            let at = Duration::from_millis(index as u64 * 10);
            writer.write(at, message).unwrap();
        }
        String::from_utf8(writer.finish().unwrap()).unwrap()
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let messages = [
            RawMessage::new("MatchCreated", json!({ "MatchGuid": "A" })),
            RawMessage::new("RoundStarted", json!({})),
        ];
        let read = read_recording(record(&messages, true).as_bytes()).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[1].at_ms, 10);
        assert_eq!(read[0].message, messages[0]);
    }

    #[test]
    fn hides_people_but_keeps_them_apart() {
        let messages = [
            RawMessage::new(
                "UpdateState",
                json!({
                    "MatchGuid": "SECRET",
                    "Players": [
                        { "Name": "Alice", "PrimaryId": "Steam|7656|0" },
                        { "Name": "Bob", "PrimaryId": "Epic|abcd|1" }
                    ],
                    "Game": {
                        "Teams": [
                            { "Name": "Blue", "ColorPrimary": "1873FF" },
                            { "Name": "Alice's club", "ColorPrimary": "C26418" }
                        ],
                        "Winner": "Alice's club",
                        "Arena": "cs_p"
                    }
                }),
            ),
            RawMessage::new(
                "PlayerLeft",
                json!({ "PlayerName": "Bob", "PrimaryId": "Epic|abcd|1", "NewField": "Bob" }),
            ),
        ];
        let text = record(&messages, false);
        for secret in ["Alice", "Bob", "7656", "abcd", "SECRET", "club"] {
            assert!(!text.contains(secret), "{secret} is still there");
        }

        let read = read_recording(text.as_bytes()).unwrap();
        let state = &read[0].message.data;
        assert_eq!(
            state["Players"][1]["Name"],
            read[1].message.data["PlayerName"]
        );
        assert_eq!(state["Players"][1]["PrimaryId"], "Epic|2|1");
        assert_eq!(state["Game"]["Teams"][0]["Name"], "Blue");
        assert_eq!(state["Game"]["Winner"], state["Game"]["Teams"][1]["Name"]);
        assert_eq!(state["Game"]["Arena"], "cs_p");
    }

    #[test]
    fn tolerates_a_cut_last_line_only() {
        let text = record(&[RawMessage::new("RoundStarted", json!({}))], true);
        let cut = format!("{text}{{\"t\":20,\"Ev");
        assert_eq!(read_recording(cut.as_bytes()).unwrap().len(), 1);

        let damaged = format!("{text}{{\"t\":20,\"Ev\n{{\"t\":30,\"Event\":\"PodiumStart\"}}\n");
        assert!(matches!(
            read_recording(damaged.as_bytes()),
            Err(RecordingError::Line { line: 3, .. })
        ));
        assert!(matches!(
            read_recording(&b"hello"[..]),
            Err(RecordingError::NotARecording)
        ));
    }
}
