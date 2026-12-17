-- One revision covers states, transitions and types (including remapping).
-- Project content and ticket edits do not invalidate an open workflow editor.
ALTER TABLE projects ADD COLUMN workflow_revision INTEGER NOT NULL DEFAULT 1
  CHECK(workflow_revision >= 1);
