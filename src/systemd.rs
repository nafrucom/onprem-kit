//! systemd units: writing them, starting and stopping, and judging whether they run steadily.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::kit::{Kit, NamedService, Run};
use crate::layout::{Layout, remove_file};
use crate::messages::Msg;
use crate::update::Host;
use crate::{At, Result, sh};

const UNITS: &str = "/etc/systemd/system";
/// Checks in a row, one second apart; RestartSec is 2, so a crash loop cannot hide between them.
const STEADY: u32 = 5;

/// Marks our units: a name prefix alone could match another app called `acme-shop`.
fn marker(app: &str) -> String {
    format!("# managed by onprem-kit for {app}\n")
}

/// systemd expands `%` and `$` and splits on spaces.
fn quote(arg: &str) -> String {
    let escaped = arg
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    format!("\"{escaped}\"")
}

/// The `ExecStart` line of a service.
fn exec_start(app: &str, service: &NamedService, current: &Path) -> String {
    let mut words = match &service.run {
        Run::Function(_) => vec![app.to_string(), "run".into(), service.name.clone()],
        Run::Command(command) => command.clone(),
    };
    // Relative programs live in the release; `join` leaves absolute ones as they are.
    let program = current.join(words[0].trim_start_matches("./"));
    words[0] = program.display().to_string();

    let quoted: Vec<String> = words.iter().map(|word| quote(word)).collect();
    quoted.join(" ")
}

pub(crate) fn unit(app: &str, service: &NamedService, current: &Path) -> String {
    let marker = marker(app);
    let name = &service.name;
    let exec = exec_start(app, service, current);
    let release = current.display();
    format!(
        "{marker}[Unit]
Description={app} {name}
After=network-online.target
Wants=network-online.target
# Keep trying for as long as it takes, e.g. until the database is up.
StartLimitIntervalSec=0

[Service]
User={app}
Group={app}
ExecStart={exec}
WorkingDirectory=/var/lib/{app}/data
StateDirectory={app}/data
StateDirectoryMode=0750
Environment=DATA_DIR=/var/lib/{app}/data CONFIG_DIR=/etc/{app} RELEASE_DIR={release}
EnvironmentFile=-/etc/{app}/env
Restart=always
RestartSec=2
TimeoutStopSec=45
LimitNOFILE=65536
UMask=0077

# Ports below 1024 work without root.
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
PrivateDevices=true
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectKernelLogs=true
ProtectControlGroups=true
ProtectClock=true
ProtectHostname=true
RestrictSUIDSGID=true
RestrictRealtime=true
RestrictNamespaces=true
LockPersonality=true
SystemCallArchitectures=native
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK

[Install]
WantedBy=multi-user.target
"
    )
}

/// Units on this machine that belong to `app`, whichever version wrote them.
pub(crate) fn installed_units(app: &str) -> Result<Vec<String>> {
    let marker = marker(app);
    let mut units = Vec::new();
    for entry in fs::read_dir(UNITS).at(UNITS)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(app) || !name.ends_with(".service") {
            continue;
        }
        let text = fs::read_to_string(entry.path()).unwrap_or_default();
        if text.starts_with(&marker) {
            units.push(name);
        }
    }
    units.sort();
    Ok(units)
}

fn systemctl(args: &[&str], units: &[String]) -> Result<String> {
    sh(Command::new("systemctl").args(args).args(units))
}

pub(crate) fn remove_units(units: &[String]) -> Result<()> {
    if units.is_empty() {
        return Ok(());
    }
    systemctl(&["disable", "--now", "--quiet"], units)?;
    for u in units {
        remove_file(&Path::new(UNITS).join(u))?;
    }
    systemctl(&["daemon-reload"], &[])?;
    Ok(())
}

pub(crate) fn state(unit: &str) -> Result<String> {
    let output = systemctl(&["show", "--property=ActiveState", "--value", unit], &[])?;
    Ok(output.trim().into())
}

