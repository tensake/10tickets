-- The bootstrap account administers the installation independently of workspace roles.
CREATE TABLE instance (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    admin_id INTEGER NOT NULL REFERENCES users(id),
    registration_open INTEGER NOT NULL DEFAULT 0 CHECK (registration_open IN (0,1))
);
INSERT INTO instance(id,admin_id) SELECT 1,id FROM users ORDER BY id LIMIT 1;

CREATE TABLE registration_invites (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_by INTEGER NOT NULL REFERENCES users(id),
    digest BLOB NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL
);
