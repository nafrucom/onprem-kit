# onprem-kit

[Türkçe](README.tr.md)

Tauri packages and updates desktop apps. `onprem-kit` does it for programs your customers run on **their own Linux servers**.

```rust,no_run
use onprem_kit::Kit;

fn main() -> std::process::ExitCode {
    Kit::new("acme")
        .service("api", || Ok(()))                       // a Rust function that runs until stopped
        .command("web", ["./web-server", "--port", "80"]) // or a program written in any language
        .health("http://127.0.0.1:80/healthz")
        .updates("https://releases.example.com/acme", "PUBLIC KEY")
        .run()
}
```

Your customer gets:

```text
sudo ./acme-x86_64-linux install    # system user, folders, hardened systemd services, start on boot
sudo acme update                    # signed update; goes back by itself if it is not healthy
acme status
sudo acme uninstall                 # data and settings stay
```

- **Signed.** Only releases signed with your Ed25519 key are accepted, and never an older version.
- **Goes back by itself.** If the new version is not healthy, the old version returns **with its data**. What the
  failed version wrote is kept for inspection.
- **Survives interruption.** If power is lost during an update, the next `update` finishes or undoes it.
- **Works offline.** `--from /media/usb` installs and updates from a folder, with the same signature check.
- **Speaks your customer's language.** English and Turkish are built in, and you can add others.

> Early version: tested on Debian 12, no independent security review yet. The interface may still change.

## Releasing

```sh
cargo install --git https://github.com/nafrucom/onprem-kit
onprem-kit keygen acme.key          # once; prints the public key for .updates()
onprem-kit pack dist out --app acme --version 1.2.0 --key acme.key --arch x86_64
```

`dist` is the folder to ship. It must contain the `acme` program itself, plus anything else it needs. Upload everything
in `out` to the update address, the `.release` file last. Keep the key secret and backed up: without it you cannot
release updates.

## What a service gets

| | |
| --- | --- |
| `DATA_DIR` | `/var/lib/acme/data`, the only place it can write, and what a rollback restores |
| `CONFIG_DIR` | `/etc/acme`, readable but not writable |
| `RELEASE_DIR` | `/opt/acme/current`, the files you shipped |
| `/etc/acme/env` | optional `KEY=value` lines, added to the environment |

Migrations can run when a service starts, because the data was copied just before.

## Languages

The language comes from `--lang`, then the server's locale, then `.default_language()`. To add one, translate the
messages you want; the rest stay in English.

```rust
use onprem_kit::{Kit, Msg};

let kit = Kit::new("acme").language("de", |m| match m {
    Msg::Starting => Some("Dienste werden gestartet".into()),
    Msg::Updated { from, to } => Some(format!("Aktualisiert: {from} -> {to}")),
    _ => None,
});
```

## Limits

- Linux with systemd only. macOS is supported for development, Windows is not.
- A rollback restores `DATA_DIR`, **not an external database**. Keep those migrations backward compatible.
- Services are down while the data is copied, and the disk needs room for that copy.
- Changing the signing key means shipping a release with the new public key, signed with the old key.

## Development

```sh
cargo test
tests/e2e/run.sh    # real systemd in Docker
```

[How it works](docs/design.md) · MIT
