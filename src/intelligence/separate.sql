ALTER TABLE intel_report ADD COLUMN saved_body TEXT;
ALTER TABLE intel_report ADD COLUMN pdf_hash TEXT REFERENCES research_files(hash);
CREATE TABLE intel_note_images(
    item TEXT NOT NULL REFERENCES intel_report(id),
    hash TEXT NOT NULL REFERENCES research_images(hash),
    PRIMARY KEY(item,hash)
);

INSERT INTO intel_note_images(item,hash)
    SELECT r.id,n.hash FROM intel_report r JOIN research_note_images n ON n.report=r.report;

UPDATE intel_report AS r SET
    title=COALESCE(NULLIF(trim(json_extract(l.meta,'$.title')),''),r.title),
    saved_body=l.analysis,
    pdf_hash=l.hash,
    report=NULL,
    state=CASE WHEN r.state='saved' AND l.deleted=1 THEN 'undone' ELSE r.state END
FROM research_reports l WHERE r.report=l.id;

DROP TRIGGER IF EXISTS intel_library_analysis_updated;
DELETE FROM intel_fts;
INSERT INTO intel_fts(item,title,body,terms)
    SELECT id,title,COALESCE(saved_body,body),meta FROM intel_report WHERE state IN ('saved','undone');
CREATE INDEX IF NOT EXISTS intel_pdf ON intel_report(pdf_hash) WHERE pdf_hash IS NOT NULL;
