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

/// 16 symbols from a 31-letter alphabet without look-alikes: about 79 bits, so nobody guesses one.
pub fn invite_code() -> String {
    code(4)
}
/// Groups of four symbols from the same alphabet as invitations.
pub fn code(groups: usize) -> String {
    const A: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    (0..groups).map(|_| (0..4).map(|_| A[OsRng.gen_range(0..A.len())] as char).collect::<String>()).collect::<Vec<_>>().join("-")
}

/// Locks a small secret with this host's own key, tied to whom it belongs to.
pub fn seal(key: &[u8; 32], who: &str, secret: &[u8]) -> Vec<u8> {
    use ring::aead;
    let k = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key).expect("key length"));
    let mut n = [0u8; 12];
    OsRng.fill_bytes(&mut n);
    let mut b = secret.to_vec();
    k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(n), aead::Aad::from(who.as_bytes()), &mut b).expect("seal");
    [n.to_vec(), b].concat()
}
pub fn unseal(key: &[u8; 32], who: &str, sealed: &[u8]) -> Option<Vec<u8>> {
    use ring::aead;
    let k = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, key).ok()?);
    let (n, b) = sealed.split_at_checked(12)?;
    let mut b = b.to_vec();
    let n = aead::Nonce::assume_unique_for_key(n.try_into().ok()?);
    k.open_in_place(n, aead::Aad::from(who.as_bytes()), &mut b).ok().map(|x| x.to_vec())
}

/// Six digits for one half minute, as every authenticator app makes them (RFC 6238).
fn totp(secret: &[u8], step: i64) -> String {
    use ring::hmac;
    let k = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let h = hmac::sign(&k, &step.to_be_bytes());
    let (h, at) = (h.as_ref(), (h.as_ref()[19] & 15) as usize);
    let n = u32::from_be_bytes([h[at] & 0x7f, h[at + 1], h[at + 2], h[at + 3]]);
    format!("{:06}", n % 1_000_000)
}
/// What an authenticator app shows at that moment. Only tests need it.
#[doc(hidden)]
pub fn totp_now(secret: &[u8], secs: i64) -> String {
    totp(secret, secs / 30)
}
/// The half minute a code belongs to, if it is right now or next to it and newer than the last one used.
pub fn totp_step(secret: &[u8], code: &str, secs: i64, last: i64) -> Option<i64> {
    let now = secs / 30;
    (now - 1..=now + 1).filter(|s| *s > last).find(|s| totp(secret, *s) == code)
}
pub fn totp_secret() -> Vec<u8> {
    let mut b = vec![0u8; 20];
    OsRng.fill_bytes(&mut b);
    b
}
/// The secret as people type it, and as a picture carries it.
pub fn totp_uri(name: &str, secret: &[u8]) -> (String, String) {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let bits = |i: usize| {
        let at = |k: usize| u16::from(secret.get(k).copied().unwrap_or(0));
        (((at(i * 5 / 8) << 8 | at(i * 5 / 8 + 1)) >> (11 - i * 5 % 8)) & 31) as usize
    };
    let key: String = (0..(secret.len() * 8).div_ceil(5)).map(|i| A[bits(i)] as char).collect();
    let uri = format!("otpauth://totp/Afterlight%20Cinema:{name}?secret={key}&issuer=Afterlight%20Cinema");
    (key, uri)
}
/// The picture as rows of `1` and `0`. The interface draws it, so no picture travels.
pub fn qr(text: &str) -> Vec<String> {
    let Ok(q) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else { return vec![] };
    (0..q.size()).map(|y| (0..q.size()).map(|x| if q.get_module(x, y) { '1' } else { '0' }).collect()).collect()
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
    fn six_digits_as_every_app_makes_them() {
        // The published examples of RFC 6238, appendix B, shortened to six digits.
        let k = b"12345678901234567890";
        for (at, code) in [(59, "287082"), (1_111_111_109, "081804"), (1_234_567_890, "005924"), (20_000_000_000, "353130")] {
            assert_eq!(totp(k, at / 30), code);
            assert_eq!(totp_step(k, code, at, 0), Some(at / 30));
            assert_eq!(totp_step(k, code, at + 30, 0), Some(at / 30), "a clock may be half a minute off");
            assert_eq!(totp_step(k, code, at + 90, 0), None, "but not more");
            assert_eq!(totp_step(k, code, at, at / 30), None, "and each works once");
        }
        assert_eq!(totp_uri("a", k).0, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert!(qr(&totp_uri("a", k).1).len() > 20);
    }
    #[test]
    fn sealed_secrets_belong_to_one_person() {
        let k = [7u8; 32];
        let s = seal(&k, "u1", b"secret");
        assert_eq!(unseal(&k, "u1", &s).as_deref(), Some(&b"secret"[..]));
        assert!(unseal(&k, "u2", &s).is_none() && unseal(&[8; 32], "u1", &s).is_none() && unseal(&k, "u1", b"short").is_none());
        assert_ne!(seal(&k, "u1", b"secret"), s);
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
