use std::fmt;
use std::fs;
use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit, Nonce as AeadNonce, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use totp_rs::{Builder, Secret, Totp};

use crate::error::BackendError;

pub const TOTP_ISSUER: &str = "Lieshees";
pub const RECOVERY_CODE_COUNT: usize = 10;

#[derive(Clone)]
pub struct MasterKey {
    key: [u8; 32],
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey(<redacted>)")
    }
}

impl MasterKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self { key: bytes }
    }

    pub fn key_bytes(&self) -> &[u8; 32] {
        &self.key
    }
}

/// Load a 32-byte master key from a file containing either raw bytes or
/// base64 text that decodes to 32 bytes.
pub fn load_master_key(path: &Path) -> Result<MasterKey, BackendError> {
    let bytes = fs::read(path).map_err(|e| {
        BackendError::Config(format!(
            "failed to read master key at {}: {e}",
            path.display()
        ))
    })?;
    parse_master_key_bytes(&bytes)
}

pub fn parse_master_key_bytes(bytes: &[u8]) -> Result<MasterKey, BackendError> {
    if bytes.len() == 32 {
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| BackendError::Config("master key must be exactly 32 bytes".into()))?;
        return Ok(MasterKey::from_bytes(key));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| BackendError::Config("master key must be 32 raw bytes or base64".into()))?;
    let trimmed = text.trim();
    fn decode_key(engine: &impl Engine, text: &str) -> Option<[u8; 32]> {
        let decoded = engine.decode(text).ok()?;
        if decoded.len() != 32 {
            return None;
        }
        decoded.try_into().ok()
    }
    if let Some(key) = decode_key(&STANDARD, trimmed)
        .or_else(|| decode_key(&STANDARD_NO_PAD, trimmed))
        .or_else(|| decode_key(&URL_SAFE, trimmed))
        .or_else(|| decode_key(&URL_SAFE_NO_PAD, trimmed))
    {
        return Ok(MasterKey::from_bytes(key));
    }
    Err(BackendError::Config(
        "master key must be 32 raw bytes or base64 decoding to 32 bytes".into(),
    ))
}

