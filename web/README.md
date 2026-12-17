# 10Tickets web client

Run `bash web/build.sh` at the repository root. It builds the Leptos CSR crate
for `wasm32-unknown-unknown`, runs the matching wasm-bindgen CLI, and copies
the CSS and JS from the actual pinned Aikyatchi dependency. No Node server,
CDN, or external font is required. The Rust server serves `web/dist` on the
same origin as the API. See the root README for setup and server options.

## Quick tour

- Create the first workspace with the server's setup key. Save the recovery
  code before dismissing it. Use **Project → Workspace members** to invite
  someone. A new user opens the invite link; an existing account can paste it
  into **Project → Create or join workspace**.
- Use **Ctrl/Cmd+K** to find tickets, text, discussions or docs. **Create**
  only needs a title. Drag a ticket to a column or use **Edit ticket → Status**
  for the keyboard and touch alternative. The board and list share filters;
  each page shows up to 60 tickets. List bulk edits change priority one ticket
  at a time, not atomically. A failure stops the remaining edits.
- **Views** saves named filter combinations and **Templates** saves ticket
  description text. They are written to local storage only on explicit save,
  scoped to this browser origin, human ID and project ID. They do not sync.
  Avoid secrets and sensitive contents, especially on a shared computer.
- A browser's active claim ID stays in memory. Renew or release it before
  reloading; otherwise wait for expiry or ask an administrator to take over.
  A claim reserves work, not proof of execution. Foreground presence is
  independent and reflects a browser heartbeat, not an agent status.
- Paste raw text in **Inbox**, claim the item, and split it into ready
  tickets, ideas or links to existing tickets. More complex transactional
  planning is available to external clients through REST and MCP.
- Set a parent for a document, and reference other documents with e.g.
  `[[doc:12]]`. Navigate via parent, links and backlinks. Comment replies
  stay beside parents on the same page, with up to three levels of visual
  indentation. A reply to an archived or off-page parent keeps its parent ID.
- **Trash** lists tickets and links to archived messages, pages and
  discussions. Comments and files have their own archive controls on their
  original item. **Project → Export project** downloads JSON or Markdown
  (file metadata only, not backups). The browser caps exports at 64 MiB;
  use the paginated API for larger sets.
- **Settings** manages sessions, two-factor authentication and named tokens.
  Every secret is shown once. **Project** includes role-gated workflow,
  membership, owner transfer, webhook and diagnostics controls. No project
  action executes code or launches an agent.

## Development

`lib.rs` manages routes and session state; `api.rs` handles same-origin JSON,
CSRF and EventSource refresh. Forms suppress live remounts while being edited;
revision conflicts leave the draft on screen. Copy unsaved changes before
navigating away or explicitly reloading. The app does not retain drafts across
page loads. Project pages are ordinary hash routes, e.g. `#/1/ticket/4`.

```sh
cargo fmt --all -- --check
cargo clippy -p tentickets-web --target wasm32-unknown-unknown -- -D warnings
cargo build --release --locked -p tentickets
bash web/build.sh
python3 scripts/browser.py
python3 web/check_ui.py
```

The ChromeDriver checks start their own server on loopback, create disposable
data and browser profiles, and never use an existing login or project.
See the root verification notes for platform and coverage limitations.
