//! The `onprem-kit` developer command: keys and packages.

use std::env::consts::ARCH;
use std::path::Path;
use std::process::ExitCode;

use semver::Version;

use crate::Result;
use crate::args::Args;
use crate::messages::{Msg, Ui};
use crate::pack::{keygen, pack};

pub fn main() -> ExitCode {
    let mut ui = Ui::new();
    ui.select_from_env(|k| std::env::var(k).ok());
    match dispatch(&mut ui, Args::from_env()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            ui.error(&e);
            ExitCode::FAILURE
        }
    }
}

fn dispatch(ui: &mut Ui, mut args: Args) -> Result<()> {
    if let Some(l) = args.option("--lang")? {
        ui.select(&l)?;
    }
    match args.next().as_deref() {
        None | Some("help" | "--help" | "-h") => ui.say(&Msg::ToolHelp),
        Some("keygen") => {
            let file = args.required("<file>")?;
            args.done()?;
            let public = keygen(Path::new(&file))?;
            ui.say(&Msg::KeyCreated { file, public });
        }
        Some("pack") => {
            let app = args.required_option("--app")?;
            let version = args.required_option("--version")?;
            let key = args.required_option("--key")?;
            let arch = args.option("--arch")?.unwrap_or(ARCH.into());
            let folder = args.required("<folder>")?;
            let dir = args.required("<out>")?;
            args.done()?;

            let version = Version::parse(&version).map_err(|_| Msg::BadVersion(version))?;
            pack(
                Path::new(&folder),
                Path::new(&dir),
                &app,
                &version,
                &arch,
                Path::new(&key),
            )?;
            ui.say(&Msg::Packed {
                version: version.to_string(),
                dir,
            });
        }
        Some(other) => return Err(Msg::UnknownCommand(other.into())),
    }
    Ok(())
}
