# Knowledge, conversations, files and signed deliveries

The JSON examples use the authenticated REST or MCP project operations in
[mcp.md](mcp.md). For REST, POST an object to `/api/v1/<operation>`. Use the
current browser session plus its CSRF token for interactive writes, or an
authorised personal bearer token for project content. The server takes the
human and optional badge from that credential. Do not send them as fields.

All lists here return `items` plus `next_cursor`. Start without a cursor,
then pass the returned integer as `cursor` until it is null. Results are
newest ID first, not sorted by last edit or relevance. Typical page size is
30; the maximum is 100, or 30 for comments. When retrying a write with an
`idempotency_key`, include the actual `project_id` and the same arguments.

## Write, inspect and restore

For example, in project 1:

1. `create_document` with
   `{"project_id":1,"title":"Local setup","kind":"instructions","body":"Use local fixtures."}`.
   The returned `id` is the internal document number; suppose it is 12.
2. `record_decision` with
   `{"project_id":1,"parent_id":12,"title":"Storage","body":"SQLite on local disk. See [[doc:12]]."}`.
   `get_document` with `{"document_id":12}` now includes a backlink.
3. `update_document` with
   `{"document_id":12,"expected_revision":1,"body":"New setup notes."}`.
   Send `parent_id:null` to move to the root. Cycles and parents in
   another project are rejected.
4. `list_revisions` with `{"document_id":12}` lists authors and versions.
   `get_revision` also takes `revision` and returns the historical `snapshot`.
   `restore_revision` with
   `{"document_id":12,"revision":1,"expected_revision":2}` creates **revision 3**.
   A stale edit is rejected, not silently merged; retain the unsent draft
   while reading the new head.

`list_documents` accepts `project_id`, optional `kind` (`page`, `decision`
or `instructions`) and `archived`. Documents do not silently override
the project's configured instructions. Titles are capped at 400 UTF-8 bytes,
bodies at 128 KiB. The original text is stored unchanged. The reference
scanner treats literal `[[doc:ID]]` anywhere in the body, including examples,
as a reference to a currently existing same-project document. Up to 100
distinct references per page and the first 100 visible backlinks are shown.
Missing and cross-project references remain text; unknown pages are not
auto-created. Markdown and snippets are untrusted data, never HTML to inject.

## Discuss and receive notifications

- `create_discussion` takes `project_id`, `title`, `body` (up to 32 KiB).
  Use `list_discussions`, `get_discussion`, `update_discussion`.
- For `add_comment`, give **one** of `ticket_id` or `discussion_id`,
  plus `body` (up to 8 KiB). Add `parent_id` to reply to an existing
  comment on that same thread. `list_comments` fetches a thread;
  `get_comment` and `update_comment` use `comment_id`.
  A project writer can edit a document; only the author or an admin/owner
  can edit a discussion or comment. Use `expected_revision` on edits.
  To put content in trash or take it out, set `archived:true` or `false`.
  The same three revision operations above take `discussion_id` or
  `comment_id` instead of `document_id`.
- Mention accessible teammates with `@username` in descriptions, documents,
  discussions and comments. Notifications are created for new mentions
  (up to 64 distinct names), direct replies and new reactions, not for
  notifying yourself. `react_to_comment` takes `comment_id`, `active`
  (a boolean) and `emoji`: 👍 👎 ❤️ 🎉 😄 🚀 👀 ✅.
  The same human has one vote per emoji, regardless of credential.
- The bell shows unread mentions, replies and reactions. Opening an alert
  marks it read. **Mark all as read** clears those alerts across all projects
  visible to you, including rows beyond the first page.
- The web client passes `exclude_inbox: true` and
  `exclude_docs_and_discussions: true` to `list_notifications`,
  `mark_all_notifications_read` and `search`. Hidden items and discussion
  comments stay out of search and the bell. Clearing alerts leaves their
  read state unchanged. API clients can omit the filters to include them.
- `list_notifications` accepts optional `project_id` and `unread_only`.
  `mark_notification_read` takes your own `notification_id` and refuses
  read-only tokens. Current project visibility is checked again on reads.

## Search

`search` takes `query` (240 UTF-8 bytes, 24 terms maximum), optional
`project_id` and optional `kind`: `ticket`, `inbox`, `document`,
`discussion` or `comment`. Search triggers update SQLite FTS5 inside the
same transaction as the record. English and Russian terms are quoted for
literal token-prefix matching and ANDed together; users do not supply FTS
operators. One- and two-character fragments, punctuation-only queries and
Japanese input use a literal substring scan (ASCII case folding only on
that path), which can be slower on large projects. Only visible projects
and non-archived records are searched; comments belonging to archived
threads are excluded too.

