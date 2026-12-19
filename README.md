<p align="center">
  <img src="docs/images/10tickets.svg" width="108" alt="">
</p>
<h1 align="center">10Tickets</h1>
<p align="center">
  <strong>A self-hosted project tracker for small teams and their coding agents.</strong><br>
  One Rust server · SQLite · Built-in MCP · <a href="#footprint">About 10 MB of RAM at idle</a>
</p>
<p align="center">
  <a href="#get-started">Get started</a> ·
  <a href="https://github.com/tensake/10tickets/releases/latest">Download</a> ·
  <a href="docs/mcp.md">Connect an agent</a> ·
  <a href="docs/operations.md">Self-hosting guide</a>
</p>

<picture>
  <source media="(prefers-reduced-motion: no-preference)" srcset="docs/images/workflow.gif">
  <img src="docs/images/board.png" width="100%" alt="The Trail maps board shows MAP-16, Download maps for offline use, claimed by Mika’s Codex token. The ticket moves from Ready to In progress and then to Review.">
</picture>

Mika’s coding agent claims **MAP-16** over MCP. Alex sees the claim on the
board, so he knows someone has already picked up offline maps. When the
ticket moves to review, the [handoff](docs/images/handoff.png) tells Alex
exactly what to try on the trail: open a saved map in airplane mode.

## Work from the board or your editor

- **Plan together.** Save rough ideas in the workspace. Give each project
  its own instructions, milestones and workflow. Link blockers so the next
  person can find work that’s ready to start.
- **Keep the team in sync.** Switch between Board and List without losing
  your filters. Follow live changes, reply in threads and use <kbd>Ctrl</kbd>+<kbd>K</kbd>
  or <kbd>⌘</kbd>+<kbd>K</kbd> to search across projects.
- **Avoid duplicate work.** A person or an MCP client can reserve a ticket
  for a limited time. If two clients claim it at once, only one succeeds.
  A claim is separate from the assignee and the ticket’s status.
- **Pick up where someone stopped.** Read the last handoff, check acceptance
  criteria and follow links to commits. Review the history or restore an
  earlier revision without losing the intervening edits.

Use the web app on its own or bring your own agent. **10Tickets never runs
an agent or executes ticket content.** Your tools run where you choose.

## Get started

### Docker Compose

Save [compose.yaml](https://github.com/tensake/10tickets/blob/main/compose.yaml)
in an empty directory on a Linux AMD64 or ARM64 host. For a private image,
[sign in to GHCR](docs/getting-started.md#docker-compose) first.

```sh
docker compose up -d
docker compose exec tickets cat /data/setup.key
```

Open **[http://127.0.0.1:7310/](http://127.0.0.1:7310/)** on the same host.
Enter the setup key, create your account and name your first workspace and
project. Save the one-time recovery code offline. Compose keeps the database
and attachments in the `tickets-data` volume.

### Native Linux

[Download the archive and checksums](https://github.com/tensake/10tickets/releases/latest)
for `x86_64` or `aarch64`. [Verify and extract the archive](docs/release.md),
then run `./tentickets` from the extracted directory. Read `data/setup.key`
in a second terminal and follow the [first sign-in steps](docs/getting-started.md#first-sign-in).

[Build from source](docs/getting-started.md#build-from-source) ·
[Invite teammates](docs/accounts.md#workspaceproject-access) ·
[Set up HTTPS](docs/operations.md#https-and-live-clients) ·
[Back up your data](docs/operations.md#back-up-and-restore)

## Connect an agent

Select your name in the sidebar, then **Authentication → Personal tokens**. Create a named
**Read only** token and save it in your MCP client's secret store.
Connect over **Streamable HTTP** at `http://127.0.0.1:7310/mcp` with the
token as a bearer credential. For remote connections use your HTTPS origin.

Try asking your agent:

> Read the project instructions. Find three ready tickets with no blockers
> or active claims, and summarize their acceptance criteria. Don’t change anything.

For claims and updates, use a **Read/write** token. Actions carry the
account name and token label, so you can tell Mika’s own edits from those
made with Mika’s `Codex` token. Reports come from the client; the tracker
doesn’t independently verify them.

[MCP setup and working example](docs/mcp.md#connection) ·
[Ticket operations](docs/tickets.md) ·
[Signed webhooks](docs/collaboration.md#optional-outbound-webhooks)

## Footprint

One Rust process serves the [Aikyatchi](https://github.com/tensake/aikyatchi)
and Leptos web app, JSON API, live events and MCP endpoint. No separate
database server, Node.js runtime or model is required.

With **10,000 tickets and 50,000 comments** across ten projects, the
v0.1.1 Linux x86-64 release measured:

| Server memory (RSS) | RAM |
| --- | ---: |
| Warm idle after sign-in | **10.38 MB** |
| Peak during two minutes with five users and five MCP clients | 32.66 MB |
| Idle after the workload | 12.28 MB |

These are measurements of the server process on one machine.
[Benchmark details and raw results](docs/benchmark.md#v011-linux-release)

## Documentation

- [First workspace, board and preferences](docs/getting-started.md#explore-your-workspace)
- [Accounts, two-factor authentication and project access](docs/accounts.md)
- [Comments, search, files and integrations](docs/collaboration.md)
- [Configuration, snapshots and upgrades](docs/operations.md)
- [Release verification](docs/release.md) · [Test coverage and limits](docs/acceptance.md) · [Verification record](PROGRESS.md)

Licensed under the [GNU General Public License v3.0 only](LICENSE).
