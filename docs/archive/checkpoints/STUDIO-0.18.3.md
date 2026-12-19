# Studio 0.18.3 붙여넣기 재시도 체크포인트

| 단계 | 변경 파일 | 직접 검증한 결과 |
| --- | --- | --- |
| 취소 후 다시 붙여넣기 | `src/intelligence/{store,daily}.rs` | 동일 원문의 취소된 초안만 다시 열고 이전에 저장한 리포트의 ID를 유지합니다. Linux에서 첨부 원문으로 0.18.2 실패 재현, 취소 후 재시도, 전체 저장, 중복 없는 재열람을 확인했습니다. |
| 분류 정보와 차트 | `src/intelligence/import.rs`, `assets/rich-report/{report.js,chart-import.js}`, `tests/fixtures/ai-daily-research.md`, `scripts/verify-daily.cjs` | 실제 원문의 차트 6개와 표 5개를 오프라인으로 렌더링했습니다. 합성 테스트에서 제목·단위·여러 계열과 기존 인라인 코드 보존을 확인했습니다. |
| 배포 | `Cargo.toml`, `Cargo.lock`, `assets/app.rc`, 안내 및 검증 문서 | Windows x64 릴리스와 검증 기록을 포장합니다. |

남은 검증은 실제 Windows에서 클립보드와 WebView2를 함께 사용하는 흐름입니다. [검증 로그](../../intelligence/verification-0.18.3)
