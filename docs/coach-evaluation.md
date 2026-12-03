# 오프라인 재생

`--replay`는 게임 브리지가 기록한 `~/.spiresmith/bridge-v1.json` 복사본을 실제 데스크톱 앱에 표시합니다. 임시 프로필에서 원래 선택지와 게임 상태를 확인할 수 있습니다. 리플레이에서는 추천과 네트워크 요청이 꺼집니다.

```sh
cargo run --release --locked -- --replay /path/to/bridge-v1.json
```

패키지 확인에는 `python scripts/smoke-native.py out/Spiresmith-Windows-x64-Setup.exe` 또는 macOS ZIP 경로를 사용합니다. 이 명령은 배포본에서 내장 브리지를 임시 게임 폴더에 설치하고, 임시 브리지 스냅샷으로 실행 파일을 열어 실시간 화면에 네 가지 보상 선택지가 표시되고 추천 오버레이가 닫혀 있는지 확인하고 종료합니다.
