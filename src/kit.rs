//! The public API: describing the product.

use std::error::Error;
use std::process::ExitCode;
use std::time::Duration;

use crate::args::Args;
use crate::messages::{Translate, Ui};

/// A service written in Rust: runs until it is stopped.
pub type Service = fn() -> std::result::Result<(), Box<dyn Error>>;

pub(crate) enum Run {
    Function(Service),
    Command(Vec<String>),
}

pub(crate) struct NamedService {
    pub name: String,
    pub run: Run,
}

pub(crate) struct Updates {
    pub url: String,
    pub public_key: String,
}

/// Describes the product; [`Kit::run`] turns it into the command line the customer uses.
pub struct Kit {
    pub(crate) app: String,
    pub(crate) services: Vec<NamedService>,
    pub(crate) health: Option<String>,
    pub(crate) health_timeout: Duration,
    pub(crate) updates: Option<Updates>,
    pub(crate) ui: Ui,
}

/// These names become paths, units and a system user.
fn check_name(name: &str) {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let valid = name.len() <= 30
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(allowed);
    assert!(
        valid,
        "{name:?}: use up to 30 lowercase letters, digits and '-', starting with a letter"
    );
}

impl Kit {
    /// `app` names the executable, its folders, its system user and its services.
    ///
    /// # Panics
    /// When the name has anything but lowercase ASCII letters, digits and `-`.
    pub fn new(app: &str) -> Self {
        check_name(app);
        Self {
            app: app.into(),
            services: Vec::new(),
            health: None,
            health_timeout: Duration::from_secs(90),
            updates: None,
            ui: Ui::new(),
        }
    }

    /// Adds a service written in Rust.
    ///
    /// # Panics
    /// When the name is not valid, see [`Kit::new`].
    pub fn service(self, name: &str, run: Service) -> Self {
        self.add(name, Run::Function(run))
    }

    /// Adds a service written in any language: a program in the release folder, or an absolute path.
    ///
    /// # Panics
    /// When the name is not valid, see [`Kit::new`], or the command is empty.
    pub fn command<const N: usize>(self, name: &str, command: [&str; N]) -> Self {
        assert!(N > 0, "{name}: the command is empty");
        self.add(name, Run::Command(command.map(String::from).into()))
    }

    fn add(mut self, name: &str, run: Run) -> Self {
        check_name(name);
        self.services.push(NamedService {
            name: name.into(),
            run,
        });
        self
    }

    /// An address that answers 2xx when the product works, e.g. `http://127.0.0.1:8080/healthz`.
    /// Without it, "healthy" only means that the services keep running.
    pub fn health(mut self, url: &str) -> Self {
        self.health = Some(url.into());
        self
    }

    /// How long a version may take to become healthy before the update goes back. 90 seconds unless set.
    pub fn health_timeout(mut self, timeout: Duration) -> Self {
        self.health_timeout = timeout;
        self
    }

    /// Where releases are published, and the public key printed by `onprem-kit keygen`.
    pub fn updates(mut self, url: &str, public_key: &str) -> Self {
        self.updates = Some(Updates {
            url: url.into(),
            public_key: public_key.into(),
        });
        self
    }

    /// Adds a language, or replaces a built-in one (`en`, `tr`).
    pub fn language(mut self, code: &str, translate: Translate) -> Self {
        self.ui.add(code, translate);
        self
    }

    /// The language used when the server's own is not available. English unless set.
    ///
    /// # Panics
    /// When the language is not built in and was not added before.
    pub fn default_language(mut self, code: &str) -> Self {
        assert!(
            self.ui.select(code).is_ok(),
            "{code}: add it with .language() first"
        );
        self
    }

    /// Runs the command given on the command line.
    pub fn run(mut self) -> ExitCode {
        self.ui.select_from_env(|k| std::env::var(k).ok());
        match self.dispatch(Args::from_env()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                self.ui.error(&e);
                ExitCode::FAILURE
            }
        }
    }
}
