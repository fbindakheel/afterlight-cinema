//! Trust by fingerprint. The invitation link carries the host's certificate hash, so no public CA,
//! domain or paid certificate is involved and an interceptor can't substitute its own.
#![allow(deprecated)]
use rustls::{
    DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use std::{sync::Arc, time::Duration};

#[derive(Debug)]
struct Pin(String);
impl ServerCertVerifier for Pin {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if afterlight_server::sha256_hex(cert) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::General("certificate does not match the pinned fingerprint".into()))
        }
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            d,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            d,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

pub fn config(fp: &str) -> rustls::ClientConfig {
    let _ = rustls::crypto::ring::default_provider().install_default();
    rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pin(fp.to_lowercase())))
        .with_no_client_auth()
}
pub fn client(fp: &str) -> reqwest::Client {
    client_as(fp, None)
}
/// `here` proves to the host in this very app that a request comes from this app, not from elsewhere.
pub fn client_as(fp: &str, here: Option<&str>) -> reqwest::Client {
    let mut h = reqwest::header::HeaderMap::new();
    if let Some(v) = here.and_then(|k| k.parse().ok()) {
        h.insert(afterlight_server::HERE, v);
    }
    h.insert(afterlight_server::WIRE_HEADER, afterlight_protocol::WIRE.into());
    reqwest::Client::builder()
        .default_headers(h)
        // Our own server never sends anyone elsewhere, so nobody else gets to either.
        .redirect(reqwest::redirect::Policy::none())
        .use_preconfigured_tls(config(fp))
        .no_proxy()
        .connect_timeout(Duration::from_secs(4))
        .read_timeout(Duration::from_secs(25))
        .pool_idle_timeout(Duration::from_secs(60))
        .tcp_keepalive(Duration::from_secs(20))
        .build()
        .expect("http client")
}
