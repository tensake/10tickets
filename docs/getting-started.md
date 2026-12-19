# Set up 10Tickets

[10Tickets](../README.md) · [Linux release](#linux-release) · [Docker Compose](#docker-compose) · [Source](#build-from-source) · [First sign-in](#first-sign-in)

Choose one installation method. All three serve the web app, API and MCP
at **http://127.0.0.1:7310/** by default. Keep the service on loopback until
you have [configured HTTPS](operations.md#https-and-live-clients).

## Linux release

Download the archive matching `uname -m` (`x86_64` or `aarch64`) and
`SHA256SUMS` from [GitHub Releases](https://github.com/tensake/10tickets/releases/latest).
Use 64-bit Linux with glibc compatible with Ubuntu 24.04. Follow the
[checksum and extraction steps](release.md) and run `./tentickets` inside
the extracted directory. Continue to [first sign-in](#first-sign-in).

## Docker Compose

Copy [compose.yaml](https://github.com/tensake/10tickets/blob/main/compose.yaml)
to the host. The example pulls the release image from GitHub Container
Registry for Linux AMD64 or ARM64. For private package access, sign in
with a GitHub personal access token (classic) with `read:packages` and
access to this repository's package.

```sh
docker login ghcr.io -u YOUR_GITHUB_USERNAME
docker compose up -d
```

Compose binds to loopback and stores the database and attachments in the
`tickets-data` volume. Keep that volume when upgrading and set `TEN_IMAGE`
to the versioned image you want to run. `docker compose down` stops the app;
adding `-v` would delete the volume.

To build the image locally instead, run these commands from a checkout:

```sh
docker build -t tentickets:local .
TEN_IMAGE=tentickets:local docker compose up -d
```

## Build from source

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

For either native installation, stop the server with Ctrl+C and start it
again from the same directory to continue. To install elsewhere, copy
`tentickets` and its **matching** `web/dist` together. Set `TEN_ASSETS` and
`TEN_DATA` to separate absolute paths. The app can then run offline without
the source tree or toolchain.

## First sign-in

Keep the server running. From the directory where you started it, check
its health with `curl -fsS http://127.0.0.1:7310/health`. Read the setup
key in a private terminal. For native installations, use:

```sh
cat data/setup.key
```

For Compose, read the key inside the container instead:

```sh
docker compose exec tickets cat /data/setup.key
```

1. Open **http://127.0.0.1:7310/** on this computer. Use this exact origin,
   not an alias such as localhost.
2. Enter the setup key, username, a unique password of at least 12 characters,
   workspace name and first project name. Keep **TEN** or choose another key.
   Select **Create workspace**. Store the one-time recovery code offline.
   The automatically generated setup key is removed after bootstrap.

## Explore your workspace

1. Select your name at the bottom of the sidebar to open **Profile**.
   **Appearance** saves your theme, language (English, Russian or Japanese),
   density, snow preference and sidebar layout automatically. Snow appears
   December 14 through January 14 by default. Toggle **Snow** for a year-round
   choice or select **Use seasonal dates** to reset it. **Authentication** manages
   sessions, two-factor sign-in and personal tokens.
2. Public registration starts disabled. The first account can change it or
   issue one-use registration codes in **Settings → Users**. New accounts
   can create their own workspace. For access to a shared workspace use
   **Settings → Invites**. See [account access](accounts.md).
3. Open **Workspace** to create a project, invite a member or join a team.
   Use **Settings** beside a project to add its instructions.
   Switch between **Board** and **List** on **Tickets**. The browser remembers
   the view for each account. Select **All projects** in the project picker
   for a combined view of the projects you can access in this workspace.
4. **Home → My tickets** includes work you created, claimed or were assigned.
   Completed tickets stay available under **Tickets**.
   Use **Create** for a ticket. **Ideas → New idea** shares a suggestion with
   everyone in this workspace, even people without access to a private project.
5. Open the bell for mentions, replies and reactions across your projects.
   **Mark all as read** clears these alerts for your account.
   Use **Ctrl/Cmd+K** to search. The 10Tickets logo returns you to Home.
6. If you have no active personal tokens, **Connect Agent** beside Search
   copies an MCP setup prompt with a new read/write token. Paste it only
   into a trusted agent. For read-only access or setup without sharing a
   token in chat, see [MCP setup](mcp.md).

## Verify a source checkout

`bash scripts/verify.sh` runs formatting, strict Clippy, tests, release builds,
a new install and restore, isolated Chromium profiles and a 120-second
load test. In addition to build prerequisites, install rustfmt, Clippy,
Python with SQLite FTS5, Chromium and matching ChromeDriver. Run as an
unprivileged account with loopback access. For a short functional run use
`bash scripts/verify.sh --seconds 10 --idle 2`. This is not a substitute
for the sustained measurement.

See the [verification record](../PROGRESS.md) and [benchmark instructions](benchmark.md).
