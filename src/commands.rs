//! What each command does: install, update, status, uninstall and run.

use std::cmp::Ordering;
use std::env::{consts::ARCH, current_exe};
use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use semver::Version;

use crate::args::Args;
use crate::kit::{Kit, Run};
use crate::layout::{Layout, remove_file};
use crate::messages::Msg;
use crate::release::{Manifest, Source, make_dir, target};
use crate::systemd::{Systemd, installed_units, remove_units, state};
use crate::update::{Host, apply, recover};
use crate::{At, Result, sh};

impl Kit {
    pub(crate) fn dispatch(&mut self, mut args: Args) -> Result<()> {
        if let Some(language) = args.option("--lang")? {
            self.ui.select(&language)?;
        }
        let from = args.option("--from")?;
        let command = args.next().unwrap_or("help".into());
        let service = match command.as_str() {
            "run" => args.required("run")?,
            _ => String::new(),
        };
        args.done()?;

        let layout = Layout::new(Path::new("/"), &self.app);
        match command.as_str() {
            "help" | "--help" | "-h" => self.help(),
            "run" => self.run_service(&service),
            "install" => self.install(&layout, from),
            "update" => self.update(&layout, from),
            "status" => self.status(&layout),
            "uninstall" => self.uninstall(&layout),
            // Called by other versions of this program during an update: never rename these.
            "_units" => self.write_units(&layout),
            "_wait" => {
                let seconds = self.health_timeout.as_secs();
                self.ui.say(&Msg::WaitingHealthy(seconds));
                self.wait_healthy()
            }
            _ => Err(Msg::UnknownCommand(command)),
        }
    }

    fn help(&self) -> Result<()> {
        let services: Vec<&str> = self.services.iter().map(|s| s.name.as_str()).collect();
        self.ui.say(&Msg::Help {
            app: self.app.clone(),
            services: services.join(", "),
        });
        Ok(())
    }

    fn run_service(&self, name: &str) -> Result<()> {
        let Some(service) = self.services.iter().find(|s| s.name == name) else {
            return Err(Msg::UnknownService(name.into()));
        };
        let result = match &service.run {
            Run::Function(function) => function().map_err(|e| e.to_string()),
            Run::Command(command) => run_command(command),
        };
        result.map_err(|detail| Msg::ServiceFailed {
            service: name.into(),
            detail,
        })
    }

    fn install(&self, layout: &Layout, from: Option<String>) -> Result<()> {
        let _lock = self.prepare(layout)?;
        if let Some(version) = layout.version() {
            // Also the way to try again after correcting the settings.
            self.ui.say(&Msg::AlreadyInstalled {
                app: self.app.clone(),
                version,
            });
        } else {
            let (source, manifest) = self.offered(from)?;
            self.download(layout, &source, &manifest)?;
            layout.switch(&manifest.version.to_string())?;
        }
        self.create_user(layout)?;
        self.link_command(layout)?;

        let host = self.systemd(layout);
        host.units()?;
        self.ui.say(&Msg::Starting);
        let config = layout.etc.join("env").display().to_string();
        if let Err(e) = host.start().and_then(|()| host.wait_healthy()) {
            self.ui.error(&e);
            return Err(Msg::InstalledUnhealthy {
                app: self.app.clone(),
                config,
            });
        }
        self.ui.say(&Msg::Installed {
            app: self.app.clone(),
            version: layout.version().unwrap_or_default(),
            config,
            data: layout.data.display().to_string(),
        });
        Ok(())
    }

    fn update(&self, layout: &Layout, from: Option<String>) -> Result<()> {
        let _lock = self.prepare(layout)?;
        let host = self.systemd(layout);
        recover(layout, &host, &self.ui)?;

        let current = self.installed_version(layout)?;
        let (source, manifest) = self.offered(from)?;
        let offered = manifest.version.to_string();
        match compare(&manifest.version, &current)? {
            Ordering::Equal => {
                self.ui.say(&Msg::UpToDate(current));
                Ok(())
            }
            Ordering::Less => Err(Msg::NotNewer { current, offered }),
            Ordering::Greater => {
                self.download(layout, &source, &manifest)?;
                apply(layout, &host, &self.ui, &current, &offered)
            }
        }
    }

