# Spirepilot 런 코치

Slay the Spire 2의 손패·적 의도, 카드 보상, 상점, 지도, 휴식, 강화, 이벤트·고대인 선택을 비교하는 Rust + egui 데스크톱 코치입니다. 게임에 설치하는 C# 모드가 전투·카드 보상·상점·지도·이벤트·고대인·휴식·카드 선택·강화 화면에 가이드를 표시하고 게임 상태를 앱에 전달합니다. 전투에서는 앱을 열기 전에도 뽑을 카드의 남은 매수와 동료의 손패·HP·방어도·상태 효과를 확인할 수 있습니다. 실시간 추천에는 모델 프로필과 API 키가 필요합니다. 전투는 내 차례에 **연계 요청**을 누르면 AI가 카드 사용 순서와 대상을 제시합니다. 비전투 결정 화면에서는 선택지가 뜨면 자동으로 요청합니다. 앱을 닫으면 추천이 만료되고 모드의 로컬 정보와 상세 보기를 계속 사용할 수 있습니다.

## 설치

| 환경 | 배포 파일 |
| --- | --- |
| Windows x64 | `Spirepilot-Windows-x64-Setup.exe` |
| Apple Silicon Mac | `Spirepilot-macOS-arm64.zip` 안의 `Spirepilot.app` |

브리지 DLL과 매니페스트는 Windows와 macOS 실행 파일에 내장되어 있습니다. 게임 안에서 추천과 단축키를 사용하려면 브리지 1.4.0 이상이 필요합니다.

1. 게임을 종료하고 Spirepilot을 엽니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 열고 게임의 모드 사용 안내를 확인합니다. **실시간** 화면에서 연결 상태를 볼 수 있습니다. 설치 경로를 직접 지정하려면 `SPIREPILOT_GAME_DIR`을 Steam 게임 폴더로 설정합니다.

[최신 릴리스 다운로드](https://github.com/alphaorderly/Spirepilot/releases/latest) · [사용법과 데이터 이전](docs/llm-guide-setup.md)

## 소스에서 실행

```sh
cargo run --release --locked
```

Windows x64에서는 MSVC Rust와 Windows SDK를, Apple Silicon에서는 기본 Rust 도구 체인과 Xcode Command Line Tools를 사용합니다. 배포 패키지는 Python 3.11 이상에서 `python scripts/package-native.py`로 만듭니다. Windows 설치본에는 NSIS 3이 필요합니다. `main`의 양쪽 빌드가 통과하면 GitHub Actions가 `Cargo.toml`의 버전으로 릴리스를 작성합니다. 같은 버전의 릴리스는 유지합니다.

| 수정 대상 | 위치 |
| --- | --- |
| 게임 내부 타입과 화면별 수집 · IL 분석 | `mods/SpirepilotBridge/src/Readers/` |
| 브리지 진입점, IPC 채널, 씬 인덱스 | `mods/SpirepilotBridge/src/Core/` |
| 게임 화면별 HUD · 전투 도크 · 덱 모달 · 위젯 | `mods/SpirepilotBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| 게임 설치 탐지, PCK 리소스, 브리지 연결 | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`) |
| 브리지↔HUD 와이어 프로토콜 및 표시 포맷 | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| 코치 엔진, 전투 시뮬레이터, 지도 분석, 공개 통계, AI | `src/coach/` (`combat/`, `map/`, `remote/`, `catalog.rs` 등) |
| 데스크톱 앱 UI (실시간 화면, 보상, 설정) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs` 등) |

공개 통계는 Spire Codex에서 받습니다. AI는 현재 게임 상태와 조회된 공개 통계를 참고합니다. 설정에서 플레이에 사용할 AI 프로필을 선택할 수 있습니다. 카드 그림과 유물 아이콘은 사용자의 게임 파일에서 읽습니다. 번들 영문 카드 목록은 개발 시 `node scripts/update-card-snapshot.cjs`로 갱신합니다. 정식 채널 데이터만 받으려면 `--release`를 붙입니다.

[게임 업데이트 대응 절차](docs/playtest-overlay-plan.md) · [오프라인 재생](docs/coach-evaluation.md)
