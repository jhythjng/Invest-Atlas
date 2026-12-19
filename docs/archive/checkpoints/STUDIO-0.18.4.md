# Studio 0.18.4 휴지통 메뉴 제거 체크포인트

| 단계 | 변경 파일 | 검증 |
| --- | --- | --- |
| 휴지통 메뉴 | `src/{ui,workspace,settings,writing}.rs`, `src/intelligence/{daily,view}.rs`, `src/library/{view,views}.rs` | Linux 화면과 기존 휴지통 필터의 호환성을 검증했습니다. |
| 삭제 취소 | `src/deletion.rs`, `src/app.rs`, `src/database.rs`, `src/library/store.rs` | 실제 앱에서 리포트 삭제 취소 및 원문 보존을 확인했습니다. 기록·리포트·백업 원본과 이력에 대한 Rust 테스트를 통과했습니다. |
| 배포 | 버전과 도움말, `scripts/build-windows-cross.sh` 및 `scripts/package-windows.sh` 사용 | Windows x64 PE 교차 빌드와 ZIP 검증. |

실제 Windows 실행은 미검증입니다. 기존 삭제 표시와 저장 내용을 유지합니다. [로그](../../intelligence/verification-0.18.4)