    fn status(&self, layout: &Layout) -> Result<()> {
        self.ui.say(&Msg::Version(self.installed_version(layout)?));
        for service in installed_units(&self.app)? {
            let state = state(&service)?;
            self.ui.say(&Msg::ServiceState { service, state });
        }
        Ok(())
    }

    fn uninstall(&self, layout: &Layout) -> Result<()> {
        let _lock = self.prepare(layout)?;
        remove_units(&installed_units(&self.app)?)?;
        self.unlink_command(layout)?;
        fs::remove_dir_all(&layout.opt).at(&layout.opt)?;
        self.ui.say(&Msg::Uninstalled {
            app: self.app.clone(),
            kept: format!("{}, {}", layout.state.display(), layout.etc.display()),
        });
        Ok(())
    }

    /// Checks the machine and takes the lock that keeps two installs or updates apart.
    fn prepare(&self, layout: &Layout) -> Result<File> {
        if !cfg!(target_os = "linux") {
            return Err(Msg::NeedLinux);
        }
        let user_id = sh(Command::new("id").arg("-u"))?;
        if user_id.trim() != "0" {
            return Err(Msg::NeedRoot);
        }
        if !Path::new("/run/systemd/system").exists() {
            return Err(Msg::NeedSystemd);
        }
        let path = Path::new("/run").join(format!("{}.lock", self.app));
        let lock = File::create(&path).at(&path)?;
        lock.try_lock().map_err(|_| Msg::Busy)?;
        make_dir(&layout.releases)?;
        make_dir(&layout.opt)?;
        Ok(lock)
    }

    /// The release on offer, checked but not downloaded.
    fn offered(&self, from: Option<String>) -> Result<(Source, Manifest)> {
        let updates = self.updates.as_ref().ok_or(Msg::NoUpdateSource)?;
        let source = Source::parse(from.as_ref().unwrap_or(&updates.url))?;
        let manifest = source.manifest(&self.app, &target(ARCH), &updates.public_key)?;
        Ok((source, manifest))
    }

    fn download(&self, layout: &Layout, source: &Source, manifest: &Manifest) -> Result<()> {
        self.ui.say(&Msg::Downloading(manifest.version.to_string()));
        source.fetch(manifest, &layout.releases)
    }

    fn installed_version(&self, layout: &Layout) -> Result<String> {
        layout
            .version()
            .ok_or_else(|| Msg::NotInstalled(self.app.clone()))
    }

    /// The services run as this user: no password, no shell, no home.
    fn create_user(&self, layout: &Layout) -> Result<()> {
        if sh(Command::new("id").args(["-u", &self.app])).is_err() {
            sh(Command::new("useradd").args([
                "--system",
                "--no-create-home",
                "--user-group",
                "--shell",
                "/usr/sbin/nologin",
                &self.app,
            ]))?;
        }
        make_dir(&layout.state)?;
        // Settings may hold secrets: root writes, the services read, nobody else looks.
        sh(Command::new("install")
            .args(["-d", "-m", "750", "-o", "root", "-g", &self.app])
            .arg(&layout.etc))?;
        Ok(())
    }

    /// Puts the program on the PATH. Fails when another program already has the name.
    fn link_command(&self, layout: &Layout) -> Result<()> {
        self.unlink_command(layout)?;
        let link = Path::new("/usr/local/bin").join(&self.app);
        symlink(layout.current.join(&self.app), &link).at(&link)
    }

    /// Removes the link only when it is ours.
    fn unlink_command(&self, layout: &Layout) -> Result<()> {
        let link = Path::new("/usr/local/bin").join(&self.app);
        match fs::read_link(&link) {
            Ok(program) if program == layout.current.join(&self.app) => remove_file(&link),
            _ => Ok(()),
        }
    }

    fn systemd<'a>(&'a self, layout: &'a Layout) -> Systemd<'a> {
        Systemd {
            app: &self.app,
            language: self.ui.code(),
            layout,
        }
    }
}

/// Runs a service command in the foreground, the way systemd would find it.
fn run_command(command: &[String]) -> std::result::Result<(), String> {
    let program = current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| e.to_string())?;
    let release = program.parent().unwrap_or(Path::new("/"));
    let status = Command::new(release.join(&command[0]))
        .args(&command[1..])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(status.to_string())
    }
}

fn compare(offered: &Version, current: &str) -> Result<Ordering> {
    let current = Version::parse(current).map_err(|_| Msg::BadVersion(current.into()))?;
    Ok(offered.cmp_precedence(&current))
}
