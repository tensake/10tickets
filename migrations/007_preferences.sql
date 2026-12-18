ALTER TABLE users ADD COLUMN navigation TEXT NOT NULL DEFAULT '[]';
CREATE TABLE avatars(
 user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
 image BLOB NOT NULL, version INTEGER NOT NULL
);
CREATE INDEX events_created ON events(project_id,created_at);
