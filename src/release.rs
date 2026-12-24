//! The customer's side: checking, downloading and unpacking releases.
//!
//! A release is two files: `<app>-<arch>-linux.release` (signature line + JSON manifest, replaced on every
//! publish) and the immutable archive it names.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signature, VerifyingKey};
use flate2::read::GzDecoder;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::messages::Msg;
use crate::{At, Result, io_error};

/// Keeps a signature made by this key for something else from passing as a release.
const CONTEXT: &[u8] = b"onprem-kit release v1\n";
const MAX_MANIFEST: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub app: String,
    pub version: Version,
    pub target: String,
    pub archive: String,
    pub size: u64,
    pub sha256: String,
}

pub(crate) fn target(arch: &str) -> String {
    format!("{arch}-linux")
}

pub(crate) fn manifest_name(app: &str, target: &str) -> String {
    format!("{app}-{target}.release")
}

/// What is signed: the manifest text behind a fixed prefix.
pub(crate) fn signed_message(json: &[u8]) -> Vec<u8> {
    [CONTEXT, json].concat()
}

/// Keys of both kinds are 32 bytes, written as base64.
pub(crate) fn decode_key(text: &str) -> Option<[u8; 32]> {
    let bytes = B64.decode(text.trim()).ok()?;
    bytes.try_into().ok()
}

/// Checks the signature and reads the manifest behind it. Nothing is parsed before the check.
fn unseal(bytes: &[u8], public_key: &str) -> Result<Manifest> {
    let key = decode_key(public_key).ok_or(Msg::BadPublicKey)?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| Msg::BadPublicKey)?;

    let line_end = bytes
        .iter()
        .position(|b| *b == b'\n')
        .ok_or(Msg::BadSignature)?;
    let signature = &bytes[..line_end];
    let json = &bytes[line_end + 1..];

    let signature = B64.decode(signature).map_err(|_| Msg::BadSignature)?;
    let signature = Signature::from_slice(&signature).map_err(|_| Msg::BadSignature)?;
    key.verify_strict(&signed_message(json), &signature)
        .map_err(|_| Msg::BadSignature)?;

    serde_json::from_slice(json).map_err(|e| Msg::BadRelease(e.to_string()))
}

/// Where releases come from. Both are equally trusted: the signature decides.
pub(crate) enum Source {
    Https(String),
    Folder(PathBuf),
}

impl Source {
    pub fn parse(from: &str) -> Result<Self> {
        if from.starts_with("https://") {
            Ok(Self::Https(from.trim_end_matches('/').into()))
        } else if from.contains("://") {
            Err(Msg::HttpsOnly(from.into()))
        } else {
            Ok(Self::Folder(from.into()))
        }
    }

    fn open(&self, name: &str) -> Result<Box<dyn Read>> {
        match self {
            Self::Folder(folder) => {
                let path = folder.join(name);
                let file = File::open(&path).at(&path)?;
                Ok(Box::new(file))
            }
            Self::Https(base) => download(format!("{base}/{name}")),
        }
    }

    pub fn manifest(&self, app: &str, target: &str, public_key: &str) -> Result<Manifest> {
        let name = manifest_name(app, target);
        let mut bytes = Vec::new();
        self.open(&name)?
            .take(MAX_MANIFEST)
            .read_to_end(&mut bytes)
            .at(&name)?;
        let manifest = unseal(&bytes, public_key)?;
        if manifest.app != app {
            return Err(Msg::WrongApp {
                expected: app.into(),
                found: manifest.app,
            });
        }
        if manifest.target != target {
            return Err(Msg::WrongTarget {
                expected: target.into(),
                found: manifest.target,
            });
        }
        Ok(manifest)
    }

    /// Downloads, verifies and unpacks into `releases/<version>`, which appears only when complete.
    pub fn fetch(&self, manifest: &Manifest, releases: &Path) -> Result<()> {
        let archive = releases.join(".download");
        let staging = releases.join(".staging");
        let release = releases.join(manifest.version.to_string());

        let result = self
            .save_archive(manifest, &archive)
            .and_then(|()| unpack(&archive, &staging, &manifest.app))
            .and_then(|()| replace_dir(&staging, &release));

        // Whatever happened, no temporary files stay behind.
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(&staging);
        result
    }

    fn save_archive(&self, manifest: &Manifest, archive: &Path) -> Result<()> {
        // One byte more than signed is enough to notice a longer file without filling the disk.
        let limit = manifest.size.saturating_add(1);
        let mut from = self.open(&manifest.archive)?.take(limit);
        let mut file = File::create(archive).at(archive)?;
        io::copy(&mut from, &mut file).at(archive)?;

        let (size, sha256) = size_and_sha256(archive)?;
        if size != manifest.size || sha256 != manifest.sha256 {
            return Err(Msg::BadChecksum(manifest.archive.clone()));
        }
        Ok(())
    }
}

fn download(url: String) -> Result<Box<dyn Read>> {
    let system_certificates = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(system_certificates)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    match agent.get(&url).call() {
        Ok(response) => Ok(Box::new(response.into_body().into_reader())),
        Err(e) => Err(Msg::DownloadFailed {
            url,
            detail: e.to_string(),
        }),
    }
}

