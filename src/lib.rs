#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(not(unix))]
compile_error!("onprem-kit targets Linux servers (macOS works for development)");

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

mod args;
mod commands;
mod kit;
mod layout;
mod messages;
mod pack;
mod release;
mod systemd;
#[doc(hidden)]
pub mod tool;
mod update;

pub use kit::{Kit, Service};
pub use messages::{Msg, Translate};

pub(crate) type Result<T> = std::result::Result<T, Msg>;

pub(crate) fn io_error(path: &Path, error: &std::io::Error) -> Msg {
    Msg::Io {
        path: path.display().to_string(),
        detail: error.to_string(),
    }
}

/// Adds the path to a file error: `File::open(path).at(path)?`.
pub(crate) trait At<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T>;
}

impl<T> At<T> for std::io::Result<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T> {
        self.map_err(|e| io_error(path.as_ref(), &e))
    }
}

/// Runs a command to the end and returns its output; its error text becomes ours.
pub(crate) fn sh(command: &mut Command) -> Result<String> {
    // Its own group, so Ctrl+C or a closed terminal reaches only us; see hold_signals.
    let result = command.process_group(0).output();
    let problem = match result {
        Ok(out) if out.status.success() => {
            return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
        }
        Ok(out) => String::from_utf8_lossy(&out.stderr).trim().to_string(),
        Err(e) => e.to_string(),
    };
    Err(Msg::CommandFailed {
        command: format!("{command:?}"),
        detail: problem,
    })
}
