//! The developer's side: signing keys and building releases.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signer, SigningKey};
use flate2::Compression;
use flate2::write::GzEncoder;
use semver::Version;

use crate::messages::Msg;
use crate::release::{
    Manifest, decode_key, manifest_name, signed_message, size_and_sha256, target,
};
use crate::{At, Result, io_error};

/// Creates a signing key readable only by its owner; never overwrites one. Returns the public key.
pub(crate) fn keygen(path: &Path) -> Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).map_err(|e| Msg::Io {
        path: path.display().to_string(),
        detail: e.to_string(),
    })?;
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .at(path)?;
    writeln!(file, "{}", B64.encode(seed)).at(path)?;
    Ok(B64.encode(SigningKey::from_bytes(&seed).verifying_key().to_bytes()))
}

fn read_key(path: &Path) -> Result<SigningKey> {
    let text = fs::read_to_string(path).at(path)?;
    let seed = decode_key(&text).ok_or(Msg::BadSecretKey)?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Writes the archive, the signed release file and a copy of the program for first installs into `out`.
pub(crate) fn pack(
    folder: &Path,
    out: &Path,
    app: &str,
    version: &Version,
    arch: &str,
    key: &Path,
) -> Result<()> {
    let key = read_key(key)?;
    let program = folder.join(app);
    if !program.is_file() {
        return Err(Msg::MissingExecutable(app.into()));
    }
    let target = target(arch);
    fs::create_dir_all(out).at(out)?;

    let archive = format!("{app}-{version}-{target}.tar.gz");
    let path = out.join(&archive);
    // create_new: a published version never changes.
    let file = File::create_new(&path).at(&path)?;
    if let Err(e) = write_archive(file, folder) {
        let _ = fs::remove_file(&path);
        return Err(io_error(folder, &e));
    }

    let (size, sha256) = size_and_sha256(&path)?;
    let manifest = Manifest {
        app: app.into(),
        version: version.clone(),
        target: target.clone(),
        archive,
        size,
        sha256,
    };
    let bootstrap = out.join(format!("{app}-{target}"));
    fs::copy(&program, &bootstrap).at(&bootstrap)?;
    // Last, so a folder that is served directly never announces an archive that is not there yet.
    let name = out.join(manifest_name(app, &target));
    let tmp = name.with_extension("tmp");
    fs::write(&tmp, seal(&manifest, &key)).at(&tmp)?;
    fs::rename(&tmp, &name).at(&name)
}

fn write_archive(file: File, folder: &Path) -> io::Result<()> {
    let gzip = GzEncoder::new(file, Compression::default());
    let mut tar = tar::Builder::new(gzip);
    // Same input, same archive; also makes every file readable by the services.
    tar.mode(tar::HeaderMode::Deterministic);
    tar.append_dir_all("", folder)?;
    let gzip = tar.into_inner()?;
    let file = gzip.finish()?;
    file.sync_all()
}

/// The counterpart of `release::unseal`.
fn seal(manifest: &Manifest, key: &SigningKey) -> Vec<u8> {
    let json = serde_json::to_vec(manifest).expect("a manifest is plain data");
    let signature = key.sign(&signed_message(&json));
    let signature = B64.encode(signature.to_bytes());
    [signature.as_bytes(), b"\n", &json].concat()
}
