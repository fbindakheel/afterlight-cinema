use argon2::{
    Argon2,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::{Rng, RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Instant};

pub fn hash_password(p: &str) -> String {
    Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut OsRng)).expect("argon2").to_string()
}
pub fn check_password(p: &str, stored: &str) -> bool {
    PasswordHash::new(stored).map(|h| Argon2::default().verify_password(p.as_bytes(), &h).is_ok()).unwrap_or(false)
}
pub fn signing_key() -> SigningKey {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    SigningKey::from_bytes(&b)
}
pub fn random_token() -> String {
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    B64.encode(b)
}
pub fn random_id() -> String {
    let mut b = [0u8; 12];
    OsRng.fill_bytes(&mut b);
    B64.encode(b)
}
pub fn token_hash(t: &str) -> Vec<u8> {
    Sha256::digest(t.as_bytes()).to_vec()
}

/// 8 symbols from a 31-letter alphabet without look-alikes: about 8.5e11 codes, and joins are rate limited.
pub fn invite_code() -> String {
    const A: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let s: String = (0..8).map(|_| A[OsRng.gen_range(0..A.len())] as char).collect();
    format!("{}-{}", &s[..4], &s[4..])
}

/// Short-lived, signed proof that a member may read one file. Media hosts verify it offline.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Ticket {
    pub hash: String,
    pub user: String,
    pub exp: i64,
    /// Whether the bytes are for a copy that stays. Sources send these after anything being watched.
    #[serde(default)]
    pub keep: bool,
    /// The people it is good for asking. Hosts before 0.6 left this out.
    #[serde(default)]
    pub from: Option<Vec<String>>,
    /// When it was written, so that everything written before a removal can be turned away.
    #[serde(default)]
    pub iat: i64,
}

pub fn sign_ticket(k: &SigningKey, t: &Ticket) -> String {
    let body = serde_json::to_vec(t).unwrap();
    format!("{}.{}", B64.encode(&body), B64.encode(k.sign(&body).to_bytes()))
}
pub fn verify_ticket(pubkey: &str, ticket: &str, now: i64) -> Option<Ticket> {
    let key = VerifyingKey::from_bytes(&B64.decode(pubkey).ok()?.try_into().ok()?).ok()?;
    let (b, s) = ticket.split_once('.')?;
    let body = B64.decode(b).ok()?;
    key.verify(&body, &Signature::from_slice(&B64.decode(s).ok()?).ok()?).ok()?;
    serde_json::from_slice::<Ticket>(&body).ok().filter(|t| t.exp > now)
}
pub fn public_key(k: &SigningKey) -> String {
    B64.encode(k.verifying_key().to_bytes())
}

/// Token bucket keyed by caller.
#[derive(Default)]
pub struct Limiter(HashMap<String, (f64, Instant)>);
impl Limiter {
    pub fn allow(&mut self, key: &str, burst: f64, per_sec: f64) -> bool {
        let now = Instant::now();
        if self.0.len() > 10_000 {
            self.0.retain(|_, v| now.duration_since(v.1).as_secs() < 600);
        }
        let e = self.0.entry(key.into()).or_insert((burst, now));
        e.0 = (e.0 + now.duration_since(e.1).as_secs_f64() * per_sec).min(burst);
        e.1 = now;
        if e.0 < 1.0 {
            return false;
        }
        e.0 -= 1.0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tickets() {
        let k = signing_key();
        let t = sign_ticket(&k, &Ticket { hash: "h".into(), user: "u".into(), exp: 100, ..Default::default() });
        assert!(verify_ticket(&public_key(&k), &t, 50).is_some());
        assert!(verify_ticket(&public_key(&k), &t, 101).is_none(), "expired");
        assert!(verify_ticket(&public_key(&signing_key()), &t, 50).is_none(), "wrong key");
        let forged = format!("{}.{}", B64.encode(br#"{"hash":"x","user":"u","exp":100}"#), t.split_once('.').unwrap().1);
        assert!(verify_ticket(&public_key(&k), &forged, 50).is_none(), "tampered");
    }
    #[test]
    fn limiter() {
        let mut l = Limiter::default();
        assert!((0..5).all(|_| l.allow("a", 5.0, 0.001)));
        assert!(!l.allow("a", 5.0, 0.001));
        assert!(l.allow("b", 5.0, 0.001));
    }
    #[test]
    fn passwords() {
        let h = hash_password("correct horse");
        assert!(check_password("correct horse", &h) && !check_password("nope", &h));
    }
}
