CREATE TABLE users(
 id INTEGER PRIMARY KEY, username TEXT NOT NULL UNIQUE COLLATE NOCASE,
 password_hash TEXT NOT NULL, display_name TEXT NOT NULL,
 theme TEXT NOT NULL DEFAULT 'catppuccin-mocha', locale TEXT NOT NULL DEFAULT 'en',
 density TEXT NOT NULL DEFAULT 'compact', avatar TEXT NOT NULL DEFAULT '',
 totp BLOB, last_totp INTEGER, pending_totp BLOB, pending_until INTEGER, created_at INTEGER NOT NULL
);
CREATE TABLE recovery_codes(
 user_id INTEGER NOT NULL REFERENCES users(id), digest BLOB NOT NULL,
 PRIMARY KEY(user_id,digest)
);
CREATE TABLE sessions(
 id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id),
 digest BLOB NOT NULL UNIQUE, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL
);
CREATE INDEX sessions_user ON sessions(user_id);
CREATE INDEX sessions_expiry ON sessions(expires_at);
CREATE TABLE tokens(
 id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id),
 digest BLOB UNIQUE, label TEXT NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('read','write')),
 created_at INTEGER NOT NULL,last_used INTEGER, revoked_at INTEGER
);
CREATE INDEX tokens_user ON tokens(user_id);
CREATE TABLE workspaces(
 id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE TABLE members(
 workspace_id INTEGER NOT NULL REFERENCES workspaces(id), user_id INTEGER NOT NULL REFERENCES users(id),
 role TEXT NOT NULL CHECK(role IN ('owner','admin','member','viewer')), PRIMARY KEY(workspace_id,user_id)
);
CREATE INDEX memberships ON members(user_id,workspace_id);
CREATE TABLE invites(
 id INTEGER PRIMARY KEY AUTOINCREMENT, workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
 created_by INTEGER NOT NULL REFERENCES users(id), role TEXT NOT NULL CHECK(role IN ('admin','member','viewer')),
 digest BLOB NOT NULL UNIQUE, expires_at INTEGER NOT NULL
);
CREATE TABLE projects(
 id INTEGER PRIMARY KEY, workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
 name TEXT NOT NULL, key TEXT NOT NULL, owner_id INTEGER NOT NULL REFERENCES users(id),
 private INTEGER NOT NULL DEFAULT 0,description TEXT NOT NULL DEFAULT '', goals TEXT NOT NULL DEFAULT '',
 instructions TEXT NOT NULL DEFAULT '',constraints_text TEXT NOT NULL DEFAULT '', priorities TEXT NOT NULL DEFAULT '',
 repository TEXT NOT NULL DEFAULT '',revision INTEGER NOT NULL DEFAULT 1, created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL, UNIQUE(workspace_id,key), UNIQUE(workspace_id,id)
);
CREATE TABLE project_access(
 workspace_id INTEGER NOT NULL, project_id INTEGER NOT NULL, user_id INTEGER NOT NULL,
 PRIMARY KEY(project_id,user_id),
 FOREIGN KEY(workspace_id,project_id) REFERENCES projects(workspace_id,id),
 FOREIGN KEY(workspace_id,user_id) REFERENCES members(workspace_id,user_id) ON DELETE CASCADE
);
CREATE VIEW project_visibility AS
 SELECT p.id project_id,m.user_id,m.role
 FROM projects p JOIN members m ON m.workspace_id=p.workspace_id
 WHERE NOT p.private OR m.role IN ('owner','admin')
 OR EXISTS(SELECT 1 FROM project_access a WHERE a.project_id=p.id AND a.user_id=m.user_id);
CREATE TABLE events(
 id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL REFERENCES projects(id),
 user_id INTEGER NOT NULL REFERENCES users(id), username TEXT NOT NULL,
 token_id INTEGER REFERENCES tokens(id), badge TEXT, entity TEXT NOT NULL, entity_id INTEGER NOT NULL,
 action TEXT NOT NULL, payload TEXT NOT NULL, created_at INTEGER NOT NULL
);
CREATE INDEX events_project ON events(project_id,id);
CREATE TRIGGER events_immutable_update BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT,'append only'); END;
CREATE TRIGGER events_immutable_delete BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT,'append only'); END;
CREATE TABLE project_revisions(
 project_id INTEGER NOT NULL REFERENCES projects(id), revision INTEGER NOT NULL, snapshot TEXT NOT NULL,
 event_id INTEGER NOT NULL REFERENCES events(id), PRIMARY KEY(project_id,revision)
);
CREATE TABLE audit(
 id INTEGER PRIMARY KEY, workspace_id INTEGER REFERENCES workspaces(id), user_id INTEGER NOT NULL REFERENCES users(id),
 username TEXT NOT NULL, token_id INTEGER REFERENCES tokens(id), badge TEXT,
 action TEXT NOT NULL, target INTEGER NOT NULL, created_at INTEGER NOT NULL
);
CREATE TRIGGER audit_immutable_update BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'append only'); END;
CREATE TRIGGER audit_immutable_delete BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'append only'); END;
CREATE TABLE idempotency(
 project_id INTEGER NOT NULL REFERENCES projects(id), user_id INTEGER NOT NULL REFERENCES users(id),
 token INTEGER NOT NULL, op TEXT NOT NULL, request_key TEXT NOT NULL, digest BLOB NOT NULL,
 role TEXT NOT NULL, result TEXT NOT NULL, created_at INTEGER NOT NULL,
 PRIMARY KEY(project_id,user_id,token,op,request_key)
);
