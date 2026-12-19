CREATE TABLE IF NOT EXISTS intel_source(
    id TEXT PRIMARY KEY, digest TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
    original TEXT NOT NULL, external_id TEXT NOT NULL DEFAULT '', created TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS intel_report(
    id TEXT PRIMARY KEY, source TEXT NOT NULL REFERENCES intel_source(id), ordinal INTEGER NOT NULL,
    report TEXT REFERENCES research_reports(id), title TEXT NOT NULL, body TEXT NOT NULL, meta TEXT NOT NULL CHECK(json_valid(meta)),
    digest TEXT NOT NULL, external_id TEXT NOT NULL DEFAULT '', error TEXT NOT NULL DEFAULT '',
    state TEXT NOT NULL DEFAULT 'draft' CHECK(state IN ('draft','saved','undone','discarded')),
    imported TEXT NOT NULL, occurred TEXT NOT NULL DEFAULT '', published TEXT NOT NULL DEFAULT '', analyzed TEXT NOT NULL DEFAULT '',
    region TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT '', provider TEXT NOT NULL DEFAULT '',
    impact TEXT NOT NULL DEFAULT '', importance INTEGER, confidence INTEGER, relevance INTEGER,
    unread INTEGER NOT NULL DEFAULT 1, flagged INTEGER NOT NULL DEFAULT 0,
    bookmarked INTEGER NOT NULL DEFAULT 0, user_note TEXT NOT NULL DEFAULT '',
    event_key TEXT NOT NULL DEFAULT '', UNIQUE(source, ordinal)
);
CREATE UNIQUE INDEX IF NOT EXISTS intel_saved_digest ON intel_report(digest) WHERE state='saved';
CREATE UNIQUE INDEX IF NOT EXISTS intel_saved_external ON intel_report(external_id) WHERE state='saved' AND external_id<>'';
CREATE INDEX IF NOT EXISTS intel_report_state_date ON intel_report(state, imported DESC);
CREATE INDEX IF NOT EXISTS intel_report_event ON intel_report(event_key) WHERE event_key<>'';
CREATE INDEX IF NOT EXISTS intel_report_target ON intel_report(report);
CREATE VIRTUAL TABLE IF NOT EXISTS intel_fts USING fts5(item UNINDEXED, title, body, terms, tokenize='trigram');
CREATE TABLE IF NOT EXISTS intel_industry(
    path TEXT PRIMARY KEY COLLATE NOCASE, CHECK(length(path)>0)
);
CREATE TABLE IF NOT EXISTS intel_company(
    id TEXT PRIMARY KEY, identity TEXT NOT NULL UNIQUE, name TEXT NOT NULL, region TEXT NOT NULL DEFAULT '',
    exchange TEXT NOT NULL DEFAULT '', ticker TEXT NOT NULL DEFAULT '', legal_id TEXT NOT NULL DEFAULT '',
    aliases TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(aliases)), stock TEXT REFERENCES stocks(id),
    tier INTEGER NOT NULL DEFAULT 4 CHECK(tier IN (3,4))
);
CREATE UNIQUE INDEX IF NOT EXISTS intel_company_market ON intel_company(exchange,ticker) WHERE exchange<>'' AND ticker<>'';
CREATE UNIQUE INDEX IF NOT EXISTS intel_company_legal ON intel_company(legal_id) WHERE legal_id<>'';
CREATE UNIQUE INDEX IF NOT EXISTS intel_company_stock ON intel_company(stock) WHERE stock IS NOT NULL;
CREATE TABLE IF NOT EXISTS intel_company_industry(
    company TEXT NOT NULL REFERENCES intel_company(id), path TEXT NOT NULL REFERENCES intel_industry(path) ON UPDATE CASCADE,
    PRIMARY KEY(company,path)
);
CREATE TABLE IF NOT EXISTS intel_report_company(
    item TEXT NOT NULL REFERENCES intel_report(id), company TEXT NOT NULL REFERENCES intel_company(id),
    exposure TEXT NOT NULL DEFAULT '', PRIMARY KEY(item,company)
);
CREATE INDEX IF NOT EXISTS intel_company_reports ON intel_report_company(company,item);
CREATE TABLE IF NOT EXISTS intel_report_industry(
    item TEXT NOT NULL REFERENCES intel_report(id), path TEXT NOT NULL REFERENCES intel_industry(path) ON UPDATE CASCADE,
    PRIMARY KEY(item,path)
);
CREATE INDEX IF NOT EXISTS intel_industry_reports ON intel_report_industry(path,item);
CREATE TABLE IF NOT EXISTS intel_discovery(
    company TEXT PRIMARY KEY REFERENCES intel_company(id), item TEXT REFERENCES intel_report(id),
    status TEXT NOT NULL DEFAULT '발굴', details TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(details)),
    created TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS intel_relation(
    subject TEXT NOT NULL REFERENCES intel_company(id), object TEXT NOT NULL REFERENCES intel_company(id),
    kind TEXT NOT NULL, item TEXT NOT NULL REFERENCES intel_report(id), note TEXT NOT NULL DEFAULT '',
    PRIMARY KEY(subject,object,kind,item)
);
CREATE TABLE IF NOT EXISTS intel_estimate(
    id INTEGER PRIMARY KEY, item TEXT NOT NULL REFERENCES intel_report(id), company TEXT REFERENCES intel_company(id),
    industry TEXT REFERENCES intel_industry(path) ON UPDATE CASCADE,
    metric TEXT NOT NULL, period TEXT NOT NULL, observed TEXT NOT NULL, currency TEXT NOT NULL,
    unit TEXT NOT NULL, basis TEXT NOT NULL, kind TEXT NOT NULL, origin TEXT NOT NULL, source TEXT NOT NULL,
    value REAL NOT NULL, verified INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS intel_estimate_series ON intel_estimate(company,industry,metric,period,observed);
CREATE TABLE IF NOT EXISTS intel_thesis(
    item TEXT NOT NULL REFERENCES intel_report(id), thesis TEXT NOT NULL REFERENCES documents(id),
    ai TEXT NOT NULL, user TEXT NOT NULL DEFAULT '', reason TEXT NOT NULL DEFAULT '', confirmed INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(item,thesis)
);
CREATE TABLE IF NOT EXISTS intel_document(
    item TEXT NOT NULL REFERENCES intel_report(id), document TEXT NOT NULL REFERENCES documents(id),
    PRIMARY KEY(item,document)
);
CREATE TABLE IF NOT EXISTS intel_history(
    id INTEGER PRIMARY KEY, item TEXT NOT NULL REFERENCES intel_report(id),
    action TEXT NOT NULL, at TEXT NOT NULL, details TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS intel_history_item ON intel_history(item,id DESC);

CREATE TRIGGER IF NOT EXISTS intel_library_analysis_updated AFTER UPDATE OF analysis,meta ON research_reports
WHEN EXISTS (SELECT 1 FROM intel_report WHERE report=new.id)
BEGIN
    DELETE FROM intel_fts WHERE item IN (SELECT id FROM intel_report WHERE report=new.id);
    INSERT INTO intel_fts(item,title,body,terms)
        SELECT r.id,COALESCE(json_extract(new.meta,'$.title'),r.title),new.analysis,r.meta
        FROM intel_report r WHERE r.report=new.id;
END;
