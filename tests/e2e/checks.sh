# Runs inside the container, see run.sh.
set -euo pipefail
export LANG=C.UTF-8
arch=$(uname -m)
ok() { echo "ok   $*"; }
fail() { echo "FAIL $*"; journalctl -u 'acme-*' --no-pager | tail -20; exit 1; }
is() { [ "$2" = "$3" ] && ok "$1" || fail "$1: '$2' is not '$3'"; }
has() { grep -qF -- "$3" <<<"$2" && ok "$1" || fail "$1: no '$3' in: $2"; }
# release <version> <binary> [broken]
release() {
  rm -rf /in; mkdir /in; cp "$2" /in/acme; printf %s "$1" > /in/VERSION
  printf 'import sys,time\nprint(sys.argv[1], flush=True)\ntime.sleep(1e6)\n' > /in/worker.py
  printf '#!/bin/sh\nexec sleep infinity\n' > /in/legacy.sh; chmod +x /in/legacy.sh
  [ -z "${3:-}" ] || touch /in/broken
  onprem-kit pack /in /srv --app acme --version "$1" --key /sign.key >/dev/null
}
served() { curl -fsS http://127.0.0.1/ 2>&1 || true; }
installed() { basename "$(readlink /opt/acme/current)"; }
db() { cat /var/lib/acme/data/db; }

lifecycle() {
release 1.0.0 /acme-old
out=$(su nobody -s /bin/sh -c "/srv/acme-$arch-linux install --from /srv" 2>&1 || true); has "needs root" "$out" "sudo"
# A strict umask on the server must not lock the services out.
out=$(umask 077; "/srv/acme-$arch-linux" install --from /srv --lang tr 2>&1) || fail "install: $out"
has "installs, speaking Turkish" "$out" "acme 1.0.0 kuruldu"
is "serves version 1" "$(served)" 1.0.0
is "runs as its own user" "$(ps -o user= -p "$(systemctl show -p MainPID --value acme-api)")" acme
has "any-language service gets its argument untouched" "$(journalctl -u acme-worker -o cat)" '100% $HOME'
is "settings are private" "$(stat -c '%a %U %G' /etc/acme)" "750 root acme"
is "starts at boot" "$(systemctl is-enabled acme-api)" enabled
has "status lists services" "$(acme status)" "acme-legacy.service: active"
out=$(acme update --from /srv); has "same version is a no-op" "$out" "1.0.0 is the latest version"

# HTTPS, with a certificate authority only this server knows.
openssl req -x509 -newkey rsa:2048 -nodes -keyout /ca.key -out /usr/local/share/ca-certificates/e2e.crt -days 2 -subj /CN=e2e-ca 2>/dev/null
openssl req -newkey rsa:2048 -nodes -keyout /tls.key -out /tls.csr -subj /CN=localhost 2>/dev/null
openssl x509 -req -in /tls.csr -CA /usr/local/share/ca-certificates/e2e.crt -CAkey /ca.key -CAcreateserial -out /tls.crt -days 2 \
  -extfile <(echo subjectAltName=DNS:localhost) 2>/dev/null
update-ca-certificates >/dev/null 2>&1
cat > /https.py <<'P'
import http.server, ssl, functools
h = functools.partial(http.server.SimpleHTTPRequestHandler, directory="/srv")
s = http.server.ThreadingHTTPServer(("127.0.0.1", 8443), h)
c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain("/tls.crt", "/tls.key")
s.socket = c.wrap_socket(s.socket, server_side=True); s.serve_forever()
P
python3 /https.py >/dev/null 2>&1 & 
sleep 1
release 2.0.0 /acme-new
out=$(acme update --lang de 2>&1) || fail "update: $out"
has "updates over https" "$out" "Updated: 1.0.0 -> 2.0.0"
has "a language added by the product is used" "$out" "Dienste werden gestartet"
is "serves version 2" "$(served)" 2.0.0
[ ! -e /etc/systemd/system/acme-legacy.service ] && ok "a dropped service is removed" || fail "legacy unit left"

release 3.0.0 /acme-new broken
out=$(acme update 2>&1) && fail "a broken version was accepted" || true
has "a broken version goes back" "$out" "2.0.0 is running again"
is "old version serves" "$(served)" 2.0.0
is "old data is back" "$(db)" 2.0.0
is "failed data is kept" "$(cat /var/lib/acme/failed/db)" 3.0.0
[ ! -e /opt/acme/pending ] && [ ! -e /var/lib/acme/snapshot ] && ok "nothing left half way" || fail "leftovers"

# An old, correctly signed release must not be accepted again.
mkdir /re; cp /acme-old /re/acme; onprem-kit pack /re /old2 --app acme --version 1.5.0 --key /sign.key >/dev/null
out=$(acme update --from /old2 2>&1 || true); has "downgrades are refused" "$out" "refused"

mkdir -p /etc/systemd/system; printf '[Service]\nExecStart=/bin/true\n' > /etc/systemd/system/acme-shop.service
out=$(acme uninstall); has "uninstalls" "$out" "acme was removed"
[ -e /var/lib/acme/data/db ] && [ ! -e /opt/acme ] && ! systemctl cat acme-api >/dev/null 2>&1 && ok "data stays, program goes" || fail "uninstall"
[ -e /etc/systemd/system/acme-shop.service ] && ok "another product's unit is untouched" || fail "removed a foreign unit"
}

interrupted() {
release 1.0.0 /acme-old
"/srv/acme-$arch-linux" install --from /srv >/dev/null
is "the folder above the data belongs to root" "$(stat -c %U /var/lib/acme)" root

# Killed in the middle of a healthy update, then run again.
release 4.0.0 /acme-new
acme update --from /srv >/dev/null 2>&1 & pid=$!
for _ in $(seq 100); do [ "$(installed)" = 4.0.0 ] && break; sleep 0.1; done
out=$(acme update --from /srv 2>&1 || true); has "two updates cannot run together" "$out" "another install or update"
kill -9 "$pid"; wait "$pid" 2>/dev/null || true
[ -e /opt/acme/pending ] && ok "interruption is remembered" || fail "no pending file"
out=$(acme update --from /srv 2>&1) || fail "recovery: $out"
has "an interrupted update is finished" "$out" "Updated: 1.0.0 -> 4.0.0"
is "serves version 4" "$(served)" 4.0.0


# The SSH connection drops: hang-up signal, and a terminal that can no longer be written to.
release 5.0.0 /acme-new
setsid acme update --from /srv >/dev/full 2>&1 & pid=$!
for _ in $(seq 200); do [ -e /opt/acme/pending ] && break; sleep 0.05; done
kill -HUP -- "-$pid"; wait "$pid" || true
is "a dropped connection does not stop the update" "$(installed)" 5.0.0
[ ! -e /opt/acme/pending ] && ok "and it is completed" || fail "left half way"
is "serves version 5" "$(served)" 5.0.0
}

"$1"
echo "all $1 checks passed"
