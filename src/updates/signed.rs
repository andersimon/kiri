//! Whether something is one of kiri's releases: its signature and its bytes. A release is signed with a P-256 key that
//! only the owner has (`repartir/key.mjs`), and only the public half is here, in `public.key`. Windows checks it (CNG).
//!
//! What is signed is exactly these bytes, so that nothing of it can be changed by itself:
//! `kiri-update-v1\n<version>\n<SHA-256 of kiri.zip, in lowercase hex>\n<size of kiri.zip>\n<SHA-256 of the notes>\n`
//! The notes are the text of `notes` in `update.json`, as it is: what is shown as new is only what was signed.
//! The signature is the two numbers of ECDSA, 32 bytes each, one after the other, in base64.
//!
//! With the placeholder in `public.key`, nothing verifies and nothing is offered for installing.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALG_HANDLE, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, BCRYPT_KEY_HANDLE,
    BCRYPT_SHA256_ALG_HANDLE, BCryptDestroyKey, BCryptHash, BCryptImportKeyPair, BCryptVerifySignature,
};

use super::for_tests;

/// The most `kiri.zip` may be.
pub const MOST_ZIP: u64 = 200 << 20;

/// The text of `public.key`, which `repartir/key.mjs` writes.
const EMBEDDED: &str = include_str!("public.key");

/// The two coordinates of the point, 32 bytes each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PublicKey([u8; 64]);

impl PublicKey {
    /// 128 hexadecimal letters on a line of their own. Lines that start with `#` say nothing. Anything else is no key.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        let (hex, None) = (lines.next()?, lines.next()) else { return None };
        if hex.len() != 128 || !hex.bytes().all(|letter| letter.is_ascii_hexdigit()) {
            return None;
        }
        let mut key = [0; 64];
        for (at, byte) in key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok()?;
        }
        Some(Self(key))
    }
}

/// The key releases are checked against: the one inside the program. Only a build for tests takes another.
pub fn kiri_key() -> Option<PublicKey> {
    match for_tests("KIRI_UPDATE_KEY") {
        Some(another) => PublicKey::parse(&another),
        None => PublicKey::parse(EMBEDDED),
    }
}

/// What is signed of a release.
pub fn manifest(version: &str, sha: &str, size: u64, notes: &str) -> Vec<u8> {
    let notes = sha256(notes.as_bytes());
    format!("kiri-update-v1\n{version}\n{sha}\n{size}\n{notes}\n").into_bytes()
}

fn hash(bytes: &[u8]) -> Option<[u8; 32]> {
    let length = u32::try_from(bytes.len()).ok()?;
    let mut out = [0; 32];
    // SAFETY: it reads the `length` bytes of `bytes` and writes 32, which is what `out` measures.
    let status = unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, bytes.as_ptr(), length, out.as_mut_ptr(), 32)
    };
    (status == 0).then_some(out)
}

/// The SHA-256 of these bytes, in lowercase hexadecimal. Empty if Windows would not say, which matches nothing.
pub fn sha256(bytes: &[u8]) -> String {
    hash(bytes).map(|hash| hash.iter().map(|byte| format!("{byte:02x}")).collect()).unwrap_or_default()
}

/// Whether these bytes are the ones of that size and SHA-256.
pub fn are_those(bytes: &[u8], sha: &str, size: u64) -> bool {
    bytes.len() as u64 == size && size > 0 && sha256(bytes) == sha
}

struct Imported(BCRYPT_KEY_HANDLE);

impl Drop for Imported {
    fn drop(&mut self) {
        // SAFETY: it is its own, and it is closed only here.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

fn imported(key: &PublicKey) -> Option<Imported> {
    let mut blob = Vec::with_capacity(72);
    blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend(32_u32.to_le_bytes());
    blob.extend(key.0);
    let mut handle: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
    // SAFETY: the blob is the header and the 64 bytes it says, and lives through the call. Windows checks the point.
    let status = unsafe {
        let how = BCRYPT_ECCPUBLIC_BLOB;
        let nobody = std::ptr::null_mut();
        BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, nobody, how, &raw mut handle, blob.as_ptr(), 72, 0)
    };
    (status == 0).then(|| Imported(handle))
}

/// Whether `signature` is the one of that key over that release. Only well-formed values are even looked at.
pub fn is_signed(key: &PublicKey, version: &str, sha: &str, size: u64, notes: &str, signature: &str) -> bool {
    let hex = sha.len() == 64 && sha.bytes().all(|letter| matches!(letter, b'0'..=b'9' | b'a'..=b'f'));
    if !hex || size == 0 || size > MOST_ZIP {
        return false;
    }
    let Ok(signature) = STANDARD.decode(signature) else { return false };
    if signature.len() != 64 {
        return false;
    }
    let (Some(key), Some(digest)) = (imported(key), hash(&manifest(version, sha, size, notes))) else { return false };
    // SAFETY: the key is open; it reads the 32 bytes of the digest and the 64 of the signature.
    let status = unsafe {
        BCryptVerifySignature(key.0, std::ptr::null(), digest.as_ptr(), 32, signature.as_ptr(), 64, 0)
    };
    status == 0
}

#[cfg(test)]
pub mod tests {
    use super::*;

