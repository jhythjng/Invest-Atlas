# Windows 업데이트 및 백업

1. 기존 앱의 **설정 및 백업**에서 작업 공간 전체 백업을 만들고 종료하세요.
2. 배포 ZIP을 새 폴더에 풀고 `InvestmentAtlas.exe`를 실행하세요. `WebView2Loader.dll`은 같은 폴더에 둡니다.
3. 기존 작업 공간을 열고 투자 일기, 리포트와 첨부를 확인하세요.

0.32.2은 SQLite 스키마 8과 기존 백업 형식을 사용합니다. 일반 모드는 `%LOCALAPPDATA%\InvestmentAtlas`에 저장됩니다. 기존 휴대용 모드에서는 `portable.txt`와 `data` 폴더를 보존하세요. 다른 작업 공간을 시험하려면 `InvestmentAtlas.exe --data-dir "D:\AtlasTest"`처럼 별도 폴더를 지정하세요.

[사용자 매뉴얼](docs/workstation/MANUAL.md)
