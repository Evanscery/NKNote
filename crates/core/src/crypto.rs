//! End-to-end encryption for everything that leaves the device.
//!
//! password ──Argon2id──▶ KEK ──unwrap──▶ MK (random 256-bit)
//! recovery code ─HKDF──▶ KEK'─unwrap──┘
//! MK ──HKDF──▶ k_log / k_blob / k_name
//!
//! Sealed format: [version=1][nonce 24][XChaCha20-Poly1305 ciphertext+tag], AAD = remote path.

use anyhow::{anyhow, bail, Result};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::util::{b32, b32_decode, b64, b64_decode, random_bytes};

pub type Key = [u8; 32];

#[derive(Clone)]
pub struct Keys {
    pub master: Key,
    pub log: Key,
    pub blob: Key,
    pub name: Key,
}

impl Keys {
    pub fn derive(master: Key) -> Keys {
        Keys { master, log: subkey(&master, b"diary/log/v1"), blob: subkey(&master, b"diary/blob/v1"), name: subkey(&master, b"diary/name/v1") }
    }

    /// Remote file name for a blob: HMAC hides the plaintext content hash.
    pub fn blob_name(&self, hash: &str) -> String {
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&self.name).expect("hmac key");
        mac.update(hash.as_bytes());
        crate::util::hex(&mac.finalize().into_bytes()[..16])
    }
}

fn subkey(master: &Key, info: &[u8]) -> Key {
    let hk = Hkdf::<Sha256>::new(Some(b"diary-vault"), master);
    let mut out = [0u8; 32];
    hk.expand(info, &mut out).expect("hkdf len");
    out
}

pub fn seal(key: &Key, plaintext: &[u8], aad: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let nonce = random_bytes::<24>();
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: plaintext, aad }).expect("encrypt");
    let mut out = Vec::with_capacity(1 + 24 + ct.len());
    out.push(1);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

pub fn open(key: &Key, sealed: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < 1 + 24 + 16 || sealed[0] != 1 {
        bail!("unsupported or truncated ciphertext");
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(XNonce::from_slice(&sealed[1..25]), Payload { msg: &sealed[25..], aad })
        .map_err(|_| anyhow!("decryption failed (wrong key or tampered data)"))
}

// ---------- vault header (stored in plaintext as vault.json) ----------

#[derive(Serialize, Deserialize, Clone)]
pub struct KdfParams {
    pub alg: String,
    pub salt: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct VaultHeader {
    pub format: u32,
    pub vault_id: String,
    pub created: i64,
    pub kdf: KdfParams,
    /// MK sealed under the password-derived KEK.
    pub password_slot: String,
    /// MK sealed under the recovery-code-derived KEK.
    pub recovery_slot: String,
    pub recovery_salt: String,
}

#[cfg(test)]
const ARGON_M_KIB: u32 = 1024;
#[cfg(not(test))]
const ARGON_M_KIB: u32 = 64 * 1024;

fn password_kek(password: &str, kdf: &KdfParams) -> Result<Key> {
    let params = argon2::Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).map_err(|e| anyhow!("{e}"))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = [0u8; 32];
    argon.hash_password_into(password.as_bytes(), &b64_decode(&kdf.salt)?, &mut out).map_err(|e| anyhow!("{e}"))?;
    Ok(out)
}

fn recovery_kek(code: &[u8], salt: &[u8]) -> Key {
    let hk = Hkdf::<Sha256>::new(Some(salt), code);
    let mut out = [0u8; 32];
    hk.expand(b"diary/recovery/v1", &mut out).expect("hkdf len");
    out
}

/// Pretty recovery code: 32 base32 chars in groups of 4.
pub fn format_recovery(code: &[u8]) -> String {
    b32(code).to_uppercase().as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

/// Creates a fresh vault. Returns (header, master key, human recovery code).
pub fn create_vault(password: &str) -> Result<(VaultHeader, Key, String)> {
    if password.chars().count() < 6 {
        bail!("密码至少 6 位");
    }
    let master: Key = random_bytes();
    let kdf = KdfParams { alg: "argon2id".into(), salt: b64(&random_bytes::<16>()), m_kib: ARGON_M_KIB, t: 3, p: 1 };
    let kek = password_kek(password, &kdf)?;
    let code = random_bytes::<20>();
    let rsalt = random_bytes::<16>();
    let rkek = recovery_kek(&code, &rsalt);
    let vault_id = crate::util::new_id();
    let header = VaultHeader {
        format: 1,
        vault_id: vault_id.clone(),
        created: crate::util::now_ms(),
        kdf,
        password_slot: b64(&seal(&kek, &master, vault_id.as_bytes())),
        recovery_slot: b64(&seal(&rkek, &master, vault_id.as_bytes())),
        recovery_salt: b64(&rsalt),
    };
    Ok((header, master, format_recovery(&code)))
}

pub fn unlock_with_password(h: &VaultHeader, password: &str) -> Result<Key> {
    let kek = password_kek(password, &h.kdf)?;
    let mk = open(&kek, &b64_decode(&h.password_slot)?, h.vault_id.as_bytes()).map_err(|_| anyhow!("密码错误"))?;
    mk.try_into().map_err(|_| anyhow!("bad master key"))
}

pub fn unlock_with_recovery(h: &VaultHeader, code: &str) -> Result<Key> {
    let code = b32_decode(code).ok_or_else(|| anyhow!("恢复码格式错误"))?;
    let rkek = recovery_kek(&code, &b64_decode(&h.recovery_salt)?);
    let mk = open(&rkek, &b64_decode(&h.recovery_slot)?, h.vault_id.as_bytes()).map_err(|_| anyhow!("恢复码错误"))?;
    mk.try_into().map_err(|_| anyhow!("bad master key"))
}

/// Re-wrap MK under a new password (used after recovery or password change).
pub fn rewrap_password(h: &mut VaultHeader, master: &Key, password: &str) -> Result<()> {
    h.kdf.salt = b64(&random_bytes::<16>());
    let kek = password_kek(password, &h.kdf)?;
    h.password_slot = b64(&seal(&kek, master, h.vault_id.as_bytes()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vault_roundtrip() {
        let (h, mk, code) = create_vault("hunter22").unwrap();
        assert_eq!(unlock_with_password(&h, "hunter22").unwrap(), mk);
        assert!(unlock_with_password(&h, "wrong-pass").is_err());
        assert_eq!(unlock_with_recovery(&h, &code).unwrap(), mk);
        assert_eq!(unlock_with_recovery(&h, &code.to_lowercase()).unwrap(), mk);
    }
    #[test]
    fn seal_binds_aad() {
        let k = Keys::derive(random_bytes());
        let s = seal(&k.log, b"hello", b"a/b");
        assert_eq!(open(&k.log, &s, b"a/b").unwrap(), b"hello");
        assert!(open(&k.log, &s, b"a/c").is_err());
        assert_eq!(k.blob_name("x").len(), 32);
    }
}