fn unpack(archive: &Path, staging: &Path, app: &str) -> Result<()> {
    remove_dir(staging)?;
    make_dir(staging)?;
    let file = File::open(archive).at(archive)?;
    let mut tar = tar::Archive::new(GzDecoder::new(file));
    tar.unpack(staging).at(staging)?;
    if !staging.join(app).is_file() {
        return Err(Msg::MissingExecutable(app.into()));
    }
    Ok(())
}

fn replace_dir(from: &Path, to: &Path) -> Result<()> {
    remove_dir(to)?;
    fs::rename(from, to).at(to)
}

/// World-readable whatever root's umask is: services run as another user.
pub(crate) fn make_dir(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(path).at(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).at(path)
}

pub(crate) fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io_error(path, &e)),
        _ => Ok(()),
    }
}

pub(crate) fn size_and_sha256(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path).at(path)?;
    let mut hasher = Sha256::new();
    let size = io::copy(&mut file, &mut hasher).at(path)?;
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((size, hex))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{keygen, pack};
    use std::os::unix::fs::PermissionsExt;

    struct Fixture {
        dir: tempfile::TempDir,
        public: String,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let public = keygen(&dir.path().join("k")).unwrap();
            let f = Self { dir, public };
            fs::create_dir_all(f.path("in/web")).unwrap();
            fs::create_dir(f.path("releases")).unwrap();
            fs::write(f.path("in/acme"), "#!/bin/sh\n").unwrap();
            fs::set_permissions(f.path("in/acme"), fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(f.path("in/web/index.html"), "hi").unwrap();
            pack(
                &f.path("in"),
                &f.path("out"),
                "acme",
                &Version::new(1, 0, 0),
                "x86_64",
                &f.path("k"),
            )
            .unwrap();
            f
        }
        fn path(&self, p: &str) -> PathBuf {
            self.dir.path().join(p)
        }
        fn source(&self) -> Source {
            Source::Folder(self.path("out"))
        }
        fn manifest(&self) -> Result<Manifest> {
            self.source().manifest("acme", "x86_64-linux", &self.public)
        }
    }

    #[test]
    fn a_packed_release_unpacks_readable_by_services() {
        let f = Fixture::new();
        let m = f.manifest().unwrap();
        f.source().fetch(&m, &f.path("releases")).unwrap();
        assert_eq!(
            fs::read_to_string(f.path("releases/1.0.0/web/index.html")).unwrap(),
            "hi"
        );
        let mode = |p: &str| fs::metadata(f.path(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (
                mode("releases/1.0.0"),
                mode("releases/1.0.0/acme"),
                mode("k")
            ),
            (0o755, 0o755, 0o600)
        );
        assert_eq!(
            fs::read_dir(f.path("releases")).unwrap().count(),
            1,
            "no leftovers"
        );
    }

    #[test]
    fn a_changed_or_foreign_release_file_is_refused() {
        let f = Fixture::new();
        let other = keygen(&f.path("other")).unwrap();
        assert_eq!(
            f.source().manifest("acme", "x86_64-linux", &other),
            Err(Msg::BadSignature)
        );

        let file = f.path("out/acme-x86_64-linux.release");
        let text = fs::read_to_string(&file).unwrap().replace("1.0.0", "9.0.0");
        fs::write(&file, text).unwrap();
        assert_eq!(f.manifest(), Err(Msg::BadSignature));
        fs::write(&file, "").unwrap();
        assert_eq!(f.manifest(), Err(Msg::BadSignature));
    }

    #[test]
    fn a_release_of_another_app_or_architecture_is_refused() {
        let f = Fixture::new();
        fs::copy(
            f.path("out/acme-x86_64-linux.release"),
            f.path("out/shop-x86_64-linux.release"),
        )
        .unwrap();
        fs::copy(
            f.path("out/acme-x86_64-linux.release"),
            f.path("out/acme-aarch64-linux.release"),
        )
        .unwrap();
        let wrong = f.source().manifest("shop", "x86_64-linux", &f.public);
        assert!(matches!(wrong, Err(Msg::WrongApp { .. })));
        let wrong = f.source().manifest("acme", "aarch64-linux", &f.public);
        assert!(matches!(wrong, Err(Msg::WrongTarget { .. })));
    }

    #[test]
    fn a_damaged_archive_leaves_nothing_behind() {
        let f = Fixture::new();
        let m = f.manifest().unwrap();
        for damage in [b"x".as_slice(), b""] {
            let mut bytes = fs::read(f.path("out").join(&m.archive)).unwrap();
            if damage.is_empty() {
                bytes.truncate(20)
            } else {
                bytes.extend(damage)
            }
            fs::write(f.path("out").join(&m.archive), bytes).unwrap();
            assert!(matches!(
                f.source().fetch(&m, &f.path("releases")),
                Err(Msg::BadChecksum(_))
            ));
            assert_eq!(fs::read_dir(f.path("releases")).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_version_is_packed_once_and_a_key_is_never_overwritten() {
        let f = Fixture::new();
        let again = pack(
            &f.path("in"),
            &f.path("out"),
            "acme",
            &Version::new(1, 0, 0),
            "x86_64",
            &f.path("k"),
        );
        assert!(matches!(again, Err(Msg::Io { .. })));
        assert!(keygen(&f.path("k")).is_err());
        assert!(f.manifest().is_ok());
    }

    #[test]
    fn plain_http_is_refused() {
        assert!(matches!(
            Source::parse("http://example.com"),
            Err(Msg::HttpsOnly(_))
        ));
    }
}
