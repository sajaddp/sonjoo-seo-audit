//! Peer metadata from the same certificate verification policy as the HTTP client.
use anyhow::{Context as _, Result, bail};
use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, sync::Arc};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsObservation {
    pub version: String,
    pub alpn: Option<String>,
    /// UTC epoch milliseconds from the verified leaf certificate.
    pub not_after: Option<i64>,
}

// Keep HTTP and peer observations on the same trust policy, independent of OS roots.
pub(super) fn client_config(fixture_root: Option<&[u8]>) -> Result<ClientConfig> {
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(root) = fixture_root {
        roots.add(CertificateDer::from(root))?;
    }
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(config)
}

pub(super) async fn observe(
    url: &Url,
    addresses: &[SocketAddr],
    mut config: ClientConfig,
) -> Result<TlsObservation> {
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let server_name = rustls::pki_types::ServerName::try_from(
        url.host_str()
            .context("missing TLS hostname")?
            .trim_matches(['[', ']'])
            .to_owned(),
    )?;
    let stream = TcpStream::connect(addresses)
        .await
        .context("TLS probe TCP connection failed")?;
    let stream = TlsConnector::from(Arc::new(config))
        .connect(server_name, stream)
        .await
        .context("TLS probe handshake failed")?;
    let (_, connection) = stream.get_ref();
    let version = match connection.protocol_version() {
        Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2",
        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3",
        _ => bail!("TLS probe did not negotiate a supported protocol"),
    };
    let alpn = connection
        .alpn_protocol()
        .and_then(|value| std::str::from_utf8(value).ok())
        .map(str::to_owned);
    let not_after = connection
        .peer_certificates()
        .and_then(|certificates| certificates.first())
        .and_then(|certificate| certificate_expiry(certificate.as_ref()));
    Ok(TlsObservation {
        version: version.to_owned(),
        alpn,
        not_after,
    })
}

// Read a single definite-length DER element. Rustls has already verified the certificate.
fn element<'a>(input: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, content) = rest.split_first()?;
    let (length, content) = if first < 128 {
        (usize::from(first), content)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > size_of::<usize>() {
            return None;
        }
        let (encoded, remainder) = content.split_at_checked(count)?;
        if encoded.first() == Some(&0) {
            return None;
        }
        let length = encoded.iter().try_fold(0usize, |total, byte| {
            total.checked_mul(256)?.checked_add(usize::from(*byte))
        })?;
        if length < 128 {
            return None;
        }
        (length, remainder)
    };
    let (value, remainder) = content.split_at_checked(length)?;
    *input = remainder;
    Some((tag, value))
}

fn tagged<'a>(input: &mut &'a [u8], expected_tag: u8) -> Option<&'a [u8]> {
    let (tag, value) = element(input)?;
    (tag == expected_tag).then_some(value)
}

fn certificate_expiry(mut bytes: &[u8]) -> Option<i64> {
    // Certificate ::= SEQUENCE { tbsCertificate, signatureAlgorithm, signatureValue }.
    let mut certificate = tagged(&mut bytes, 0x30)?;
    let mut tbs = tagged(&mut certificate, 0x30)?;
    if tbs.first() == Some(&0xa0) {
        tagged(&mut tbs, 0xa0)?; // optional explicit version
    }
    tagged(&mut tbs, 0x02)?; // serial number
    tagged(&mut tbs, 0x30)?; // signature algorithm
    tagged(&mut tbs, 0x30)?; // issuer
    let mut validity = tagged(&mut tbs, 0x30)?;
    element(&mut validity)?; // notBefore
    let (tag, value) = element(&mut validity)?;
    if !validity.is_empty() {
        return None;
    }
    let value = std::str::from_utf8(value).ok()?;
    let canonical = match tag {
        0x17 if value.len() == 13 => {
            let year = value.get(..2)?.parse::<u8>().ok()?;
            format!("{}{value}", if year >= 50 { "19" } else { "20" })
        }
        0x18 if value.len() == 15 => value.to_owned(),
        _ => return None,
    };
    jiff::civil::DateTime::strptime("%Y%m%d%H%M%SZ", &canonical)
        .ok()
        .and_then(|value| jiff::tz::Offset::UTC.to_timestamp(value).ok())
        .map(jiff::Timestamp::as_millisecond)
}
