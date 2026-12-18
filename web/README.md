# 10Tickets web client

Run `bash web/build.sh` at the repository root. It builds the Leptos CSR crate
for `wasm32-unknown-unknown`, runs the matching wasm-bindgen CLI, and copies
the CSS and JS from the actual pinned Aikyatchi dependency. No Node server,
CDN, or external font is required. The Rust server serves `web/dist` on the
same origin as the API. See the root README for setup and server options.

## Quick tour

- Create the first workspace with the server's setup key. Save the recovery
  code before dismissing it. Use **Workspace → Invite member** to invite
  someone. A new user opens the invite link; an existing account can paste it
  into **Workspace → Create or join workspace**.
- Use **Ctrl/Cmd+K** to find tickets and their comments. **Create**
  only needs a title. Drag a ticket to a column or use **Edit ticket → Status**
  for the keyboard and touch alternative. The board and list share filters and apply them automatically.
  Each page shows up to 60 tickets. List bulk edits change priority one ticket
  at a time, not atomically. A failure stops the remaining edits.
- **Views** saves named filter combinations and **Templates** saves ticket
  description text. They are written to local storage only on explicit save,
  scoped to this browser origin, human ID and project ID. They do not sync.
  Avoid secrets and sensitive contents, especially on a shared computer.
- Reloading the same tab preserves active ticket claims for the current
  sign-in. Reloading does not extend the lease.
- Use **Ideas → New idea** for suggestions everyone in the workspace can see.
  Use **Tickets** for work in a specific project. The bell shows unread
  mentions, replies and reactions across your projects.
- **Home → My tickets** excludes completed tickets. Open **Tickets** to
  review finished work. Use **Edit ticket** at the top of a ticket or
  **Edit** beside a comment date, then **Confirm** to save or **Cancel**
  to discard edits. Use the smile button under a comment to pick a reaction.
  Select an existing reaction to add or remove your vote.
- Trash is hidden. Archived tickets can be restored from their direct links
  or through the API. Use **Show archived** for ideas and ticket comments.
- **Workspace** lists accessible projects and members. Select **Settings**
  next to a project to edit its instructions, workflow or milestones.
  **Export project** downloads JSON or Markdown
  (file metadata only, not backups). The browser caps exports at 64 MiB;
  use the paginated API for larger sets.
- **Settings** manages sessions, two-factor authentication and named tokens.
  Every secret is shown once. Admins can manage workspace membership and
  private project access by expanding a member in **Workspace**. No project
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
