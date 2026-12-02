# 오프라인 재생

`--replay`는 브리지 스냅샷을 실제 데스크톱 앱에 표시합니다. 임시 프로필로 열리며 모델 호출 없이 사용할 수 있습니다.

```sh
cargo run --release --locked -- --replay tests/replays/reward.json
cargo run --release --locked -- --evaluate tests/replays/decisions.json
```

두 번째 명령은 기존 보상 40건, 덱을 바꾼 12건 및 덱 균형·유물·이벤트·상점·고대인 시나리오 9건을 현재 Rust 추천 엔진에 넣습니다. 평가용 선택 기준은 게임 입력과 분리되어 있습니다. 결과는 그룹별 사례 수, 비교 기준이 있는 수, 일치한 선택 수, 판단을 보류한 수입니다. 과거 모델과의 일치도는 플레이 승률을 뜻하지 않습니다. 잠긴 선택지를 반환하면 해당 사례 ID와 함께 실패합니다.

패키지 확인에는 `python scripts/smoke-native.py out/Spiresmith-Windows-x64-Setup.exe` 또는 macOS ZIP 경로를 사용합니다. 이 명령은 배포본에서 내장 브리지를 임시 게임 폴더에 설치하고, 실행 파일을 열어 egui 오버레이에 카드 보상이 표시되는지 확인하고 종료합니다.
