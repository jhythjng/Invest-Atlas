# Studio 0.18.1 글로벌 인텔리전스 체크포인트

| 작업 | 변경 파일 | 실행한 검증과 결과 |
| --- | --- | --- |
| 차트 어댑터 | `assets/rich-report/{chart-import.js,report.js,index.html,vendor/}`, `src/library/rich_report.rs` | `node --test tests/echarts_compat.test.cjs`에서 14개 통과. `scripts/verify-daily.cjs`에서 저장된 18건, 차트 7개와 블록 오류 격리 확인. `scripts/verify-rich-report.cjs`에서 기존 내장 모드·독립 열람의 차트와 PDF 확인. |
| 저장 목록·열람 삭제 | `src/intelligence/{daily,view,store,mod}.rs`, `src/deletion.rs`, `src/library/store.rs` | 단위·통합 테스트 116개 통과, 기본 제외 5개. Linux 앱에서 목록 삭제 취소, 열람의 삭제 확정, 휴지통에서 원문·이력 복원 확인. |
| 포장·호환성 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, 업데이트·검증 안내 | 포맷·Clippy와 0.2.0 작업 공간·백업 검사 통과. `scripts/build-windows-cross.sh`에서 Windows x64 릴리스와 WebView2 로더 생성 및 내장 자산 확인. |

실제 Windows에서 실행과 WebView2의 차트 표시를 이어서 검증할 수 있다. 사용자 입력의 원본은 제공되지 않아 재현에는 합성 장문을 사용했다. [검증 로그](../../intelligence/verification-0.18.1)
