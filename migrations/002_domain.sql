CREATE TABLE IF NOT EXISTS ticket_sequence(
    project_id INTEGER PRIMARY KEY REFERENCES projects(id), last_seq INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS ticket_states(
    project_id INTEGER NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL, category TEXT NOT NULL CHECK(category IN ('backlog','ready','active','blocked','review','done','cancelled')),
    colour TEXT NOT NULL, icon TEXT NOT NULL, position INTEGER NOT NULL, initial INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(project_id,name)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_initial ON ticket_states(project_id) WHERE initial=1;
CREATE TABLE IF NOT EXISTS ticket_transitions(
    project_id INTEGER NOT NULL, src TEXT NOT NULL, dst TEXT NOT NULL,
    PRIMARY KEY(project_id,src,dst),
    FOREIGN KEY(project_id,src) REFERENCES ticket_states(project_id,name) ON DELETE CASCADE,
    FOREIGN KEY(project_id,dst) REFERENCES ticket_states(project_id,name) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS ticket_types(
    project_id INTEGER NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL, colour TEXT NOT NULL, icon TEXT NOT NULL, PRIMARY KEY(project_id,name)
);
CREATE TABLE IF NOT EXISTS milestones(
    id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id), name TEXT NOT NULL, due_at INTEGER,
    UNIQUE(project_id,id), UNIQUE(project_id,name)
);
CREATE TABLE IF NOT EXISTS tickets(
    id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
    seq INTEGER NOT NULL, key TEXT NOT NULL,
    title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'backlog', type TEXT NOT NULL DEFAULT 'Task',
    priority INTEGER NOT NULL DEFAULT 2 CHECK(priority BETWEEN 0 AND 4),
    assignee_id INTEGER REFERENCES users(id), parent_id INTEGER, milestone_id INTEGER,
    estimate INTEGER, due_at INTEGER, labels TEXT NOT NULL DEFAULT '[]', criteria TEXT NOT NULL DEFAULT '[]',
    links TEXT NOT NULL DEFAULT '[]', revision INTEGER NOT NULL DEFAULT 1,
    archived INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
    UNIQUE(project_id,id), UNIQUE(project_id,seq), UNIQUE(project_id,key),
    FOREIGN KEY(project_id,status) REFERENCES ticket_states(project_id,name),
    FOREIGN KEY(project_id,type) REFERENCES ticket_types(project_id,name),
    FOREIGN KEY(project_id,parent_id) REFERENCES tickets(project_id,id),
    FOREIGN KEY(project_id,milestone_id) REFERENCES milestones(project_id,id)
);
CREATE INDEX IF NOT EXISTS tickets_board ON tickets(project_id,archived,status,id);
CREATE INDEX IF NOT EXISTS tickets_project ON tickets(project_id,archived,id);
CREATE INDEX IF NOT EXISTS tickets_assignee ON tickets(project_id,assignee_id,archived,id);
CREATE INDEX IF NOT EXISTS tickets_parent ON tickets(parent_id);
CREATE INDEX IF NOT EXISTS tickets_priority ON tickets(project_id,archived,priority DESC,milestone_id,id);

CREATE TABLE IF NOT EXISTS ticket_links(
    project_id INTEGER NOT NULL, ticket_id INTEGER NOT NULL, other_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('blocked_by','related','duplicate')),
    CHECK(ticket_id!=other_id), PRIMARY KEY(ticket_id,other_id,kind),
    FOREIGN KEY(project_id,ticket_id) REFERENCES tickets(project_id,id),
    FOREIGN KEY(project_id,other_id) REFERENCES tickets(project_id,id)
);
CREATE INDEX IF NOT EXISTS ticket_links_reverse ON ticket_links(other_id,kind);
CREATE TABLE IF NOT EXISTS inbox(
    id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id), title TEXT NOT NULL DEFAULT '',
    text TEXT NOT NULL, actor TEXT NOT NULL, revision INTEGER NOT NULL DEFAULT 1, status TEXT NOT NULL DEFAULT 'unprocessed'
        CHECK(status IN ('unprocessed','processing','processed','archived')),
    notes TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
    previous_status TEXT, UNIQUE(project_id,id)
);
CREATE INDEX IF NOT EXISTS inbox_project ON inbox(project_id,status,id);
CREATE TABLE IF NOT EXISTS inbox_tickets(
    project_id INTEGER NOT NULL, inbox_id INTEGER NOT NULL, ticket_id INTEGER NOT NULL,
    PRIMARY KEY(inbox_id,ticket_id),
    FOREIGN KEY(project_id,inbox_id) REFERENCES inbox(project_id,id),
    FOREIGN KEY(project_id,ticket_id) REFERENCES tickets(project_id,id)
);
CREATE INDEX IF NOT EXISTS inbox_tickets_rev ON inbox_tickets(ticket_id);
-- Lease secrets are not included in revisions, events, or list responses.
CREATE TABLE IF NOT EXISTS claims(
    project_id INTEGER NOT NULL REFERENCES projects(id),
    entity TEXT NOT NULL CHECK(entity IN ('ticket','inbox')), entity_id INTEGER NOT NULL,
    claim_hash BLOB NOT NULL, actor TEXT NOT NULL, files TEXT NOT NULL DEFAULT '[]',
    expires_at INTEGER NOT NULL, PRIMARY KEY(entity,entity_id)
);
CREATE INDEX IF NOT EXISTS active_claims ON claims(project_id,expires_at);
CREATE TABLE IF NOT EXISTS ticket_reports(
    id INTEGER PRIMARY KEY, ticket_id INTEGER NOT NULL REFERENCES tickets(id),
    kind TEXT NOT NULL, actor TEXT NOT NULL, fields TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS recent_reports ON ticket_reports(ticket_id,id);
CREATE TABLE IF NOT EXISTS ticket_revisions(
    ticket_id INTEGER NOT NULL REFERENCES tickets(id), revision INTEGER NOT NULL, actor TEXT NOT NULL,
    action TEXT NOT NULL, snapshot TEXT NOT NULL, created_at INTEGER NOT NULL, PRIMARY KEY(ticket_id,revision)
);