    // Made with Node (`crypto.sign`, `dsaEncoding: 'ieee-p1363'`), as `repartir/signing.mjs` signs, with keys made for
    // this and thrown away.
    pub const OURS: &str = "ebe6a23c6cc13271d34223b550f29a59dd9b6767e3cfb28f8877e0b90d58031c4f1a4ee4d76a12df2085b62c7f20fb9ebba91ac67830a9f2e5610b739b978cb3";
    const ANOTHER: &str = "49baa84e653a6de45c9873783f5d132a065f3e00de0c28342e7bdf42c5c652fba5bd13eb6be4c8f2a31b198bcbf3785dd14eb31b26035794188f8f0b1affc9b8";
    pub const ZIP: &[u8] = b"the bytes of a kiri.zip, for a test";
    pub const SHA: &str = "31c078f7ea618abb767828790350d94dee150281331fa01cd4bb1d1edad29eb1";
    pub const NOTES: &str = "• Faster start";
    /// Of version 0.6.0 of those bytes with those notes, by `OURS`.
    pub const SIGNATURE: &str = "9Di5XhixtjX68iJGMTkNCU05ACLJ2plxrkjmi0+bqRUDO2phrcQbqg5xOyP1HVJ2Zdt52pLiFP3bcnJ1iabZrg==";
    const BY_ANOTHER: &str = "B1R4lpVnhEfUtsAha5dWHDCv52R0IVgUDZcfZCKZzS66ml05VaX/2hl632mgQJz0f29D58Vsx8H7NyPR43NLsg==";

    #[test]
    fn a_signature_of_kiris_key_over_that_release_is_good() {
        let ours = PublicKey::parse(OURS).unwrap();
        let notes = sha256(NOTES.as_bytes());
        let said = format!("kiri-update-v1\n0.6.0\n{SHA}\n35\n{notes}\n").into_bytes();
        assert_eq!(manifest("0.6.0", SHA, 35, NOTES), said);
        assert!(is_signed(&ours, "0.6.0", SHA, 35, NOTES, SIGNATURE));
        assert!(!is_signed(&ours, "0.6.0", SHA, 35, "• Other notes", SIGNATURE), "notes that were not signed");
    }

    #[test]
    fn with_anything_changed_or_by_another_key_it_is_not() {
        let ours = PublicKey::parse(OURS).unwrap();
        let other_sha = SHA.replacen('3', "4", 1);
        let tampered = SIGNATURE.replacen('9', "8", 1);
        for (version, sha, size, signature) in [
            ("0.7.0", SHA, 35, SIGNATURE),
            ("0.6.0 ", SHA, 35, SIGNATURE),
            ("0.6.0", other_sha.as_str(), 35, SIGNATURE),
            ("0.6.0", SHA, 36, SIGNATURE),
            ("0.6.0", SHA, 35, tampered.as_str()),
            ("0.6.0", SHA, 35, BY_ANOTHER),
            ("0.6.0", SHA, 35, ""),
            ("0.6.0", SHA, 35, "not base64 !!"),
            ("0.6.0", SHA, 35, &SIGNATURE[..40]),
        ] {
            assert!(!is_signed(&ours, version, sha, size, NOTES, signature), "{version} {sha} {size} {signature}");
        }
        assert!(!is_signed(&PublicKey::parse(ANOTHER).unwrap(), "0.6.0", SHA, 35, NOTES, SIGNATURE));
        // A SHA-256 written otherwise is not the text that was signed.
        assert!(!is_signed(&ours, "0.6.0", &SHA.to_uppercase(), 35, NOTES, SIGNATURE));
        assert!(!is_signed(&ours, "0.6.0", SHA, MOST_ZIP + 1, NOTES, SIGNATURE));
    }

    #[test]
    fn bytes_of_another_size_or_hash_are_not_those_signed() {
        assert!(are_those(ZIP, SHA, 35));
        assert!(!are_those(ZIP, SHA, 34));
        assert!(!are_those(&ZIP[..34], SHA, 35));
        let mut one_changed = ZIP.to_vec();
        one_changed[3] ^= 1;
        assert!(!are_those(&one_changed, SHA, 35));
    }

    #[test]
    fn a_placeholder_or_something_that_is_not_a_key_verifies_nothing() {
        assert!(PublicKey::parse("# NO KEY YET\n").is_none());
        assert!(PublicKey::parse("").is_none());
        assert!(PublicKey::parse(&OURS[2..]).is_none());
        assert!(PublicKey::parse(&format!("{OURS}\n{ANOTHER}")).is_none());
        assert!(PublicKey::parse(&OURS.replacen('0', "g", 1)).is_none());
        assert!(PublicKey::parse(&format!("# kiri\n\n  {OURS}  \n")).is_some());
        // A point that is not on the curve is no key for Windows either.
        let off = PublicKey::parse(&"11".repeat(64)).unwrap();
        assert!(!is_signed(&off, "0.6.0", SHA, 35, NOTES, SIGNATURE));
    }

    /// What is in `public.key` is either the placeholder or one whole key: never something half written.
    #[test]
    fn what_is_embedded_is_the_placeholder_or_a_key() {
        let says_something = EMBEDDED.lines().any(|line| !line.trim().is_empty() && !line.starts_with('#'));
        assert_eq!(says_something, PublicKey::parse(EMBEDDED).is_some());
    }
}
