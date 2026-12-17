-- Blob bytes are kept out of SQLite. The immutable stored filename is a content
-- digest, never the user-provided display name. Archival does not unlink data.
CREATE TABLE IF NOT EXISTS attachments(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  ticket_id INTEGER, inbox_id INTEGER, document_id INTEGER,
  author_id INTEGER NOT NULL REFERENCES users(id), token_id INTEGER, badge TEXT,
  filename TEXT NOT NULL, size INTEGER NOT NULL CHECK (size BETWEEN 0 AND 16777216),
  sha256 TEXT NOT NULL CHECK(length(sha256)=64 AND sha256 NOT GLOB '*[^a-f0-9]*'),
  revision INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  CHECK((ticket_id IS NOT NULL)+(inbox_id IS NOT NULL)+(document_id IS NOT NULL)=1),
  FOREIGN KEY(project_id,ticket_id) REFERENCES tickets(project_id,id),
  FOREIGN KEY(project_id,inbox_id) REFERENCES inbox(project_id,id),
  FOREIGN KEY(project_id,document_id) REFERENCES documents(project_id,id)
);
CREATE INDEX IF NOT EXISTS attachment_ticket ON attachments(ticket_id,archived,id);
CREATE INDEX IF NOT EXISTS attachment_inbox ON attachments(inbox_id,archived,id);
CREATE INDEX IF NOT EXISTS attachment_document ON attachments(document_id,archived,id);
CREATE TABLE IF NOT EXISTS attachment_revisions(
  attachment_id INTEGER NOT NULL REFERENCES attachments(id), revision INTEGER NOT NULL,
  archived INTEGER NOT NULL, event_id INTEGER NOT NULL REFERENCES events(id),
  PRIMARY KEY(attachment_id,revision)
);
