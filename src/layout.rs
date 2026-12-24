//! Where things are on the server, and the file changes an update is made of.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::release::{make_dir, remove_dir};
use crate::{At, Result, io_error, sh};

pub(crate) struct Layout {
    pub app: String,
    pub opt: PathBuf,
    pub releases: PathBuf,
    pub current: PathBuf,
    pub pending: PathBuf,
    pub etc: PathBuf,
    pub state: PathBuf,
    pub data: PathBuf,
    pub snapshot: PathBuf,
    pub failed: PathBuf,
}

impl Layout {
    pub fn new(root: &Path, app: &str) -> Self {
        let opt = root.join("opt").join(app);
        let state = root.join("var/lib").join(app);
        Self {
            app: app.into(),
            releases: opt.join("releases"),
            current: opt.join("current"),
            pending: opt.join("pending"),
            etc: root.join("etc").join(app),
            data: state.join("data"),
            snapshot: state.join("snapshot"),
            failed: state.join("failed"),
            opt,
            state,
        }
    }

    /// The version `current` points to; `None` when nothing is installed.
    pub fn version(&self) -> Option<String> {
        let release = fs::read_link(&self.current).ok()?;
        let version = release.file_name()?.to_str()?;
        Some(version.into())
    }

    pub fn switch(&self, version: &str) -> Result<()> {
        let next = self.opt.join("current.new");
        remove_file(&next)?;
        symlink(Path::new("releases").join(version), &next).at(&next)?;
        // The release and the snapshot must be on disk before anything depends on them.
        sh(&mut Command::new("sync"))?;
        fs::rename(&next, &self.current).at(&self.current)
    }

    pub fn take_snapshot(&self) -> Result<()> {
        let partial = self.state.join("snapshot.partial");
        remove_dir(&partial)?;
        remove_dir(&self.snapshot)?;
        if self.data.exists() {
            sh(Command::new("cp").arg("-a").arg(&self.data).arg(&partial))?;
        } else {
            make_dir(&partial)?;
        }
        fs::rename(&partial, &self.snapshot).at(&self.snapshot)
    }

    /// Can be interrupted and repeated at any point: the failed data is moved aside, never deleted.
    pub fn restore_snapshot(&self) -> Result<bool> {
        if !self.snapshot.exists() {
            return Ok(false);
        }
        if self.data.exists() {
            remove_dir(&self.failed)?;
            fs::rename(&self.data, &self.failed).at(&self.data)?;
        }
        fs::rename(&self.snapshot, &self.data).at(&self.data)?;
        Ok(true)
    }

    pub fn drop_snapshot(&self) -> Result<()> {
        remove_dir(&self.state.join("snapshot.partial"))?;
        remove_dir(&self.snapshot)
    }

    pub fn set_pending(&self, pending: &Pending) -> Result<()> {
        // Replaced in one step: a half-written file would hide the interrupted update.
        let next = self.opt.join("pending.new");
        let mut file = File::create(&next).at(&next)?;
        let back = if pending.back { " back" } else { "" };
        write!(file, "{} {}{back}", pending.from, pending.to).at(&next)?;
        file.sync_all().at(&next)?;
        fs::rename(&next, &self.pending).at(&self.pending)?;
        // Makes the new name itself survive a power cut.
        let folder = File::open(&self.opt).at(&self.opt)?;
        folder.sync_all().at(&self.opt)
    }

    pub fn pending(&self) -> Option<Pending> {
        let text = fs::read_to_string(&self.pending).ok()?;
        let mut words = text.split(' ');
        Some(Pending {
            from: words.next()?.into(),
            to: words.next()?.into(),
            back: words.next().is_some(),
        })
    }

    /// Keeps only these two versions, so the disk does not fill up over the years.
    pub fn drop_old_releases(&self, keep: [&str; 2]) {
        let Ok(entries) = fs::read_dir(&self.releases) else {
            return;
        };
        for entry in entries.flatten() {
            let keep_it = keep.iter().any(|version| entry.file_name() == *version);
            if !keep_it {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// An update in progress, on disk so that it survives a power cut.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    pub from: String,
    pub to: String,
    /// The new version ran and was given up; from here the only way is back.
    pub back: bool,
}

pub(crate) fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(io_error(path, &e)),
        _ => Ok(()),
    }
}
