//! Proves to two PCs that the same person typed the code shown by one of them.
//!
//! The code is short, so it is never sent, not even encrypted. SPAKE2 turns it
//! into a key in such a way that each try tells whether one code is right, and
//! nothing else. The key is tied to the encrypted connection, so nobody can
//! stand in the middle.

use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity as Name, Password, Spake2};

use crate::identity::{Channel, PeerId, hex, unhex};

/// How long a code can be used.
pub(crate) const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Wrong tries before a code is given up. With eight digits, guessing has one
/// chance in twenty million.
pub(crate) const TRIES: u8 = 5;
const DIGITS: usize = 8;

/// A code to show to the user, such as `1234-5678`.
pub(crate) fn new_code() -> String {
    let mut digits = String::new();
    while digits.len() < DIGITS {
        let mut byte = [0];
        // Without randomness the code could be guessed: better to stop.
        getrandom::fill(&mut byte).expect("the system gives no random numbers");
        // Keeps every digit as likely as the others.
        if byte[0] < 250 {
            digits.push(char::from(b'0' + byte[0] % 10));
        }
    }
    digits.insert(DIGITS / 2, '-');
    digits
}

/// Keeps the digits of a code, however they were typed.
pub(crate) fn read_code(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let rest = |c: char| c.is_ascii_digit() || c.is_whitespace() || c == '-';
    (digits.len() == DIGITS && text.chars().all(rest)).then_some(digits)
}

/// An exchange in progress.
pub(crate) struct Exchange {
    state: Spake2<Ed25519Group>,
    dialed: bool,
    channel: [u8; 32],
    /// To give to the other side.
    pub(crate) message: String,
}

impl Exchange {
    /// `digits` comes from [`read_code`].
    pub(crate) fn start(digits: &str, own: &PeerId, channel: &Channel) -> Self {
        Self::new(digits, own, &channel.peer, channel.dialed, channel.secret)
    }

    fn new(digits: &str, own: &PeerId, peer: &PeerId, dialed: bool, channel: [u8; 32]) -> Self {
        let password = Password::new(digits);
        let name = |id: &PeerId| Name::new(id.as_str().as_bytes());
        let (state, message) = if dialed {
            Spake2::start_a(&password, &name(own), &name(peer))
        } else {
            Spake2::start_b(&password, &name(peer), &name(own))
        };
        Self {
            state,
            dialed,
            channel,
            message: hex(&message),
        }
    }

    /// Takes the message of the other side. `None` if it makes no sense.
    pub(crate) fn finish(self, message: &str) -> Option<Proofs> {
        let key = self.state.finish(&unhex(message)?).ok()?;
        Some(Proofs {
            key,
            dialed: self.dialed,
            channel: self.channel,
        })
    }
}

/// What each side shows to prove that it knows the code.
pub(crate) struct Proofs {
    key: Vec<u8>,
    dialed: bool,
    channel: [u8; 32],
}

impl Proofs {
    pub(crate) fn own(&self) -> String {
        hex(&self.proof(self.dialed).finalize().into_bytes())
    }

    /// Whether the other side knows the code too.
    pub(crate) fn verify(&self, proof: &str) -> bool {
        // Compares in constant time.
        unhex(proof).is_some_and(|proof| self.proof(!self.dialed).verify_slice(&proof).is_ok())
    }

    /// The two proofs differ, so that one cannot be sent back as the other.
    fn proof(&self, dialed: bool) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("a key can have any length");
        mac.update(if dialed { b"dialer" } else { b"listen" });
        mac.update(&self.channel);
        mac
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> PeerId {
        serde_json::from_value(text.into()).unwrap()
    }

    /// Runs an exchange, and says whether each side believes the other.
    fn run(codes: [&str; 2], seen: [&str; 2], channels: [u8; 2]) -> [bool; 2] {
        let (a, b) = (id("a"), id("b"));
        let first = Exchange::new(codes[0], &a, &id(seen[0]), true, [channels[0]; 32]);
        let second = Exchange::new(codes[1], &b, &id(seen[1]), false, [channels[1]; 32]);
        let (to_second, to_first) = (first.message.clone(), second.message.clone());
        let first = first.finish(&to_first).unwrap();
        let second = second.finish(&to_second).unwrap();
        assert!(!first.verify(&first.own()));
        [first.verify(&second.own()), second.verify(&first.own())]
    }

    #[test]
    fn only_the_right_code_works() {
        assert_eq!(run(["12345678"; 2], ["b", "a"], [1, 1]), [true, true]);
        let wrong = ["12345678", "12345679"];
        assert_eq!(run(wrong, ["b", "a"], [1, 1]), [false, false]);
    }

    #[test]
    fn nobody_can_stand_in_the_middle() {
        // Each side sees the certificate of the one in the middle.
        assert_eq!(run(["12345678"; 2], ["m", "m"], [1, 1]), [false, false]);
        assert_eq!(run(["12345678"; 2], ["b", "a"], [1, 2]), [false, false]);
    }

    #[test]
    fn reads_codes_however_they_are_typed() {
        let code = new_code();
        assert_eq!(read_code(&code).unwrap().len(), DIGITS);
        assert_eq!(read_code(" 1234 5678").as_deref(), Some("12345678"));
        assert_eq!(read_code("12345678").as_deref(), Some("12345678"));
        assert_eq!(read_code("1234567"), None);
        assert_eq!(read_code("12345678a"), None);
        assert_ne!(new_code(), new_code());
    }

    #[test]
    fn bears_with_nonsense() {
        let exchange = || Exchange::new("12345678", &id("a"), &id("b"), true, [0; 32]);
        assert!(exchange().finish("zz").is_none());
        assert!(exchange().finish("").is_none());
        assert!(exchange().finish("00").is_none());
    }
}
