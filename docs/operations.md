# Operate one 10Tickets server

## Configuration

The server uses a single local data directory with SQLite WAL, WAL sidecars
and immutable attachment blobs. Run **one** process per directory on local
storage, not NFS. Give only the service user access (0700). Assets must be
read-only to other users. Do not put data under web/dist, and do not serve
any parent of a data or backup directory as static files.

Defaults below are relative to the working directory. TOML is optional:
set `TEN_CONFIG` to the file path. Environment overrides win.

```toml
bind = "127.0.0.1:7310"
origin = "http://127.0.0.1:7310"
data = "data"
assets = "web/dist"
trusted_webhooks = []
```

| Variable | Meaning |
| --- | --- |
| TEN_BIND | Numeric listening address. Keep on loopback behind a local proxy. |
| TEN_ORIGIN | Exact browser-facing origin, including scheme and any non-default port. Defaults to HTTP plus bind address. |
| TEN_DATA | Writable directory containing the entire persistent installation. |
| TEN_ASSETS | Directory containing index.html and the matching WebAssembly bundle. |
| TEN_WEBHOOK_ALLOW_LOCAL | Comma-separated exact administrator-trusted local URLs, empty by default. Do not allow infrastructure endpoints. |
| TEN_SETUP_KEY | Optional random first-owner override, not a password. Prefer the private generated file. Remove the override after use. |

Do not log credentials or put them in shell history, version control, links
to the API or proxy access logs. Keep the setup key, recovery codes, invites,
token secrets and webhook signing keys private. When using offline, leave
outbound destinations unconfigured.

## HTTPS and live clients

For network access, terminate TLS in a trusted reverse proxy with a valid
certificate. Set `TEN_ORIGIN=https://tickets.example.org` (replace the host),
keep the backend bound to loopback and serve the app at the origin root.
Never expose the default plain-HTTP origin to the network. HTTPS enables
Secure cookies. Example inside an existing TLS-enabled nginx server:

```nginx
location / {
    proxy_pass http://127.0.0.1:7310;
    proxy_http_version 1.1;
    proxy_set_header Host $http_host;
    proxy_set_header Connection "";
    proxy_buffering off;
    proxy_request_buffering off;
    proxy_cache off;
    proxy_read_timeout 1h;
    client_max_body_size 16m;
}
```

Preserve Origin, Authorization, the MCP headers and Last-Event-ID. Do not
cache the API or compress/buffer SSE through an intermediate cache.
Test the browser's **Live** indicator, reconnect, a private project and MCP
from the actual client network before inviting colleagues. With a non-default
origin, health probes must also send the correct Host. GET /health checks
SQLite and returns version and schema. For deeper checks use
[diagnostics and export](accounts.md#portable-project-export-and-diagnostics).
JSON/Markdown export is **not** a complete backup.

## Back up and restore

Stop 10Tickets and every other writer first. Confirm the old process exited.
Keep the server stopped for the entire snapshot. `--stopped` is your explicit
confirmation, not an automatic service stop or a distributed lock. Choose
**new** destinations under an existing private directory outside the project.
The helper uses Python 3.11+ with SQLite FTS5; it copies committed pages via
SQLite's backup API, copies regular files, checks integrity and foreign keys,
verifies every referenced attachment against its recorded SHA-256 and size,
and records hashes for the full file inventory. It refuses links, devices
and existing targets.

```sh
umask 077
mkdir -p "$HOME/10tickets-backups"
backup="$HOME/10tickets-backups/$(date -u +%Y%m%dT%H%M%SZ)"
python3 scripts/snapshot.py backup --stopped ./data "$backup"
python3 scripts/snapshot.py restore --stopped "$backup" "$backup-restored"
```

Verify permissions, use a trusted backup and test recovery on an isolated host
before replacing the live service. A restored DB can contain pending webhook
deliveries, valid sessions, TOTP material and signing keys: isolate outbound
network access for drills. Encrypt and authenticate off-host backups; the
checksum manifest catches accidental corruption but is not an authenticity
signature. Recheck credentials and revoke any no longer appropriate.

For Compose, stop with `docker compose stop tickets`. Use
`docker compose cp tickets:/data/. "$private_copy"` into an empty private
host directory, then pass that directory instead of ./data above. For recovery
use a **new** empty volume or bind mount of the verified restored directory
owned by UID/GID 10001. Keep the original volume untouched. Never run two
servers over the same files. The actual restore test in scripts/smoke.py
uses the native binary and isolated test data.

## Upgrade or roll back

1. While the old installation is stopped, take the full backup above and retain
   its matching binary + web/dist (or local image ID), configuration and logs
   without secrets. Record the health schema and version.
2. Verify the candidate on a restored copy with appropriate network isolation.
   At startup, unapplied numbered migrations run transactionally. The server
   rejects a newer schema; there is no down-migration.
3. Start the new matched bundle against the chosen data path. Check /health,
   login, permissions, counts, one file download, a board and a live update
   before admitting more writes.
4. To roll back, stop the candidate, retain its data for reconciliation, restore
   the pre-upgrade backup to a **fresh** path, point TEN_DATA there and start
   the old matched bundle. A rollback to a backup omits later writes. Do not
   point an older binary at an upgraded database.

## Local container smoke test

On Linux with the local Docker daemon, from the project root:

```sh
mkdir -p target
docker --host unix:///var/run/docker.sock build --iidfile target/tentickets-image.id .
python3 scripts/container_smoke.py "$(cat target/tentickets-image.id)"
```

The script runs only the specified locally built image ID, no registry pull.
It uses temporary storage, an ephemeral loopback port, a non-root UID, a
read-only root filesystem and no added capabilities. It stops only its own
automatically removed test container. This is not an upgrade of a running
instance or a test of your proxy, firewall or backup rotation.