impl Kit {
    fn unit_name(&self, service: &NamedService) -> String {
        format!("{}-{}.service", self.app, service.name)
    }

    fn unit_names(&self) -> Vec<String> {
        self.services.iter().map(|s| self.unit_name(s)).collect()
    }

    /// Makes the units match this version: adds, rewrites, and removes services it no longer has.
    pub(crate) fn write_units(&self, layout: &Layout) -> Result<()> {
        let names = self.unit_names();
        let mut dropped = installed_units(&self.app)?;
        dropped.retain(|unit| !names.contains(unit));
        remove_units(&dropped)?;

        for service in &self.services {
            let path = Path::new(UNITS).join(self.unit_name(service));
            fs::write(&path, unit(&self.app, service, &layout.current)).at(&path)?;
        }
        systemctl(&["daemon-reload"], &[])?;
        systemctl(&["enable", "--quiet"], &names)?;
        Ok(())
    }

    /// Waits until every service runs steadily and the health address answers 2xx.
    pub(crate) fn wait_healthy(&self) -> Result<()> {
        let until = Instant::now() + self.health_timeout;
        let mut steady = 0;
        loop {
            match self.check() {
                Ok(()) => steady += 1,
                Err(e) if Instant::now() >= until => return Err(e),
                Err(_) => steady = 0,
            }
            if steady == STEADY {
                return Ok(());
            }
            sleep(Duration::from_secs(1));
        }
    }

    fn check(&self) -> Result<()> {
        for unit in self.unit_names() {
            if state(&unit)? != "active" {
                return Err(Msg::ServiceDown(unit));
            }
        }
        let Some(url) = &self.health else {
            return Ok(());
        };
        // No proxy: the address is on this machine.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        agent.get(url).call().map_err(|e| Msg::HealthFailed {
            url: url.clone(),
            detail: e.to_string(),
        })?;
        Ok(())
    }
}

/// The real machine. Units and health belong to the version `current` points to, so that program does them.
pub(crate) struct Systemd<'a> {
    pub app: &'a str,
    pub language: &'a str,
    pub layout: &'a Layout,
}

impl Systemd<'_> {
    fn ask_current(&self, command: &str) -> Result<()> {
        let program = self.layout.current.join(self.app);
        // Progress goes straight to the terminal; only the error is captured.
        sh(Command::new(program)
            .args([command, "--lang", self.language])
            .stdout(std::process::Stdio::inherit()))?;
        Ok(())
    }
}

impl Host for Systemd<'_> {
    fn stop(&self) -> Result<()> {
        let units = installed_units(self.app)?;
        if !units.is_empty() {
            systemctl(&["stop"], &units)?;
        }
        Ok(())
    }
    fn units(&self) -> Result<()> {
        self.ask_current("_units")
    }
    fn start(&self) -> Result<()> {
        let units = installed_units(self.app)?;
        // Clears an earlier crash loop, which would otherwise block the start.
        systemctl(&["reset-failed"], &units)?;
        systemctl(&["restart"], &units)?;
        Ok(())
    }
    fn wait_healthy(&self) -> Result<()> {
        self.ask_current("_wait")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_run_from_the_release_and_are_escaped() {
        let exec = |run| {
            let service = NamedService {
                name: "web".into(),
                run,
            };
            exec_start("acme", &service, Path::new("/opt/acme/current"))
        };
        let command =
            |words: &[&str]| exec(Run::Command(words.iter().map(|w| w.to_string()).collect()));

        assert_eq!(
            command(&["./web", "--title", "100% \"$HOME\""]),
            r#""/opt/acme/current/web" "--title" "100%% \"$$HOME\"""#
        );
        assert_eq!(
            command(&["/usr/bin/node", "a.js"]),
            r#""/usr/bin/node" "a.js""#
        );
        assert_eq!(
            exec(Run::Function(|| Ok(()))),
            r#""/opt/acme/current/acme" "run" "web""#
        );
    }
}
