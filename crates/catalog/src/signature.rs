//! Signs the index, so that the app trusts it wherever it was downloaded from.
//!
//! The file holds the index as text, exactly as it was signed.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::{
    hex,
    index::{FORMAT, Index},
};

/// Signed along with the text, so that a signature cannot serve elsewhere.
const PURPOSE: &str = "BakingCore catalog\n";

#[derive(Debug, thiserror::Error)]
pub enum SignatureError {
    #[error("the index is damaged: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the index is not signed by the catalogue")]
    Untrusted,
    #[error("the index was made for a newer version of BakingCore")]
    Format,
    #[error("this is not a key: 64 hexadecimal digits are expected")]
    Key,
}

#[derive(Serialize, Deserialize)]
struct Signed {
    index: String,
    /// Several while a key is being replaced by another.
    signatures: Vec<KeySignature>,
}

#[derive(Serialize, Deserialize)]
struct KeySignature {
    key: String,
    signature: String,
}

/// The secret that makes the index trusted. Whoever has it can send any program
/// to every user.
pub struct SecretKey(SigningKey);

impl SecretKey {
    pub fn generate() -> Self {
        let mut bytes = [0; 32];
        // A key that can be guessed would be worse than none.
        getrandom::fill(&mut bytes).expect("the system gives no random numbers");
        Self(SigningKey::from_bytes(&bytes))
    }

    pub fn read(text: &str) -> Result<Self, SignatureError> {
        let bytes = hex::read(text.trim()).ok_or(SignatureError::Key)?;
        Ok(Self(SigningKey::from_bytes(&bytes)))
    }

    /// The secret itself.
    pub fn write(&self) -> String {
        hex::write(&self.0.to_bytes())
    }

    /// What apps need to recognise the signature. It is not a secret.
    pub fn public(&self) -> String {
        hex::write(self.0.verifying_key().as_bytes())
    }
}

pub fn sign(index: &Index, keys: &[SecretKey]) -> Result<String, SignatureError> {
    let index = serde_json::to_string(index)?;
    let message = format!("{PURPOSE}{index}");
    let signatures = keys
        .iter()
        .map(|key| KeySignature {
            key: key.public(),
            signature: hex::write(&key.0.sign(message.as_bytes()).to_bytes()),
        })
        .collect();
    Ok(serde_json::to_string_pretty(&Signed { index, signatures })?)
}

/// Reads an index, provided one of the trusted keys signed it.
pub fn verify(bytes: &[u8], trusted: &[String]) -> Result<Index, SignatureError> {
    #[derive(Deserialize)]
    struct Format {
        format: u32,
    }

    let signed: Signed = serde_json::from_slice(bytes)?;
    let message = format!("{PURPOSE}{}", signed.index);
    let valid = |KeySignature { key, signature }: &KeySignature| {
        let key = VerifyingKey::from_bytes(&hex::read(key)?).ok()?;
        let signature = Signature::from_bytes(&hex::read(signature)?);
        key.verify_strict(message.as_bytes(), &signature).ok()
    };
    let trusted = signed
        .signatures
        .iter()
        .any(|signature| trusted.contains(&signature.key) && valid(signature).is_some());
    if !trusted {
        return Err(SignatureError::Untrusted);
    }
    // Read first and alone: the rest may be unknown to this version.
    let Format { format } = serde_json::from_str(&signed.index)?;
    if format != FORMAT {
        return Err(SignatureError::Format);
    }
    Ok(serde_json::from_str(&signed.index)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_only_its_keys() {
        let (old, new, other) = (
            SecretKey::generate(),
            SecretKey::generate(),
            SecretKey::generate(),
        );
        let index = Index {
            number: 7,
            ..Index::default()
        };
        let keys = [SecretKey::read(&old.write()).unwrap(), new];
        let text = sign(&index, &keys).unwrap();
        for key in &keys {
            assert_eq!(verify(text.as_bytes(), &[key.public()]).unwrap(), index);
        }
        let refused = |text: &str, key: &SecretKey| {
            let result = verify(text.as_bytes(), &[key.public()]);
            assert!(matches!(result, Err(SignatureError::Untrusted)));
        };
        refused(&text, &other);
        refused(&text.replace(":7", ":8"), &old);
        // Someone claims to have the key.
        let forged = sign(&index, &[other]).unwrap();
        let forger = serde_json::from_str::<Signed>(&forged).unwrap().signatures[0]
            .key
            .clone();
        refused(&forged.replace(&forger, &old.public()), &old);
        assert!(verify(text.as_bytes(), &[]).is_err());
    }

    #[test]
    fn says_when_the_app_is_too_old() {
        let key = SecretKey::generate();
        let index = Index {
            format: 2,
            ..Index::default()
        };
        let text = sign(&index, std::slice::from_ref(&key)).unwrap();
        let result = verify(text.as_bytes(), &[key.public()]);
        assert!(matches!(result, Err(SignatureError::Format)));
        assert!(SecretKey::read("abc").is_err());
    }
}
