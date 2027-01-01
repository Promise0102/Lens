//! The paired WindSend certificate and key are read only from validated local files.
use crate::files;
use aws_lc_rs::digest;
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::NoServerSessionStorage,
};
use std::{fs, path::Path, sync::Arc, time::SystemTime};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<[u8; 32]>;
pub type Stamp = [(u64, SystemTime); 3];
const PATHS: [&str; 3] = ["config.yaml", r"tls\cert.pem", r"tls\key.pem"];

pub struct Credentials {
    pub server: Arc<ServerConfig>,
    pub key: Secret,
    leaf: digest::Digest,
}

pub fn stamp(dir: &Path) -> Option<Stamp> {
    let mut result = [(0, SystemTime::UNIX_EPOCH); 3];
    for (i, name) in PATHS.iter().enumerate() {
        let m = fs::symlink_metadata(dir.join(name)).ok()?;
        if !m.is_file() || m.len() == 0 {
            return None;
        }
        result[i] = (m.len(), m.modified().ok()?);
    }
    Some(result)
}

// Accept just WindSend's top-level scalar, never aliases, folded or duplicate fields.
pub fn parse_key(input: &[u8]) -> Option<Secret> {
    let text = std::str::from_utf8(input)
        .ok()?
        .trim_start_matches('\u{feff}');
    let mut found = None;
    for line in text.lines().filter(|s| !s.starts_with([' ', '\t'])) {
        let Some((name, raw)) = line.split_once(':') else {
            continue;
        };
        if name.trim() != "secretKeyHex" {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let mut v = raw.split('#').next()?.trim();
        if v.len() == 66 && v.starts_with(['"', '\'']) && v.as_bytes()[0] == v.as_bytes()[65] {
            v = &v[1..65];
        }
        if v.len() != 64 || !v.is_ascii() {
            return None;
        }
        let mut bytes = Zeroizing::new([0; 32]);
        for (i, byte) in bytes.iter_mut().enumerate() {
            let pair = &v[2 * i..2 * i + 2];
            if !pair.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            *byte = u8::from_str_radix(pair, 16).ok()?;
        }
        found = Some(bytes);
    }
    found
}

impl Credentials {
    pub fn load(dir: &Path) -> Option<Self> {
        let yaml = Zeroizing::new(files::limited(&dir.join(PATHS[0]), 512 << 10)?);
        let key = parse_key(&yaml)?;
        let cert = files::limited(&dir.join(PATHS[1]), 256 << 10)?;
        let private = Zeroizing::new(files::limited(&dir.join(PATHS[2]), 256 << 10)?);
        let chain = CertificateDer::pem_slice_iter(&cert)
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let leaf = digest::digest(&digest::SHA256, chain.first()?.as_ref());
        let private = PrivateKeyDer::from_pem_slice(&private).ok()?;
        let mut server = ServerConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .ok()?
        .with_no_client_auth()
        .with_single_cert(chain, private)
        .ok()?;
        // Authenticate every new connection with a fresh scoped challenge.
        server.session_storage = Arc::new(NoServerSessionStorage {});
        server.send_tls13_tickets = 0;
        Some(Self {
            server: Arc::new(server),
            key,
            leaf,
        })
    }

    pub fn same_pair(&self, other: &Self) -> bool {
        self.key == other.key && self.leaf.as_ref() == other.leaf.as_ref()
    }
}
