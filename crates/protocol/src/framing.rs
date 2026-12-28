//! Splits a byte stream into JSON objects.
//!
//! The game writes its messages to the TCP socket one after the other, with no
//! separator and no length. An object ends where its braces balance, so the
//! decoder follows braces and strings. Each byte is looked at once, however
//! many pieces a message arrives in.

/// Largest message the decoder keeps in memory. A real one is a few kilobytes.
const DEFAULT_MAX_MESSAGE: usize = 4 * 1024 * 1024;

/// Extracts complete JSON objects from a stream of bytes.
///
/// Bytes between two objects are skipped, which also lets the decoder find its
/// place again after a damaged message.
#[derive(Debug)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    /// Position of the next byte to look at.
    cursor: usize,
    /// Position of the opening brace of the current object.
    start: usize,
    depth: usize,
    in_string: bool,
    escaped: bool,
    max_message: usize,
    discarded: u64,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::with_max_message(DEFAULT_MAX_MESSAGE)
    }
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// A decoder that gives up on any message longer than `max_message` bytes.
    pub fn with_max_message(max_message: usize) -> Self {
        Self {
            buffer: Vec::new(),
            cursor: 0,
            start: 0,
            depth: 0,
            in_string: false,
            escaped: false,
            max_message,
            discarded: 0,
        }
    }

    /// Adds bytes received from the socket.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Returns the next complete object, or `None` until more bytes arrive.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        while let Some(&byte) = self.buffer.get(self.cursor) {
            self.cursor += 1;

            if self.depth == 0 {
                if byte == b'{' {
                    self.start = self.cursor - 1;
                    self.depth = 1;
                } else if !byte.is_ascii_whitespace() {
                    self.discarded += 1;
                }
                continue;
            }

            if self.in_string {
                match byte {
                    _ if self.escaped => self.escaped = false,
                    b'\\' => self.escaped = true,
                    b'"' => self.in_string = false,
                    _ => {}
                }
            } else {
                match byte {
                    b'"' => self.in_string = true,
                    b'{' => self.depth += 1,
                    b'}' => self.depth -= 1,
                    _ => {}
                }
                if self.depth == 0 {
                    return Some(self.buffer[self.start..self.cursor].to_vec());
                }
            }

            if self.cursor - self.start > self.max_message {
                self.discarded += (self.cursor - self.start) as u64;
                self.reset_object();
            }
        }

        self.compact();
        None
    }

    /// Number of bytes skipped because they belonged to no usable message.
    pub fn discarded(&self) -> u64 {
        self.discarded
    }

    fn reset_object(&mut self) {
        self.depth = 0;
        self.in_string = false;
        self.escaped = false;
    }

    /// Frees the bytes already returned. Called once the input is used up, so
    /// that a burst of messages costs a single move.
    fn compact(&mut self) {
        let keep_from = if self.depth == 0 {
            self.cursor
        } else {
            self.start
        };
        self.buffer.drain(..keep_from);
        self.cursor -= keep_from;
        self.start = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(decoder: &mut FrameDecoder) -> Vec<String> {
        std::iter::from_fn(|| decoder.next_frame())
            .map(|frame| String::from_utf8(frame).unwrap())
            .collect()
    }

    #[test]
    fn splits_messages_that_touch_each_other() {
        let mut decoder = FrameDecoder::new();
        decoder.push(br#"{"a":{"b":1}}{"c":2} {"d":3}"#);
        assert_eq!(
            frames(&mut decoder),
            [r#"{"a":{"b":1}}"#, r#"{"c":2}"#, r#"{"d":3}"#]
        );
    }

    #[test]
    fn waits_for_the_rest_wherever_the_cut_falls() {
        let input = r#"{"Event":"é","Data":"{\"Name\":\"}{\\\"\"}"}{"next":1}"#.as_bytes();
        for cut in 0..=input.len() {
            let mut decoder = FrameDecoder::new();
            decoder.push(&input[..cut]);
            let mut found = frames(&mut decoder);
            decoder.push(&input[cut..]);
            found.extend(frames(&mut decoder));
            assert_eq!(found.len(), 2, "cut at {cut}");
            assert_eq!(found[1], r#"{"next":1}"#);
        }
    }

    #[test]
    fn skips_noise_between_messages() {
        let mut decoder = FrameDecoder::new();
        decoder.push(b"abc\r\n{\"a\":1}\0{\"b\":2}");
        assert_eq!(frames(&mut decoder), [r#"{"a":1}"#, r#"{"b":2}"#]);
        assert_eq!(decoder.discarded(), 4);
    }

    #[test]
    fn recovers_from_an_endless_message() {
        let mut decoder = FrameDecoder::with_max_message(16);
        decoder.push(b"{\"aaaaaaaaaaaaaaaaaaaaaaaa");
        assert!(frames(&mut decoder).is_empty());
        decoder.push(b"{\"b\":2}");
        assert_eq!(frames(&mut decoder), [r#"{"b":2}"#]);
    }
}
