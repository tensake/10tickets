# 10Tickets

**Idea → ticket → claim → handoff.** Keep one shared record of what a team
and its external agents agreed to do, without giving the tracker the
ability to run anything.

[Get started](#get-started) · [MCP setup](docs/mcp.md) · [Operations](docs/operations.md) · [Benchmarks](docs/benchmark.md) · [Releases](docs/release.md)

For example, Alex is handling sessions. Your team still needs GitHub sign-in
and password recovery, and wants to save 2FA for later. Create two ready tickets,
link them to Alex’s existing ticket and save 2FA in the workspace’s Ideas.
If two agents race to claim a task, only one gets the lease. Both teammates
see the result live.

| At your desk | In your harness |
| --- | --- |
| Share ideas with your workspace in any language. | Read project instructions and recent changes over MCP. |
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
3. Select your name at the bottom of the sidebar to open **Profile**.
   **Appearance** saves your theme, language (English, Russian or Japanese),
   density, snow preference and sidebar layout automatically. Snow appears
   December 14 through January 14 by default. Toggle **Snow** for a year-round
   choice or select **Use seasonal dates** to reset it. **Authentication** manages
   sessions, two-factor sign-in and personal tokens.
4. Public registration starts disabled. The first account can change it or
   issue one-use registration codes in **Settings → Users**. New accounts
   can create their own workspace. For access to a shared workspace use
   **Settings → Invites**. See [account access](docs/accounts.md).
5. Open **Workspace** to create a project, invite a member or join a team.
   Use **Settings** beside a project to add its instructions.
   Switch between **Board** and **List** on **Tickets**. The browser remembers
   the view for each account. Select **All projects** in the project picker
   for a combined view of the projects you can access in this workspace.
6. **Home → My tickets** includes work you created, claimed or were assigned.
   Completed tickets stay available under **Tickets**.
   Use **Create** for a ticket. **Ideas → New idea** shares a suggestion with
   everyone in this workspace, even people without access to a private project.
7. Open the bell for mentions, replies and reactions across your projects.
   **Mark all as read** clears these alerts for your account.
   Use **Ctrl/Cmd+K** to search. The 10Tickets logo returns you to Home.

Use Ctrl+C to stop the server. Start it again from the same directory to
continue. For a native installation elsewhere, copy the binary and **matching**
web/dist together; set TEN_ASSETS and TEN_DATA to absolute, separate paths.
The app can then run offline. No source tree or toolchain is needed at runtime.

## Or use Docker Compose

Copy [compose.yaml](compose.yaml) to the machine that will run 10Tickets.
The example pulls the release image from GitHub Container Registry for Linux
AMD64 or ARM64. Sign Docker in to `ghcr.io` with a GitHub personal access token
(classic) with `read:packages` and access to this repository's package.

```sh
docker login ghcr.io -u YOUR_GITHUB_USERNAME
docker compose up -d
docker compose exec tickets cat /data/setup.key
```

Open `http://127.0.0.1:7310` and follow the first-owner steps above. Compose
binds to loopback and stores the database and attachments in the
`tickets-data` volume. Keep that volume when upgrading, and set `TEN_IMAGE`
to the versioned image you want to run. To build from a checkout instead:

```sh
docker build -t tentickets:local .
TEN_IMAGE=tentickets:local docker compose up -d
```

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
