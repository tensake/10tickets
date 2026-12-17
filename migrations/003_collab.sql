-- All structured links enforce same-project membership at the DB boundary too.
CREATE TABLE IF NOT EXISTS documents(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  author_id INTEGER NOT NULL REFERENCES users(id), token_id INTEGER, badge TEXT,
  title TEXT NOT NULL, body TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('page','decision','instructions')),
  parent_id INTEGER, revision INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
  UNIQUE(project_id,id), FOREIGN KEY(project_id,parent_id) REFERENCES documents(project_id,id)
);
CREATE INDEX IF NOT EXISTS docs_by_project ON documents(project_id,archived,id);
CREATE INDEX IF NOT EXISTS docs_by_parent ON documents(project_id,parent_id);
CREATE TABLE IF NOT EXISTS document_links(
  project_id INTEGER NOT NULL, source_id INTEGER NOT NULL, target_id INTEGER NOT NULL,
  PRIMARY KEY(source_id,target_id),
  FOREIGN KEY(project_id,source_id) REFERENCES documents(project_id,id),
  FOREIGN KEY(project_id,target_id) REFERENCES documents(project_id,id)
);
CREATE INDEX IF NOT EXISTS doc_backlinks ON document_links(target_id,source_id);

CREATE TABLE IF NOT EXISTS discussions(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  author_id INTEGER NOT NULL REFERENCES users(id), token_id INTEGER, badge TEXT,
  title TEXT NOT NULL, body TEXT NOT NULL,
  revision INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE(project_id,id)
);
CREATE INDEX IF NOT EXISTS discussions_by_project ON discussions(project_id,archived,id);
CREATE TABLE IF NOT EXISTS comments(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  ticket_id INTEGER, discussion_id INTEGER, parent_id INTEGER,
  author_id INTEGER NOT NULL REFERENCES users(id), token_id INTEGER, badge TEXT, body TEXT NOT NULL,
  revision INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE(project_id,id),
  CHECK((ticket_id IS NOT NULL) + (discussion_id IS NOT NULL) = 1),
  FOREIGN KEY(project_id,ticket_id) REFERENCES tickets(project_id,id),
  FOREIGN KEY(project_id,discussion_id) REFERENCES discussions(project_id,id),
  FOREIGN KEY(project_id,parent_id) REFERENCES comments(project_id,id)
);
CREATE INDEX IF NOT EXISTS comments_by_ticket ON comments(ticket_id,archived,id);
CREATE INDEX IF NOT EXISTS comments_by_discussion ON comments(discussion_id,archived,id);
CREATE TABLE IF NOT EXISTS reactions(
  comment_id INTEGER NOT NULL REFERENCES comments(id), user_id INTEGER NOT NULL REFERENCES users(id),
  emoji TEXT NOT NULL, token_id INTEGER, badge TEXT, created_at INTEGER NOT NULL,
  PRIMARY KEY(comment_id,user_id,emoji)
);
CREATE TABLE IF NOT EXISTS content_revisions(
  project_id INTEGER NOT NULL REFERENCES projects(id),
  entity TEXT NOT NULL CHECK(entity IN ('document','discussion','comment')),
  entity_id INTEGER NOT NULL, revision INTEGER NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users(id), username TEXT NOT NULL, token_id INTEGER, badge TEXT,
  action TEXT NOT NULL, snapshot TEXT NOT NULL, created_at INTEGER NOT NULL,
  PRIMARY KEY(entity,entity_id,revision)
);
CREATE TABLE IF NOT EXISTS notifications(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  recipient_id INTEGER NOT NULL REFERENCES users(id), user_id INTEGER NOT NULL REFERENCES users(id),
  username TEXT NOT NULL, token_id INTEGER, badge TEXT, entity TEXT NOT NULL, entity_id INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('mention','reply','reaction')),
  created_at INTEGER NOT NULL, read_at INTEGER
);
CREATE INDEX IF NOT EXISTS notifications_for_user ON notifications(recipient_id,id);
CREATE INDEX IF NOT EXISTS notifications_unread ON notifications(recipient_id,id) WHERE read_at IS NULL;

