//! Ren'Py save tokens (Ren'Py 7.6 and 8.1 onward). The player's key pair lives in
//! `RenPy/tokens/security_keys.txt`. Saves carry a `signatures` zip entry and the
//! persistent file appends the same text after its zlib stream. Each signature
//! line is `signature <public key DER> <sig>`, base64, where sig is ECDSA P-256
//! over SHA-1 of the pickle, raw r || s, the defaults of python-ecdsa that the
//! format was built on.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use p256::ecdsa::signature::hazmat::{PrehashSigner, PrehashVerifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use p256::pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePublicKey};
use p256::SecretKey;
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};

/// One key pair from `signing-key` lines. `public` is kept as the exact DER bytes
/// Ren'Py compares against, so signature lines match what the game writes.
#[derive(Clone)]
struct Signer {
    key: SigningKey,
    public: Vec<u8>,
}

#[derive(Clone, Default)]
pub struct Keys {
    signers: Vec<Signer>,
    /// DER public keys the player trusts, own keys included.
    trusted: Vec<Vec<u8>>,
}

/// Whose signature a file carries, as seen from this player's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Unsigned,
    /// Signed by a key this player trusts, and the signature is valid.
    Trusted,
    /// Signed, but not by a trusted key, or the signature does not match.
    Foreign,
}

/// A key-file or signature line: its kind and one or two base64 fields.
type Line<'a> = (&'a str, Vec<u8>, Option<Vec<u8>>);

fn decode_line(line: &str) -> Option<Line<'_>> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut parts = line.splitn(3, char::is_whitespace);
    let kind = parts.next()?;
    let a = STANDARD.decode(parts.next()?.trim()).ok()?;
    let b = match parts.next() {
        Some(s) => Some(STANDARD.decode(s.trim()).ok()?),
        None => None,
    };
    Some((kind, a, b))
}

fn public_der(key: &SigningKey) -> Option<Vec<u8>> {
    Some(key.verifying_key().to_public_key_der().ok()?.as_bytes().to_vec())
}

fn secret_from_der(der: &[u8]) -> Option<SigningKey> {
    let secret = SecretKey::from_sec1_der(der).or_else(|_| SecretKey::from_pkcs8_der(der)).ok()?;
    Some(SigningKey::from(secret))
}

fn digest(data: &[u8]) -> [u8; 20] {
    Sha1::digest(data).into()
}

impl Keys {
    pub fn parse(text: &str) -> Keys {
        let mut keys = Keys::default();
        for (kind, a, b) in text.lines().filter_map(decode_line) {
            match kind {
                "signing-key" => {
                    let Some(key) = secret_from_der(&a) else { continue };
                    let Some(derived) = public_der(&key) else { continue };
                    // Prefer the public key Ren'Py stored next to the private one.
                    let public = b.filter(|b| VerifyingKey::from_public_key_der(b).is_ok_and(|v| &v == key.verifying_key()));
                    let public = public.unwrap_or(derived);
                    keys.trusted.push(public.clone());
                    keys.signers.push(Signer { key, public });
                }
                "verifying-key" if VerifyingKey::from_public_key_der(&a).is_ok() => keys.trusted.push(a),
                _ => {}
            }
        }
        keys
    }

    pub fn load(path: &Path) -> Option<Keys> {
        let keys = Keys::parse(&std::fs::read_to_string(path).ok()?);
        (!keys.signers.is_empty()).then_some(keys)
    }

    /// Where Ren'Py keeps the token file for this user.
    pub fn default_path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("EMEND_RENPY_TOKENS") {
            return Some(PathBuf::from(p));
        }
        let base = if cfg!(windows) {
            PathBuf::from(std::env::var_os("APPDATA")?).join("RenPy")
        } else if cfg!(target_os = "macos") {
            PathBuf::from(std::env::var_os("HOME")?).join("Library/RenPy")
        } else {
            PathBuf::from(std::env::var_os("HOME")?).join(".renpy")
        };
        Some(base.join("tokens").join("security_keys.txt"))
    }

    pub fn user() -> Option<Keys> {
        Keys::load(&Keys::default_path()?)
    }

    pub fn can_sign(&self) -> bool {
        !self.signers.is_empty()
    }

    /// The text Ren'Py stores as signatures for `data`.
    pub fn sign(&self, data: &[u8]) -> String {
        let hash = digest(data);
        let mut out = String::new();
        for s in &self.signers {
            let Ok(sig): Result<Signature, _> = s.key.sign_prehash(&hash) else { continue };
            out.push_str(&format!(
                "signature {} {}\n",
                STANDARD.encode(&s.public),
                STANDARD.encode(sig.to_bytes())
            ));
        }
        out
    }

    /// Mirrors Ren'Py's check: the first signature by a trusted key decides.
    pub fn trust(&self, data: &[u8], signatures: &str) -> Trust {
        let mut any = false;
        for (kind, key, sig) in signatures.lines().filter_map(decode_line) {
            if kind != "signature" {
                continue;
            }
            any = true;
            let Some(sig) = sig else { continue };
            if !self.trusted.contains(&key) {
                continue;
            }
            return if verify(data, &key, &sig) { Trust::Trusted } else { Trust::Foreign };
        }
        if any { Trust::Foreign } else { Trust::Unsigned }
    }
}

pub fn verify(data: &[u8], public_der: &[u8], sig: &[u8]) -> bool {
    let (Ok(key), Ok(sig)) = (VerifyingKey::from_public_key_der(public_der), Signature::from_slice(sig)) else {
        return false;
    };
    key.verify_prehash(&digest(data), &sig).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::pkcs8::EncodePrivateKey;

    pub fn test_keys(seed: u8) -> (Keys, String) {
        let key = SigningKey::from_slice(&[seed; 32]).unwrap();
        let sk = key.to_pkcs8_der().unwrap();
        let text = format!("signing-key {}\n", STANDARD.encode(sk.as_bytes()));
        (Keys::parse(&text), text)
    }

    #[test]
    fn signs_and_checks() {
        let (mine, _) = test_keys(7);
        let (theirs, _) = test_keys(9);
        let sig = mine.sign(b"log bytes");
        assert!(sig.starts_with("signature "));
        assert_eq!(mine.trust(b"log bytes", &sig), Trust::Trusted);
        assert_eq!(mine.trust(b"other bytes", &sig), Trust::Foreign);
        assert_eq!(theirs.trust(b"log bytes", &sig), Trust::Foreign);
        assert_eq!(mine.trust(b"log bytes", ""), Trust::Unsigned);
    }

    #[test]
    fn trusts_accepted_keys() {
        let (theirs, _) = test_keys(9);
        let (_, mine_text) = test_keys(7);
        let accepted = format!("{mine_text}verifying-key {}\n", STANDARD.encode(&theirs.signers[0].public));
        let mine = Keys::parse(&accepted);
        assert_eq!(mine.trust(b"x", &theirs.sign(b"x")), Trust::Trusted);
    }
}