#[derive(Debug, Clone)]
pub struct EncryptedSecret {
    pub key_id: String,
    pub format_version: u32,
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

pub const SECRET_FORMAT_VERSION: u32 = 1;

pub fn encrypt_secret(
    master: &MasterKey,
    key_id: &str,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<EncryptedSecret, BackendError> {
    let cipher = Aes256Gcm::new_from_slice(master.key_bytes())
        .map_err(|_| BackendError::Crypto("invalid AES-256 key length".into()))?;
    let nonce_bytes: [u8; 12] = random_bytes_vec(12)?
        .try_into()
        .map_err(|_| BackendError::Crypto("invalid nonce length".into()))?;
    let nonce = Nonce::from(nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| BackendError::Crypto("encryption failed".into()))?;
    Ok(EncryptedSecret {
        key_id: key_id.to_owned(),
        format_version: SECRET_FORMAT_VERSION,
        nonce: nonce_bytes,
        ciphertext,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn decrypt_secret(
    master: &MasterKey,
    key_id: &str,
    format_version: u32,
    aad: &[u8],
    nonce: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, BackendError> {
    if format_version != SECRET_FORMAT_VERSION {
        return Err(BackendError::Crypto(format!(
            "unsupported secret format version {format_version}"
        )));
    }
    if key_id.is_empty() {
        return Err(BackendError::Crypto("missing key id".into()));
    }
    let nonce_array: [u8; 12] = nonce
        .try_into()
        .map_err(|_| BackendError::Crypto("invalid nonce length".into()))?;
    let cipher = Aes256Gcm::new_from_slice(master.key_bytes())
        .map_err(|_| BackendError::Crypto("invalid AES-256 key length".into()))?;
    let nonce = Nonce::from(nonce_array);
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| BackendError::Crypto("secret decryption failed".into()))
}

/// AES-GCM nonce type alias check helper used by tests.
#[allow(dead_code)]
fn _assert_nonce_type(_: &AeadNonce<Aes256Gcm>) {}

pub fn random_bytes(buf: &mut [u8]) -> Result<(), BackendError> {
    getrandom::getrandom(buf)
        .map_err(|e| BackendError::Crypto(format!("failed to read OS randomness: {e}")))
}

pub fn random_bytes_vec(len: usize) -> Result<Vec<u8>, BackendError> {
    let mut buf = vec![0u8; len];
    random_bytes(&mut buf)?;
    Ok(buf)
}

/// CSPRNG token encoded with base64url without padding.
pub fn random_token(num_bytes: usize) -> Result<String, BackendError> {
    let bytes = random_bytes_vec(num_bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    bool::from(a.ct_eq(b))
}

#[derive(Debug, Clone)]
pub struct PasswordCheck {
    pub valid: bool,
    pub needs_rehash: bool,
}

pub fn hash_password(
    password: &str,
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<String, BackendError> {
    let params = Params::new(memory_kib, iterations, parallelism, None)
        .map_err(|e| BackendError::Crypto(format!("invalid Argon2 parameters: {e}")))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut salt_bytes = [0u8; 16];
    random_bytes(&mut salt_bytes)?;
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|e| BackendError::Crypto(format!("salt encoding failed: {e}")))?;
    let hash = argon
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| BackendError::Crypto(format!("password hashing failed: {e}")))?;
    Ok(hash.to_string())
}

pub fn verify_password(
    password: &str,
    phc: &str,
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
) -> Result<PasswordCheck, BackendError> {
    let parsed = PasswordHash::new(phc)
        .map_err(|e| BackendError::Crypto(format!("stored password hash is invalid: {e}")))?;
    let valid = Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok();
    let needs_rehash = match Params::try_from(&parsed) {
        Ok(params) => {
            params.m_cost() != memory_kib
                || params.t_cost() != iterations
                || params.p_cost() != parallelism
        }
        Err(_) => true,
    };
    Ok(PasswordCheck {
        valid,
        needs_rehash: valid && needs_rehash,
    })
}

pub struct TotpEnrollment {
    pub secret_bytes: [u8; 20],
    pub secret_base32: String,
    pub otpauth_url: String,
}

pub fn create_totp_enrollment(account: &str) -> Result<TotpEnrollment, BackendError> {
    let mut secret_bytes = [0u8; 20];
    random_bytes(&mut secret_bytes)?;
    let totp = build_totp(&secret_bytes, account)?;
    let otpauth_url = totp
        .to_url()
        .map_err(|e| BackendError::Crypto(format!("failed to build otpauth URL: {e}")))?;
    let secret_base32 = Secret::from(secret_bytes).to_base32();
    Ok(TotpEnrollment {
        secret_bytes,
        secret_base32,
        otpauth_url,
    })
}

fn build_totp(secret: &[u8], account: &str) -> Result<Totp, BackendError> {
    Builder::new()
        .with_secret(secret.to_vec())
        .with_account_name(account)
        .with_issuer(Some(TOTP_ISSUER))
        .build()
        .map_err(|e| BackendError::Crypto(format!("failed to build TOTP: {e}")))
}

/// Verify a TOTP code with skew <= 1 and return the matched step.
pub fn verify_totp_code(secret: &[u8], code: &str, unix_time: u64) -> Option<u64> {
    let totp = build_totp(secret, "user").ok()?;
    totp.check(code.trim(), unix_time)
}

/// Current TOTP code for a base32 secret (used by tests and local tooling).
pub fn current_totp_code(secret_base32: &str, unix_time: u64) -> Result<String, BackendError> {
    let secret = Secret::try_from_base32(secret_base32.trim())
        .map_err(|e| BackendError::Crypto(format!("invalid base32 TOTP secret: {e}")))?;
    let totp = Builder::new()
        .with_secret(secret)
        .with_account_name("user")
        .with_issuer(Some(TOTP_ISSUER))
        .build()
        .map_err(|e| BackendError::Crypto(format!("failed to build TOTP: {e}")))?;
    let step = unix_time / totp.step();
    Ok(totp.generate(step * totp.step()).to_string())
}

pub fn generate_recovery_codes() -> Result<Vec<String>, BackendError> {
    let mut codes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    for _ in 0..RECOVERY_CODE_COUNT {
        // 12 random bytes -> 16 base64url characters (~96 bits entropy).
        codes.push(random_token(12)?);
    }
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random_test_master_key() -> MasterKey {
        let key: [u8; 32] = random_bytes_vec(32).unwrap().try_into().unwrap();
        MasterKey::from_bytes(key)
    }

    #[test]
    fn master_key_accepts_raw_and_base64() {
        let raw: [u8; 32] = random_bytes_vec(32).unwrap().try_into().unwrap();
        let key = parse_master_key_bytes(&raw).unwrap();
        assert_eq!(key.key_bytes(), &raw);

        let encoded = STANDARD.encode(raw);
        let key = parse_master_key_bytes(format!("{encoded}\n").as_bytes()).unwrap();
        assert_eq!(key.key_bytes(), &raw);

        let url = URL_SAFE_NO_PAD.encode(raw);
        let key = parse_master_key_bytes(url.as_bytes()).unwrap();
        assert_eq!(key.key_bytes(), &raw);

        assert!(parse_master_key_bytes(b"short").is_err());
        assert!(parse_master_key_bytes(&[0u8; 31]).is_err());
        let wrong = STANDARD.encode([0u8; 16]);
        assert!(parse_master_key_bytes(wrong.as_bytes()).is_err());
    }

    #[test]
    fn encrypt_decrypt_round_trip_and_tamper_fails() {
        let master = random_test_master_key();
        let aad = b"user:test:totp";
        let plaintext = b"super secret totp bytes";
        let encrypted = encrypt_secret(&master, "k1", aad, plaintext).unwrap();
        assert_eq!(encrypted.format_version, SECRET_FORMAT_VERSION);
        assert_eq!(encrypted.key_id, "k1");
        assert_ne!(encrypted.ciphertext, plaintext);

        let decrypted = decrypt_secret(
            &master,
            &encrypted.key_id,
            encrypted.format_version,
            aad,
            &encrypted.nonce,
            &encrypted.ciphertext,
        )
        .unwrap();
        assert_eq!(decrypted, plaintext);

        // Wrong AAD fails.
        assert!(decrypt_secret(
            &master,
            &encrypted.key_id,
            encrypted.format_version,
            b"other-aad",
            &encrypted.nonce,
            &encrypted.ciphertext,
        )
        .is_err());

        // Tampered ciphertext fails.
        let mut tampered = encrypted.ciphertext.clone();
        tampered[0] ^= 1;
        assert!(decrypt_secret(
            &master,
            &encrypted.key_id,
            encrypted.format_version,
            aad,
            &encrypted.nonce,
            &tampered,
        )
        .is_err());

        // A second encryption uses a fresh nonce.
        let second = encrypt_secret(&master, "k1", aad, plaintext).unwrap();
        assert_ne!(encrypted.nonce, second.nonce);
    }

    #[test]
    fn argon2_hash_and_verify() {
        let password = random_token(24).unwrap();
        let wrong = random_token(24).unwrap();
        let invalid_hash = random_token(8).unwrap();
        let phc = hash_password(&password, 1024, 1, 1).unwrap();
        assert!(phc.starts_with("$argon2id$"));
        let ok = verify_password(&password, &phc, 1024, 1, 1).unwrap();
        assert!(ok.valid);
        assert!(!ok.needs_rehash);

        let bad = verify_password(&wrong, &phc, 1024, 1, 1).unwrap();
        assert!(!bad.valid);
        assert!(!bad.needs_rehash);

        let changed = verify_password(&password, &phc, 2048, 1, 1).unwrap();
        assert!(changed.valid);
        assert!(changed.needs_rehash);

        assert!(verify_password(&random_token(4).unwrap(), &invalid_hash, 1024, 1, 1).is_err());
    }

    #[test]
    fn totp_round_trip_and_skew() {
        let enrollment = create_totp_enrollment("alice").unwrap();
        assert!(!enrollment.secret_base32.is_empty());
        assert!(enrollment.otpauth_url.starts_with("otpauth://totp/"));
        assert!(enrollment.otpauth_url.contains("issuer=Lieshees"));

        let now = 1_700_000_000u64;
        let code = current_totp_code(&enrollment.secret_base32, now).unwrap();
        assert_eq!(code.len(), 6);

        let step = verify_totp_code(&enrollment.secret_bytes, &code, now).unwrap();
        assert_eq!(step, now / 30);

        // Previous step is accepted within skew <= 1.
        let prev_code = current_totp_code(&enrollment.secret_base32, now - 30).unwrap();
        if prev_code != code {
            assert_eq!(
                verify_totp_code(&enrollment.secret_bytes, &prev_code, now).unwrap(),
                now / 30 - 1
            );
        }
        // Two steps back is rejected.
        let old_code = current_totp_code(&enrollment.secret_base32, now - 60).unwrap();
        assert!(verify_totp_code(&enrollment.secret_bytes, &old_code, now).is_none());
        assert!(
            verify_totp_code(&enrollment.secret_bytes, "000000", now).is_none() || code == "000000"
        );
    }

    #[test]
    fn recovery_codes_are_unique_and_high_entropy() {
        let codes = generate_recovery_codes().unwrap();
        assert_eq!(codes.len(), RECOVERY_CODE_COUNT);
        let mut unique = std::collections::HashSet::new();
        for code in &codes {
            assert_eq!(code.len(), 16);
            assert!(unique.insert(code.clone()));
            assert_eq!(sha256_hex(code.as_bytes()).len(), 64);
        }
    }

    #[test]
    fn tokens_use_url_safe_base64url() {
        let token = random_token(32).unwrap();
        assert_eq!(token.len(), 43);
        assert!(token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}
