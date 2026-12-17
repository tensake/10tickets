# 10Tickets

**Inbox → ticket → claim → handoff.** Keep one shared record of what a team
and its external agents agreed to do, without giving the tracker the
ability to run anything.

[Get started](#get-started) · [MCP setup](docs/mcp.md) · [Operations](docs/operations.md) · [Benchmarks](docs/benchmark.md) · [Releases](docs/release.md)

For example, Alex is handling sessions. Your team still needs GitHub sign-in
and password recovery, and wants to save 2FA for later. Paste that conversation
once, link Alex’s existing ticket, create two ready tickets and one idea. Two
agents can race to claim a task; only one gets the lease. Both teammates see
the result live.

| At your desk | In your harness |
| --- | --- |
| Capture the original text in any language. | Read project instructions and recent changes over MCP. |
| Work from the list, board or a ticket link. | Claim available work, renew a lease or report a blocker. |
| Follow threaded comments, mentions and live updates. | Link commits, record evidence and save a handoff. |
| Inspect history and restore earlier versions. | Resume from a cursor without creating duplicate tickets. |

A badge like **tensake [Codex]** identifies a person’s named token. It does
not prove that a process is running or that a report has been independently
verified.

The Rust server serves an Aikyatchi/Leptos WebAssembly client, JSON API,
live events and MCP from one origin. SQLite and attachments live in one
private directory. No model, agent runner, Node runtime or separate database
service. Nothing in a ticket, comment or webhook launches work here.

On Linux x86_64 the release server used **10.02 MB at warm idle** and
**32.32 MB at peak** during a [two-minute workload](docs/benchmark.md)
with 10,000 tickets, 50,000 comments, five users and five MCP clients.
These are process measurements, not a memory cap or a Raspberry Pi result.

## Get started

Use a [verified Linux release archive](docs/release.md) when available, build
from source below, or [run the Compose example](#or-use-docker-compose).
All paths serve one app at **http://127.0.0.1:7310/** by default. Keep the
service on loopback until you have configured HTTPS.

### Build from source

Use Linux, stable Rust via rustup, a C toolchain, Git, Bash, Python 3.11+
and a matching wasm-bindgen CLI. The initial build needs access to Cargo
registries, the pinned Aikyatchi revision and Rust toolchain downloads.
From the repository root:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked wasm-bindgen-cli --version 0.2.130
bash scripts/build.sh
./target/release/tentickets
```

Skip the install command if `wasm-bindgen --version` already reports 0.2.130.

### First sign-in

Keep the service terminal open. In a **private** second terminal, from the same
directory:

```sh
curl -fsS http://127.0.0.1:7310/health
cat data/setup.key
```

1. Open **http://127.0.0.1:7310/** on this computer. Use this exact origin,
   not an alias such as localhost.
2. Enter the setup key, username, a unique password of at least 12 characters,
   workspace name and first project name. Keep **TEN** or choose another key.
   Select **Create workspace**. Store the one-time recovery code offline.
   The automatically generated setup key is removed after bootstrap.
3. Open **Instructions & invites** to add instructions and create a private invite.
   Open **Inbox** to capture the original message, or **Create** for a ticket.
   Use **Ctrl/Cmd+K** to search. Open your profile to change language or theme
   and create a personal token if you use an external harness.

Use Ctrl+C to stop the server. Start it again from the same directory to
continue. For a native installation elsewhere, copy the binary and **matching**
web/dist together; set TEN_ASSETS and TEN_DATA to absolute, separate paths.
The app can then run offline. No source tree or toolchain is needed at runtime.

## Or use Docker Compose

```sh
docker compose up --build -d
docker compose exec tickets cat /data/setup.key
```

Use the same URL and first-owner steps. The example binds only to loopback
and uses a separate named volume. This is **not** the native installation's
database. Use `docker compose stop` to stop, or `docker compose start` to
resume it. Do not delete the volume when upgrading.

## Verify and operate

- [Operations: configuration, HTTPS, backup, restore, upgrades](docs/operations.md)
- [Accounts, roles, diagnostics, portable exports](docs/accounts.md)
- [Tickets, Inbox, workflows and claims](docs/tickets.md)
- [Documents, comments, search, files and webhooks](docs/collaboration.md)
- [Connect an external harness and run the MCP example](docs/mcp.md)
- [Measured footprint, load tests and ARM64 instructions](docs/benchmark.md)
- [Implementation record, limitations and next checks](PROGRESS.md)

`bash scripts/verify.sh` runs formatting, strict Clippy, tests, release builds,
a new install and restore, isolated Chromium profiles and a 120-second
load test. In addition to build prerequisites, install rustfmt, Clippy,
Python with SQLite FTS5, Chromium and matching ChromeDriver. Run as an
unprivileged account with loopback access. For a short functional run use
`bash scripts/verify.sh --seconds 10 --idle 2`. This is not a substitute
for the sustained measurement.

Self-hosted software. Licensed under [GNU GPL version 3 only](LICENSE)
(`GPL-3.0-only`).