## Files

Send raw bytes, **not multipart or JSON**, to
`POST /api/v1/attachments?project_id=1&ticket_id=42&filename=review.txt`.
Substitute `inbox_id` or `document_id` for `ticket_id` when appropriate.
Percent-encode the display filename. No path components, bidi controls,
control characters or names longer than 240 UTF-8 bytes. A repeated
`Idempotency-Key` must match the same metadata and content digest.

`list_attachments` accepts that parent ID and `archived`; `get_attachment`
takes `attachment_id`. Both include SHA-256 and an authenticated
`download_path`. Fetch bytes directly by GET on that path using the
same authorisation. Downloads are attachments with an octet-stream type,
no sniffing and no caching. The uploader or admin/owner can call
`archive_attachment` or `restore_attachment` with `attachment_id` and
`expected_revision`. Archived bytes are not downloadable until restored.

- Per server process: two concurrent uploads, 120 seconds and 16 MiB per
  file, 12 concurrent downloads. Larger chunked requests are rejected too.
- A private staging file is hashed and synced before publication. The server
  rechecks access at the end, then links the immutable blob into
  `TEN_DATA/attachments/<sha256>` and records metadata, revision and
  event. Use a local filesystem with hard links. Interrupted publication
  can leave an unreferenced file; files are never fetched by client paths.
  Soft deletion is not disk reclamation. Protect and back up the entire
  data directory, not only SQLite. No virus scanning is performed.

## Optional outbound webhooks

Nothing is configured by default. Only an interactive project owner/admin
can manage hooks; bearer tokens and MCP cannot. Write operations require
current `password` and, if enabled, a fresh `otp`. Use the in-app settings or
the following REST operations.

| Operation | Fields in addition to project_id and any reauthentication |
| --- | --- |
| create_webhook | `url` → `id` and the signing `secret` shown once |
| list_webhooks | No extra fields; the secret is omitted |
| test_webhook | `webhook_id` → `delivery_id` and `event_id` |
| list_deliveries | `webhook_id` → per-delivery state and attempt history |
| replay_webhook | `webhook_id`, `delivery_id` of a terminal failed or successful delivery |
| disable_webhook | `webhook_id`; cancels pending work and erases its active signing key |

There are at most eight active endpoints per project. Use HTTPS on port 443
with a public destination, no credentials, query string or fragment. DNS
is checked at **each attempt**; a mixed public/private result is rejected.
The connection is pinned to a checked address while TLS verifies the original
host. There is no ambient HTTP proxy, automatic retry or redirect following.

For a trusted local receiver only, the **server operator** can set an exact
canonical URL, including path, in `TEN_WEBHOOK_ALLOW_LOCAL` (comma-separated)
or TOML `trusted_webhooks = ["http://127.0.0.1:9123/receive"]`, then restart.
Local exceptions require a literal private or loopback address, explicit
port above 1023 and HTTPS except for loopback. DNS names and wildcard hosts
are not local exceptions. This setting does not subscribe any project:
the project admin must configure the matching URL separately.

Every eligible event queues a delivery atomically with the mutation.
The envelope includes schema version 1, event and delivery IDs, attempt,
project ID, entity and ID, operation, UTC epoch timestamps (`timestamp`
and `sent_at`), and actor ID, username and badge. It excludes text, files,
credentials and event payloads. Verify the `X-10Tickets-Signature` header on
the **raw body**, not a re-serialized object. The displayed secret is the
literal UTF-8 HMAC key, not hex-decoded bytes:

```python
import hashlib, hmac
expected = "sha256=" + hmac.new(secret.encode("utf-8"), raw_body, hashlib.sha256).hexdigest()
if not hmac.compare_digest(expected, received_header):
    raise ValueError("Invalid signature")
```

After verification, enforce a suitable freshness window using `sent_at`
and deduplicate deliveries on the receiver. Delivery is at-least-once in
the presence of retries, not exactly once or guaranteed success. Replays
preserve `event_id` and get a new `delivery_id`. There is one sender,
a ten-second attempt deadline and a maximum of four attempts with retry
delays of 5, 30 and 120 seconds for network failures, HTTP 408/425/429
and 5xx. Other HTTP failures including redirects are terminal. An interrupted
attempt has a 30-second lease before recovery. The worker rechecks the
creator's authority before taking a delivery. Disabling cannot undo a
request already in flight. No response body is stored or executed.

Protect the database and backups as secrets: active hooks need recoverable
signing keys. Never put a password, API token or signing secret in the URL.
The automatic tests bind an ephemeral loopback port and use a synthetic
receiver. They do not send a request to a public service.
