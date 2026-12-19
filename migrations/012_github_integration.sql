-- GitHub project integration: signed inbound webhooks and structured PR/commit/issue links.
CREATE TABLE IF NOT EXISTS github_integrations(
    project_id INTEGER PRIMARY KEY REFERENCES projects(id),
    repo TEXT NOT NULL DEFAULT '',
    webhook_secret TEXT NOT NULL DEFAULT '',
    auto_link_pr INTEGER NOT NULL DEFAULT 1,
    auto_transition INTEGER NOT NULL DEFAULT 1,
    enabled INTEGER NOT NULL DEFAULT 0,
    created_by INTEGER NOT NULL REFERENCES users(id),
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS github_links(
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    ticket_id INTEGER NOT NULL REFERENCES tickets(id),
    kind TEXT NOT NULL CHECK(kind IN ('pr','commit','issue')),
    repo TEXT NOT NULL,
    number INTEGER,
    ref_id TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    url TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT '',
    branch TEXT NOT NULL DEFAULT '',
    author TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL,
    UNIQUE(ticket_id, kind, url)
);
CREATE INDEX IF NOT EXISTS github_links_ticket ON github_links(ticket_id, updated_at DESC);
