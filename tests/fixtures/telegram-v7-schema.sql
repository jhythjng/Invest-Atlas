CREATE TABLE IF NOT EXISTS tg_channels(
    key TEXT PRIMARY KEY, telegram_id INTEGER NOT NULL, name TEXT, username TEXT, kind TEXT NOT NULL,
    industry TEXT NOT NULL DEFAULT '', favorite INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1, retention_scope TEXT NOT NULL DEFAULT '',
    imported_at INTEGER NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tg_import_jobs(
    id INTEGER PRIMARY KEY, filename TEXT NOT NULL, digest TEXT, options TEXT NOT NULL,
    started INTEGER NOT NULL, finished INTEGER, scanned INTEGER NOT NULL DEFAULT 0,
    added INTEGER NOT NULL DEFAULT 0, updated INTEGER NOT NULL DEFAULT 0,
    duplicate INTEGER NOT NULL DEFAULT 0, failed INTEGER NOT NULL DEFAULT 0,
    skipped INTEGER NOT NULL DEFAULT 0, undated INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL, notices TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(notices))
);
CREATE INDEX IF NOT EXISTS tg_completed_digest ON tg_import_jobs(digest,options) WHERE status='complete';
CREATE TABLE IF NOT EXISTS tg_messages(
    id INTEGER PRIMARY KEY AUTOINCREMENT, channel TEXT NOT NULL REFERENCES tg_channels,
    telegram_id INTEGER NOT NULL, published INTEGER, edited INTEGER, imported INTEGER NOT NULL,
    original_text TEXT NOT NULL, text TEXT NOT NULL, formatting TEXT NOT NULL CHECK(json_valid(formatting)),
    raw TEXT NOT NULL CHECK(json_valid(raw)), raw_hash TEXT NOT NULL, content_hash TEXT,
    source_url TEXT, forwarded_from TEXT, author TEXT, reply_to INTEGER,
    unread INTEGER NOT NULL DEFAULT 1, starred INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '', classified INTEGER NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0, UNIQUE(channel,telegram_id)
);
CREATE INDEX IF NOT EXISTS tg_date ON tg_messages(deleted,published DESC,id DESC);
CREATE INDEX IF NOT EXISTS tg_channel_date ON tg_messages(channel,deleted,published DESC,id DESC);
CREATE INDEX IF NOT EXISTS tg_hash ON tg_messages(content_hash) WHERE deleted=0;
CREATE TABLE IF NOT EXISTS tg_message_revisions(
    message INTEGER NOT NULL REFERENCES tg_messages ON DELETE CASCADE,
    raw_hash TEXT NOT NULL, raw TEXT NOT NULL CHECK(json_valid(raw)), saved_at INTEGER NOT NULL,
    PRIMARY KEY(message,raw_hash)
);
CREATE TABLE IF NOT EXISTS tg_message_assets(
    message INTEGER NOT NULL REFERENCES tg_messages ON DELETE CASCADE,
    kind TEXT NOT NULL, path TEXT NOT NULL, hash TEXT, size INTEGER, present INTEGER NOT NULL,
    PRIMARY KEY(message,kind,path)
);
CREATE TABLE IF NOT EXISTS tg_message_links(
    message INTEGER NOT NULL REFERENCES tg_messages ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('stock','industry','report','document','intel')),
    target TEXT NOT NULL, method TEXT NOT NULL DEFAULT 'manual', reviewed INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY(message,kind,target)
);
CREATE INDEX IF NOT EXISTS tg_link_reverse ON tg_message_links(kind,target,message);
CREATE TABLE IF NOT EXISTS tg_processing_permissions(
    id INTEGER PRIMARY KEY, channel TEXT NOT NULL REFERENCES tg_channels,
    message INTEGER REFERENCES tg_messages ON DELETE CASCADE, purpose TEXT NOT NULL CHECK(purpose='ai'),
    basis TEXT NOT NULL, scope TEXT NOT NULL,
    confirmed INTEGER NOT NULL, expires INTEGER, revoked INTEGER
);
CREATE INDEX IF NOT EXISTS tg_permission_scope ON tg_processing_permissions(channel,message,purpose);
CREATE VIRTUAL TABLE IF NOT EXISTS tg_search USING fts5(text,note,tags,content='tg_messages',content_rowid='id',tokenize='trigram');
CREATE TRIGGER IF NOT EXISTS tg_search_insert AFTER INSERT ON tg_messages BEGIN
    INSERT INTO tg_search(rowid,text,note,tags) VALUES(new.id,new.text,new.note,new.tags);
END;
CREATE TRIGGER IF NOT EXISTS tg_search_delete AFTER DELETE ON tg_messages BEGIN
    INSERT INTO tg_search(tg_search,rowid,text,note,tags) VALUES('delete',old.id,old.text,old.note,old.tags);
END;
CREATE TRIGGER IF NOT EXISTS tg_search_update AFTER UPDATE OF text,note,tags ON tg_messages
WHEN old.text!=new.text OR old.note!=new.note OR old.tags!=new.tags BEGIN
    INSERT INTO tg_search(tg_search,rowid,text,note,tags) VALUES('delete',old.id,old.text,old.note,old.tags);
    INSERT INTO tg_search(rowid,text,note,tags) VALUES(new.id,new.text,new.note,new.tags);
END;
CREATE TABLE IF NOT EXISTS tg_ai_usage(
    id INTEGER PRIMARY KEY, started INTEGER NOT NULL, model TEXT NOT NULL,
    input_tokens INTEGER, output_tokens INTEGER, estimated_cost REAL, status TEXT NOT NULL
);
