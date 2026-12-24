//! The product that `tests/e2e/run.sh` installs and updates. The release folder decides how it behaves:
//! `VERSION` is what it reports, `broken` makes it unhealthy after it has already changed the data.

use std::error::Error;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use onprem_kit::{Kit, Msg};

fn main() -> ExitCode {
    let kit = Kit::new("acme")
        .service("api", api)
        .command(
            "worker",
            [
                "/usr/bin/python3",
                "/opt/acme/current/worker.py",
                "100% $HOME",
            ],
        )
        .health("http://127.0.0.1:80/healthz")
        .health_timeout(std::time::Duration::from_secs(12))
        .updates(
            "https://localhost:8443",
            option_env!("ACME_PUBLIC_KEY").unwrap_or_default(),
        )
        .language("de", |m| match m {
            Msg::Starting => Some("Dienste werden gestartet".into()),
            _ => None,
        });
    // Version 2 drops a service that version 1 had.
    let kit = if option_env!("ACME_OLD").is_some() {
        kit.command("legacy", ["./legacy.sh"])
    } else {
        kit
    };
    kit.run()
}

fn api() -> Result<(), Box<dyn Error>> {
    let release = PathBuf::from(env::var("RELEASE_DIR")?);
    let version = fs::read_to_string(release.join("VERSION"))?;
    let broken = release.join("broken").exists();
    fs::write(PathBuf::from(env::var("DATA_DIR")?).join("db"), &version)?;
    for stream in TcpListener::bind("0.0.0.0:80")?.incoming() {
        let mut stream = stream?;
        let _ = stream.read(&mut [0; 1024]);
        let status = if broken { "500 Broken" } else { "200 OK" };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{version}",
            version.len()
        );
    }
    Ok(())
}
