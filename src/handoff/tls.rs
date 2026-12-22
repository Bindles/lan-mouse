//! TLS for handoff sessions. Reuses the Lan Mouse certificate and the
//! authorized fingerprint list, so only already paired PCs can connect.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, RwLock},
};

use rustls::{
    DigitallySignedStruct, DistinguishedName, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
};
use tokio::net::TcpStream;
use tokio_rustls::{
    TlsAcceptor, TlsConnector, client::TlsStream as ClientTlsStream,
    server::TlsStream as ServerTlsStream,
};

use crate::crypto;

#[derive(Debug)]
struct PeerVerifier {
    authorized: Arc<RwLock<HashMap<String, String>>>,
    provider: Arc<CryptoProvider>,
}

impl PeerVerifier {
    fn check(&self, cert: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        let fp = crypto::generate_fingerprint(cert.as_ref());
        if self.authorized.read().expect("lock").contains_key(&fp) {
            Ok(())
        } else {
            Err(rustls::Error::General(format!(
                "unauthorized fingerprint {fp}"
            )))
        }
    }
    fn verify_sig(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
        tls13: bool,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        if tls13 {
            verify_tls13_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        } else {
            verify_tls12_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }
    }
}

impl ServerCertVerifier for PeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify_sig(message, cert, dss, false)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify_sig(message, cert, dss, true)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

impl ClientCertVerifier for PeerVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.check(end_entity)?;
        Ok(ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify_sig(message, cert, dss, false)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify_sig(message, cert, dss, true)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn configs(
    cert_path: &Path,
    authorized: &HashMap<String, String>,
) -> Result<(TlsAcceptor, TlsConnector), String> {
    let cert = crypto::load_certificate(cert_path).map_err(|e| format!("load cert: {e}"))?;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(PeerVerifier {
        authorized: Arc::new(RwLock::new(authorized.clone())),
        provider: provider.clone(),
    });
    let certs: Vec<CertificateDer<'static>> = cert.certificate.clone();
    let key = || {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            cert.private_key.serialized_der.clone(),
        ))
    };
    let server = rustls::ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls versions: {e}"))?
        .with_client_cert_verifier(verifier.clone())
        .with_single_cert(certs.clone(), key())
        .map_err(|e| format!("tls server cert: {e}"))?;
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("tls versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_client_auth_cert(certs, key())
        .map_err(|e| format!("tls client cert: {e}"))?;
    Ok((
        TlsAcceptor::from(Arc::new(server)),
        TlsConnector::from(Arc::new(client)),
    ))
}

pub async fn accept(
    tcp: TcpStream,
    cert_path: &Path,
    authorized: &HashMap<String, String>,
) -> Result<ServerTlsStream<TcpStream>, String> {
    let (acceptor, _) = configs(cert_path, authorized)?;
    acceptor
        .accept(tcp)
        .await
        .map_err(|e| format!("tls accept: {e}"))
}

pub async fn connect(
    tcp: TcpStream,
    cert_path: &Path,
    authorized: &HashMap<String, String>,
) -> Result<ClientTlsStream<TcpStream>, String> {
    let (_, connector) = configs(cert_path, authorized)?;
    let name =
        ServerName::try_from("lan-mouse".to_string()).map_err(|e| format!("tls name: {e}"))?;
    connector
        .connect(name, tcp)
        .await
        .map_err(|e| format!("tls connect: {e}"))
}
