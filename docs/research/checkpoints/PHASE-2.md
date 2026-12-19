# Phase 2 · 분석 검토와 PDF 읽기

`src/library/analysis.rs`, `view.rs`, `pdf.rs`, `reader.rs`, `docs/research/prompts`, `docs/research/schema.json`에 Markdown과 JSON 검토, 필드별 승인, 버전 저장, 백그라운드 페이지 렌더링과 PDF 본문 색인을 추가했다. PDFium x64 Windows/Linux 바이너리와 고지문은 `assets/pdfium`에 있다.

`structured_proposals_notes_and_consensus`, `report_links_citations_backup_and_corruption`, `import_100_pdfs_and_background_reader`가 통과했다. 잘못된 JSON과 PDF를 거절하고, HTML 스크립트 제거와 HTML 표 변환, 긴 한국어 Markdown, 실제 PDF 페이지·텍스트·북마크를 확인했다. 다음 항목은 기업·포트폴리오 내 열기와 인용 역참조였다.
