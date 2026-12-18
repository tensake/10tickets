CREATE TABLE ideas(
 id INTEGER PRIMARY KEY,
 workspace_id INTEGER NOT NULL REFERENCES workspaces(id),
 author_id INTEGER NOT NULL REFERENCES users(id),
 title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
 created_at INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 1,
 archived INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX ideas_by_workspace ON ideas(workspace_id,archived,id);

-- Preserve ticket history, links and leases. Only copy proposals that were
-- already readable by the entire workspace. Private tickets stay private.
INSERT INTO ideas(workspace_id,author_id,title,description,created_at)
 SELECT p.workspace_id,json_extract(r.actor,'$.user_id'),t.title,t.description,t.created_at
 FROM tickets t JOIN projects p ON t.project_id=p.id
 JOIN ticket_revisions r ON r.ticket_id=t.id AND r.revision=1
 WHERE t.type='Idea' AND NOT t.archived AND NOT p.private
 ORDER BY t.id;

-- Expand the kind constraint, preserving notification IDs and personal read state.
ALTER TABLE notifications RENAME TO previous_notifications;
CREATE TABLE notifications(
 id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
 recipient_id INTEGER NOT NULL REFERENCES users(id), user_id INTEGER NOT NULL REFERENCES users(id),
 username TEXT NOT NULL, token_id INTEGER, badge TEXT, entity TEXT NOT NULL, entity_id INTEGER NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('mention','reply','reaction','inbox')),
 created_at INTEGER NOT NULL, read_at INTEGER
);
INSERT INTO notifications SELECT * FROM previous_notifications;
DROP TABLE previous_notifications;
CREATE INDEX notifications_for_user ON notifications(recipient_id,id);
CREATE INDEX notifications_unread ON notifications(recipient_id,id) WHERE read_at IS NULL;

INSERT INTO notifications(project_id,recipient_id,user_id,username,token_id,badge,entity,entity_id,kind,created_at)
 SELECT i.project_id,v.user_id,json_extract(i.actor,'$.user_id'),json_extract(i.actor,'$.username'),
        json_extract(i.actor,'$.token_id'),json_extract(i.actor,'$.badge'),'inbox',i.id,'inbox',i.created_at
 FROM inbox i JOIN project_visibility v ON v.project_id=i.project_id
 WHERE i.status='unprocessed' AND v.user_id!=json_extract(i.actor,'$.user_id')
 ORDER BY i.id;
