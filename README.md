# Spiresmith 런 코치

Slay the Spire 2의 손패·적 의도, 카드 보상, 상점, 지도, 휴식, 강화, 이벤트·고대인 선택을 비교하는 Rust + egui 데스크톱 코치입니다. 게임 상태는 Spiresmith의 읽기 전용 C# 모드에서 받습니다. 로컬 추천에는 계정이나 API 키가 필요 없습니다.

## 설치

| 환경 | 배포 파일 |
| --- | --- |
| Windows x64 | `Spiresmith-Windows-x64-Setup.exe` 또는 휴대용 `Spiresmith-Windows-x64.zip` |
| Apple Silicon Mac | `Spiresmith-macOS-arm64.zip` 안의 `Spiresmith.app` |
| 브리지만 수동 설치 | `SpiresmithBridge-1.0.0.zip`을 게임의 `mods` 폴더에 풀기 |

1. 게임을 종료하고 Spiresmith를 엽니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 열고 게임의 모드 사용 안내를 확인합니다. **실시간** 화면에서 연결 상태를 볼 수 있습니다. 설치 경로를 직접 지정하려면 `SPIRESMITH_GAME_DIR`을 Steam 게임 폴더로 설정합니다.

[빌드 다운로드](https://github.com/alphaorderly/Spiresmith/actions/workflows/build.yml) · [사용법과 데이터 이전](docs/llm-guide-setup.md)

## 소스에서 실행

```sh
cargo run --release --locked
```

Windows x64에서는 MSVC Rust와 Windows SDK를, Apple Silicon에서는 기본 Rust 도구 체인과 Xcode Command Line Tools를 사용합니다. 배포 패키지는 Python 3.11 이상에서 `python scripts/package-native.py`로 만듭니다. Windows 설치본에는 NSIS 3이 필요하며 `--portable-only`로 ZIP만 만들 수도 있습니다. 배포용 브리지 DLL과 매니페스트는 저장소에 포함되어 있습니다.

| 수정 대상 | 위치 |
| --- | --- |
| 게임 내부 타입과 화면별 수집 | `mods/SpiresmithBridge/src/Readers/` |
| 브리지 연결, 게임 설치 및 저장 파일 탐색 | `src/bridge.rs`, `src/game.rs` |
| 전투·보상·지도·상점·이벤트·휴식 추천 | `src/coach/decision/` |
| 공개 통계, AI, 프로필, 복기 | `src/coach/` |
| 오버레이, 창 추적, 단축키 | `src/desktop/` |
| 설치된 게임의 PCK 리소스 | `src/art.rs` |

공개 통계는 Spire Codex에서 받습니다. 앱은 로컬 추천을 먼저 표시하며 설정에서 실시간·복기용 AI 프로필을 따로 선택할 수 있습니다. 카드 그림과 유물 아이콘은 사용자의 게임 파일에서 읽습니다. 번들 영문 카드 목록은 개발 시 `node scripts/update-card-snapshot.cjs`로 갱신합니다. 정식 채널 데이터만 받으려면 `--release`를 붙입니다.

[게임 업데이트 대응 절차](docs/playtest-overlay-plan.md) · [오프라인 재생](docs/coach-evaluation.md)
