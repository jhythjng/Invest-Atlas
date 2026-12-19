# Windows 빌드 내려받기

푸시하면 GitHub Actions의 **Build Windows EXE**가 Windows용 exe를 빌드하고, 실행 화면 아래 **Artifacts**에 `InvestmentAtlas-Windows-x64-<커밋>` ZIP으로 올립니다. `build` 작업 로그의 `Hash :` 줄이 그 exe의 SHA-256입니다. 포맷·Clippy·테스트는 같은 실행의 `checks` 작업이 동시에 돌리므로, exe를 쓰기 전에 실행 전체가 성공했는지도 봅니다. [워크플로](../../.github/workflows/build-windows.yml)

## 크롬이 "위험한 다운로드가 차단됨"으로 막을 때

크롬이 ZIP을 **위험한 다운로드가 차단됨 · 위험한 파일입니다**로 막고 **기록에서 삭제**만 보이는 경우가 있습니다. 원인은 파일 내용이 아니라 GitHub가 그 ZIP을 올려 둔 저장 서버였습니다. GitHub는 빌드 파일을 `productionresultssa<번호>.blob.core.windows.net` 여러 대 중 한 곳에 두는데, 크롬(Google Safe Browsing)은 그중 `productionresultssa15`에서 내려오는 ZIP만 막았습니다.

2026-12-12에 확인한 기록입니다.

| 빌드 | 코드 시점 | 저장 서버 | 크롬 |
| --- | --- | --- | --- |
| 69bca1b | 12-09 | sa15 | 막힘 |
| cbbc78f | 12-11 | sa5 | 받아짐 |
| 23c8b72 | 12-11 | sa12 | 받아짐 |
| ca8faa8 | 12-12 | sa12 | 받아짐 |
| 0bd8a68 | 12-12 | sa15 | 막힘 |
| aab96c4 (푸시 실행, 재실행 포함) | 12-12 | sa15 | 막힘 |
| aab96c4 (새 수동 실행) | 12-12 | sa12 | 받아짐 |

- 코드 시점과 관계없이 sa15의 빌드만 막혔고, 같은 코드(aab96c4)도 다른 서버에 올라가니 받아졌습니다.
- ca8faa8과 0bd8a68은 화면 배치 두 곳만 다릅니다. ZIP 안 파일 6개, `WebView2Loader.dll`, exe의 머리 정보와 쓰는 Windows DLL 목록이 같고 exe 크기만 3KB 다릅니다.
- Google 투명성 보고서로 조회하면 sa15를 포함한 서버 모두 사이트 단위로는 "위험 없음"이라, 왜 sa15만 막는지는 알 수 없습니다. 나중에 풀리거나 다른 서버가 막힐 수도 있습니다.
- 같은 실행을 **Re-run**하면 같은 서버에 다시 올라갑니다(aab96c4 재실행도 sa15). 새 실행은 수동 실행을 포함해 다른 서버에 배정될 수 있습니다.

## CI가 저절로 하는 일

빌드가 끝나면 `download-server` 작업이 이어서 돕니다.

1. 빌드 파일이 올라간 저장 서버 이름을 실행 요약에 `다운로드 서버: …`로 적습니다.
2. 그 서버가 워크플로의 `BLOCKED_HOSTS`에 있으면 같은 커밋을 새로 빌드하는 실행(`Build Windows EXE · <커밋> 다시 빌드`)을 시작하고, 막히는 쪽 실행의 파일은 지웁니다. 막힌 실행 화면 위쪽 경고가 새 실행을 안내합니다.
3. 다시 빌드는 `MAX_REROLL`(3번)까지만 합니다. 그래도 막히는 서버면 파일을 남기고 경고만 합니다.

- 새 실행은 같은 브랜치(또는 태그)에서 `sha` 입력으로 원래 커밋을 빌드하므로, 그사이 다른 푸시가 있어도 같은 코드를 빌드합니다. 태그 푸시의 Release는 다시 만들지 않습니다.
- `actions: write` 권한은 이 작업에만 있습니다. 외부 크레이트의 빌드 스크립트가 도는 빌드 작업에는 주지 않습니다.
- 서버를 확인하지 못하거나 새 실행을 시작하지 못해도 빌드는 성공으로 남고 경고만 합니다. 새 실행을 시작하지 못하면 파일도 지우지 않습니다.

## 그래도 막히면

1. 막힌 실행의 요약에서 `다운로드 서버`를 봅니다.
2. 받아지는 빌드와 막히는 빌드의 서버를 비교합니다. 지난 빌드의 서버는 아래처럼 확인합니다. 두 번째 명령은 주소에 붙는 서명을 출력하지 않고 서버 이름만 남깁니다.

```bash
gh api repos/jhythjng/invest-atlas/actions/runs/<실행 번호>/artifacts -q '.artifacts[].id'
```

```bash
curl -s -o /dev/null -w '%{redirect_url}\n' -H "Authorization: Bearer $(gh auth token)" https://api.github.com/repos/jhythjng/invest-atlas/actions/artifacts/<파일 번호>/zip | cut -d/ -f3
```

3. 막히는 서버가 새로 보이면 워크플로의 `BLOCKED_HOSTS`에 한 줄로 더하고, 위 기록 표에 근거를 남깁니다. 막힘이 풀린 것을 확인하면 뺍니다.
4. 당장 필요한 파일은 Actions에서 **Build Windows EXE → Run workflow**로 새로 빌드하거나, 크롬을 거치지 않는 `gh run download`로 받습니다. 받은 exe는 `Get-FileHash` 결과를 실행 로그의 `Hash :` 값과 맞춰 봅니다. 크롬의 보호 기능은 끄지 않습니다.

## 근본 해결

exe에 코드 서명이 없어서, 크롬은 매 빌드를 평판 없는 새 파일로 판정합니다. 서명 인증서나 서명 서비스를 마련하면 CI에서 서명하도록 바꿀 수 있습니다. 비용과 본인 확인이 필요해 아직 하지 않았습니다.
