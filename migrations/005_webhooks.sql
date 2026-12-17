-- A server-managed signing secret is only returned at configuration. Backups
-- contain it and must be protected; portable project exports must not.
CREATE TABLE IF NOT EXISTS webhooks(
    id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
    created_by INTEGER NOT NULL REFERENCES users(id), url TEXT NOT NULL,
    secret TEXT NOT NULL, created_at INTEGER NOT NULL, disabled_at INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS hook_project ON webhooks(project_id,url) WHERE disabled_at IS NULL;
CREATE TABLE IF NOT EXISTS webhook_deliveries(
    id INTEGER PRIMARY KEY, webhook_id INTEGER NOT NULL REFERENCES webhooks(id),
    event_id INTEGER NOT NULL REFERENCES events(id), replay_of INTEGER REFERENCES webhook_deliveries(id),
    state TEXT NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','running','failed','succeeded','cancelled')),
    attempts INTEGER NOT NULL DEFAULT 0, next_at INTEGER NOT NULL,
    http_status INTEGER, error TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS hook_due ON webhook_deliveries(next_at,id) WHERE state IN ('queued','running');
CREATE INDEX IF NOT EXISTS hook_records ON webhook_deliveries(webhook_id,id);
CREATE TABLE IF NOT EXISTS webhook_attempts(
    delivery_id INTEGER NOT NULL REFERENCES webhook_deliveries(id),
    attempt INTEGER NOT NULL, started_at INTEGER NOT NULL, finished_at INTEGER,
    http_status INTEGER, error TEXT, PRIMARY KEY(delivery_id,attempt)
);
-- Outbox entries are committed or rolled back with the originating event.
-- Configuration/test events are never broadcast to other destinations.
CREATE TRIGGER IF NOT EXISTS hook_outbox AFTER INSERT ON events
WHEN new.entity IN ('ticket','inbox','document','discussion','comment','attachment','project','claim','milestone','handoff','progress') BEGIN
    INSERT INTO webhook_deliveries(webhook_id,event_id,next_at,created_at,updated_at)
      SELECT h.id,new.id,new.created_at,new.created_at,new.created_at FROM webhooks h
      WHERE h.project_id=new.project_id AND h.disabled_at IS NULL
      AND EXISTS(SELECT 1 FROM project_visibility v WHERE v.project_id=h.project_id AND v.user_id=h.created_by AND v.role IN ('owner','admin'));
END;
