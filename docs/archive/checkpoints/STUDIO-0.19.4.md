# 0.19.4 리포트 목록 열 통일

| 단계 | 변경 파일 | 확인 항목 |
| --- | --- | --- |
| 목록 배치 | `src/writing/report_list.rs`, `src/telegram/view.rs`, `src/intelligence/daily.rs`, `src/library/surface.rs`, `src/library/view.rs` | 세 메뉴 모두 날짜, 제목, 작성자, 출처 순서. 라이브러리 기본 테이블에서도 작성자와 출처 표시. |
| 기존 리포트 데이터 | `src/telegram/store.rs`, `src/intelligence/store.rs`, `src/library/store.rs` | 작성자와 채널, 참조처, 기관 표시. 누락 필드는 대시로 표시. 스키마 8 사용. |
| 릴리스 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc` | Rust·Linux 검증, Windows x64 교차 빌드와 패키지 무결성. 실제 Windows 실행은 별도 검증. |

[검증 로그](../workstation/verification-0.19.4) · [화면](../../workstation/screens-0.19.4)