-- Search rowids remain stable across edits. The terms index is maintained by triggers
-- in the exact transaction that mutates the source, including Inbox batch operations.
CREATE TABLE IF NOT EXISTS search_content(
  id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES projects(id),
  kind TEXT NOT NULL, entity_id INTEGER NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
  UNIQUE(kind,entity_id)
);
CREATE INDEX IF NOT EXISTS search_by_project ON search_content(project_id,id);
CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
  title,body,content='search_content',content_rowid='id',tokenize='unicode61'
);
CREATE TRIGGER IF NOT EXISTS search_content_insert AFTER INSERT ON search_content BEGIN
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body);
END;
CREATE TRIGGER IF NOT EXISTS search_content_delete AFTER DELETE ON search_content BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
END;
CREATE TRIGGER IF NOT EXISTS search_content_update AFTER UPDATE OF title,body ON search_content
WHEN old.title != new.title OR old.body != new.body BEGIN
  INSERT INTO search_fts(search_fts,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
  INSERT INTO search_fts(rowid,title,body) VALUES(new.id,new.title,new.body);
END;

CREATE TRIGGER IF NOT EXISTS search_tickets_insert AFTER INSERT ON tickets WHEN new.archived=0 BEGIN
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  VALUES(new.project_id,'ticket',new.id,new.key || ' ' || new.title,new.description);
END;
CREATE TRIGGER IF NOT EXISTS search_tickets_update AFTER UPDATE OF key,title,description,archived ON tickets BEGIN
  DELETE FROM search_content WHERE kind='ticket' AND entity_id=new.id AND NOT (new.archived=0);
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  SELECT new.project_id,'ticket',new.id,new.key || ' ' || new.title,new.description WHERE new.archived=0
  ON CONFLICT(kind,entity_id) DO UPDATE SET title=excluded.title,body=excluded.body;
END;
CREATE TRIGGER IF NOT EXISTS search_tickets_delete AFTER DELETE ON tickets BEGIN
  DELETE FROM search_content WHERE kind='ticket' AND entity_id=old.id;
END;
INSERT OR IGNORE INTO search_content(project_id,kind,entity_id,title,body)
  SELECT project_id,'ticket',id,key || ' ' || title,description FROM tickets WHERE archived=0;

CREATE TRIGGER IF NOT EXISTS search_inbox_insert AFTER INSERT ON inbox WHEN new.status<>'archived' BEGIN
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  VALUES(new.project_id,'inbox',new.id,new.title,new.text);
END;
CREATE TRIGGER IF NOT EXISTS search_inbox_update AFTER UPDATE OF title,text,status ON inbox BEGIN
  DELETE FROM search_content WHERE kind='inbox' AND entity_id=new.id AND NOT (new.status<>'archived');
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  SELECT new.project_id,'inbox',new.id,new.title,new.text WHERE new.status<>'archived'
  ON CONFLICT(kind,entity_id) DO UPDATE SET title=excluded.title,body=excluded.body;
END;
CREATE TRIGGER IF NOT EXISTS search_inbox_delete AFTER DELETE ON inbox BEGIN
  DELETE FROM search_content WHERE kind='inbox' AND entity_id=old.id;
END;
INSERT OR IGNORE INTO search_content(project_id,kind,entity_id,title,body)
  SELECT project_id,'inbox',id,title,text FROM inbox WHERE status<>'archived';

CREATE TRIGGER IF NOT EXISTS search_documents_insert AFTER INSERT ON documents WHEN new.archived=0 BEGIN
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  VALUES(new.project_id,'document',new.id,new.title,new.body);
END;
CREATE TRIGGER IF NOT EXISTS search_documents_update AFTER UPDATE OF title,body,archived ON documents BEGIN
  DELETE FROM search_content WHERE kind='document' AND entity_id=new.id AND NOT (new.archived=0);
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  SELECT new.project_id,'document',new.id,new.title,new.body WHERE new.archived=0
  ON CONFLICT(kind,entity_id) DO UPDATE SET title=excluded.title,body=excluded.body;
END;
CREATE TRIGGER IF NOT EXISTS search_documents_delete AFTER DELETE ON documents BEGIN
  DELETE FROM search_content WHERE kind='document' AND entity_id=old.id;
END;
INSERT OR IGNORE INTO search_content(project_id,kind,entity_id,title,body)
  SELECT project_id,'document',id,title,body FROM documents WHERE archived=0;

CREATE TRIGGER IF NOT EXISTS search_discussions_insert AFTER INSERT ON discussions WHEN new.archived=0 BEGIN
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  VALUES(new.project_id,'discussion',new.id,new.title,new.body);
END;
CREATE TRIGGER IF NOT EXISTS search_discussions_update AFTER UPDATE OF title,body,archived ON discussions BEGIN
  DELETE FROM search_content WHERE kind='discussion' AND entity_id=new.id AND NOT (new.archived=0);
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  SELECT new.project_id,'discussion',new.id,new.title,new.body WHERE new.archived=0
  ON CONFLICT(kind,entity_id) DO UPDATE SET title=excluded.title,body=excluded.body;
END;
CREATE TRIGGER IF NOT EXISTS search_discussions_delete AFTER DELETE ON discussions BEGIN
  DELETE FROM search_content WHERE kind='discussion' AND entity_id=old.id;
END;
INSERT OR IGNORE INTO search_content(project_id,kind,entity_id,title,body)
  SELECT project_id,'discussion',id,title,body FROM discussions WHERE archived=0;

CREATE TRIGGER IF NOT EXISTS search_comments_insert AFTER INSERT ON comments WHEN new.archived=0 BEGIN
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  VALUES(new.project_id,'comment',new.id,'',new.body);
END;
CREATE TRIGGER IF NOT EXISTS search_comments_update AFTER UPDATE OF body,archived ON comments BEGIN
  DELETE FROM search_content WHERE kind='comment' AND entity_id=new.id AND NOT (new.archived=0);
  INSERT INTO search_content(project_id,kind,entity_id,title,body)
  SELECT new.project_id,'comment',new.id,'',new.body WHERE new.archived=0
  ON CONFLICT(kind,entity_id) DO UPDATE SET title=excluded.title,body=excluded.body;
END;
CREATE TRIGGER IF NOT EXISTS search_comments_delete AFTER DELETE ON comments BEGIN
  DELETE FROM search_content WHERE kind='comment' AND entity_id=old.id;
END;
INSERT OR IGNORE INTO search_content(project_id,kind,entity_id,title,body)
  SELECT project_id,'comment',id,'',body FROM comments WHERE archived=0;
