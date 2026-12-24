# Design

**Goal.** Turn a program into a product a customer installs on their own Linux server, and that updates itself
safely. Version 1 covers install, signed update and automatic rollback.

**Multi-language, both ways.** Every line the customer reads goes through `Msg` (English and Turkish built in,
others via `Kit::language`). A service is either a Rust function or any executable in the release.

**Not in v1.** Windows, non-systemd Linux, TLS/nginx, licensing, external database backup, staged rollouts.

## Approaches considered

| Approach | Trade-off |
| --- | --- |
| Library inside the app (chosen) | One binary for the customer; needs a small Rust `main`, even for a Node or Go product |
| Separate agent plus a config file | No Rust needed, but a second thing to install, update and trust |
| deb/rpm packages | Familiar to admins, but no health-checked rollback and one format per distribution |

## Layout on the server

    /opt/acme/releases/1.2.0/      unpacked release, root-owned
    /opt/acme/current              symlink; switching versions is one atomic rename
    /opt/acme/pending              exists only while an update is in progress: "<from> <to> [back]"
    /etc/acme/env                  optional settings, passed to every service
    /var/lib/acme/data             the only directory services can write to
    /var/lib/acme/snapshot         copy of data, only while an update is in progress
    /var/lib/acme/failed           data the failed version left behind, kept for inspection

## Update

1. Download the release file, check its signature, app, architecture and version order, then the archive's SHA-256.
2. Write `pending`, stop services, snapshot data, switch `current`.
3. The **new** binary writes the systemd units and runs the health check, because services and the health URL
   can change between versions. Hence the internal commands `_units` and `_wait`: they must never be renamed.
4. Healthy: drop the snapshot. Otherwise: stop, restore data, switch back, start the old version.

A closed terminal or Ctrl+C does not interrupt these steps. A rollback marks `pending` with `back` before it touches
anything, so the failed version is never started again.

If power is lost, `pending` survives. The next `update` keeps the new version if it is healthy and rolls back if not.

## Trust

The Ed25519 signature is the trust anchor, so a USB stick is as safe a source as HTTPS. Downgrades are refused.
A compromised server can withhold updates, but cannot forge or replay older ones.
