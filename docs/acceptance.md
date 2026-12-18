# What works and how to check it

This maps the launch scope to checks. **Exercised** means the named path was
run, not that every input or permission combination was proven. **Implemented**
denotes supporting code not covered end to end. **Limited** flags a smaller
surface than the full request. Use [the run log](../PROGRESS.md) for the last
local gate, [measurement notes](benchmark.md) for performance and
[release instructions](release.md) for package verification.

## Follow one message to a handoff

Run `cargo test --locked --test protocol external_harness_and_two_humans`
and, after building, `python3 scripts/browser.py`. Each creates a disposable
installation. Together they exercise the following:

1. First owner, workspace, project TEN, invitation, second user and project
   instructions. Additional cold-start and setup-key checks: scripts/smoke.py.
2. Alex has session work in progress. The owner sends
   “Сессии уже делает Алекс. Нужны вход через GitHub и восстановление пароля. 2FA потом.”
   via the Inbox API. An authenticated MCP client reads the original text.
3. The **client** chooses to link the existing ticket, add GitHub sign-in and
   password recovery, defer 2FA and retry the same batch. Nothing is parsed
   or planned automatically by 10Tickets.
4. Two simultaneous claims have one winner in the protocol test. Two Chromium
   sessions separately verify the board updates, Codex attribution, progress
   and completion. The protocol case adds a commit link, evidence and a
   handoff, then resumes with a cursor. A report is not an independent test.
5. The protocol case restores a mistaken edit as a new revision. The browser
   case rejects a stale edit without destroying its unsent text.

## Capability coverage

| Area | Status and evidence | Limits |
| --- | --- | --- |
| Service and storage | Exercised: single Rust server, Leptos/Aikyatchi WASM, versioned migrations, SQLite WAL/foreign keys, live events, REST and MCP. Fresh installs use no external identity or AI service. | Shared operation schemas and JSON, not a separate typed client/server model crate. One server per local directory. |
| Search and identity | Exercised: FTS5 English and Russian terms, short fragments, Japanese fallback, private project checks and archive filtering. Numeric IDs, project ticket keys, UTC seconds, revision and list cursors. | Substring fallback scans can be slower. Reset list pagination after edits. |
| Access | Exercised: setup, invite, Argon2id, CSRF, failed-login throttling, TOTP replay and recovery, session/token revocation, private grants, transfer, downgrade and last-owner protection. | Shared workspace members can see uploaded profile thumbnails. Invitation delivery is manual. |
| Agents | Exercised: read vs write token, authenticated identity, spoof rejection, live access checks, retained label snapshots, two claims under one user, matching-lease checks. | Tokens act as their owner. A badge or recent report never certifies a live process. |
| Shell | Exercised: 1366 and 390 CSS pixels, resize and sidebar state, keyboard search, narrow board and ticket, Mocha default and saved light theme, Russian and Japanese settings after reload. Implemented: density, theme selector, reduced motion, keyboard alternatives, labels and empty states. | Not an accessibility audit. Not every theme, error, dynamic string or device was visually verified. User text is not translated. |
| Home and My Tickets | Implemented: personal, current and claimed tickets, ideas, ready work, activity and creation chart on Home. The bell shows unread mentions, replies and reactions. | My Tickets includes work created, claimed or assigned to you in the selected project scope, excluding completed tickets. Presence is periodic per browser session, not continuous tracking. |
| Project overview | Exercised: instructions, access controls, ownership transfer and history. Implemented: Markdown description, goals, priorities, constraints, conventions, repository URL, visibility and milestones. | Key fixed at creation; one repository URL. Milestones stand in for releases. Progress is shown through current work and blockers rather than an aggregate percent. |
| List and board | Exercised: Tickets view switching, live board, full-page links, claims and transitions. Implemented: shared filters, sort, drag between columns or use the ticket form. | Saved views and Markdown templates are local to the browser. Bulk priority changes are sequential and can partially succeed. Both list and board retain position on the return from a ticket, not across a new session. |
| Tickets | Exercised: parent and blocker cycles, linked sources, criteria, evidence, links, revisions, restored links, expired claims and attribution. Implemented: priority, labels, status, assignee, estimate, due date, files, milestones, related and duplicate links. | Full ticket uses bounded previews. See [ticket limits](tickets.md). Reporting work and changing status are separate operations. |
| Workflows | Exercised: invalid transitions, safe state remap, stale configuration and claim conflicts. Implemented: eight default types, seven stable categories, custom icons, colours, ordering, initial status and transitions. | Explicit changes only. Populated remaps cover at most 200 affected tickets; larger sets need preparation. |
| Inbox and ideas | Exercised: original content, claims, explicit release, source links, idempotent batch, dependencies, transaction rollback. Chromium checks workspace ideas, private project filtering, hidden Inbox alerts, bell animation and personal read state. | Inbox remains available to integrations. The web client hides it. |
| Documents | Exercised: nested Markdown, same-project references, backlinks, safe restore and new revision. Implemented: decisions, instructions and preview. | Restricted Markdown, not general HTML. References use the documented literal syntax. |
| Collaboration | Exercised: threaded replies, mentions, reactions, unread state, session presence expiry, both SSE clients, reconnect after missed events, conflict preservation. The web client hides Docs and Discussions. Their data remains available through the API. | Replies group with parents on the current page. A missing parent does not hide its replies. No simultaneous document editing. |
| Files and history | Exercised: streamed uploads, authenticated downloads, unauthorised reads and writes, attachment hash checks, archive/restore and revision/audit attribution. | Trash is hidden. Use the original ticket for files and comments. No automatic disk reclamation or malware scanning. |
| External interfaces | Exercised: [rmcp handshake, discovery, tool and OpenAPI contracts](mcp.md), structured errors, cursor sync, paged reports, search, scoped exports and downloads. | MCP returns attachment metadata and a protected path; transfer raw bytes over REST. Identity, visibility administration, browser presence, diagnostics and webhook secrets remain interactive. No specific external editor integration certified. |
| Work selection and leases | Exercised: deterministic ranking and filters, progress retained across expiry, conflict, stale renewal/submission, takeover, handoff, direct completion without a review gate. Implemented: skill via label, time estimates and optional file-overlap filtering. | Hints are not locks on repositories. The tracker does not inspect source files or run commands. |
| Outbound hooks | Exercised: signed loopback receipts, destination policy, blocked redirect, pinned DNS, rollback, retry limits, disable/replay and permission loss. | Public HTTPS, DNS changes in production, firewall and proxy behaviour are not verified. No hooks are configured by default. |
| Operations | Exercised: native start, generated private setup key, /health, diagnostics and portable exports, fresh restore with record equality, attachment verification and damaged backup refusal. Compose configuration validated. | Native cold snapshots require a stopped service. Live proxy, certificate renewal, volume migration and disaster recovery on another host require operator tests. |

Detailed contracts: [accounts](accounts.md), [tickets and leases](tickets.md),
[collaboration and webhooks](collaboration.md), [operations](operations.md).
The native tests are in tests/foundation.rs, tests/protocol.rs and the Rust
domain, collaboration and presence modules. The additional
`python3 web/check_ui.py` check covers scroll restoration, viewer presence,
connection recovery, live filters, member management, inline editing, reaction counts, hidden sections, exports, workflow changes
and navigation at 375 CSS pixels. Other browser and benchmark fixtures live
under scripts/ in the source checkout.

## Outside this release

Calendar, Gantt, graph visualisation, sprints, advanced analytics, a separate
user CLI, repository sync and character-level collaboration are intentionally
absent. There are no built-in model providers, agent accounts, schedulers
that create work, shell tools or event-driven execution rules.
