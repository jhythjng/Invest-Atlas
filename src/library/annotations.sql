CREATE TABLE research_annotations (
    id TEXT PRIMARY KEY,
    report_id TEXT NOT NULL REFERENCES research_reports(id),
    page INTEGER NOT NULL CHECK (page >= 1),
    kind TEXT NOT NULL CHECK (kind IN ('bookmark', 'highlight', 'note')),
    text TEXT NOT NULL,
    created TEXT NOT NULL
);
CREATE INDEX research_annotations_report ON research_annotations(report_id,page,id);
INSERT INTO schema_migrations VALUES(3,strftime('%Y-%m-%dT%H:%M:%fZ','now'));
PRAGMA user_version=3;
