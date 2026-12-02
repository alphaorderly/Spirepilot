# Spiresmith 런 코치

Slay the Spire 2의 손패·적 의도, 카드 보상, 상점, 지도, 휴식, 강화, 이벤트·고대인 선택을 비교하는 Rust + egui 데스크톱 코치입니다. 게임 상태는 Spiresmith의 읽기 전용 C# 모드에서 받습니다. 로컬 추천에는 계정이나 API 키가 필요 없습니다.

## 설치

| 환경 | 배포 파일 |
| --- | --- |
| Windows x64 | `Spiresmith-Windows-x64-Setup.exe` |
| Apple Silicon Mac | `Spiresmith-macOS-arm64.zip` 안의 `Spiresmith.app` |

브리지 DLL과 매니페스트는 Windows와 macOS 실행 파일에 내장되어 있습니다.

1. 게임을 종료하고 Spiresmith를 엽니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 열고 게임의 모드 사용 안내를 확인합니다. **실시간** 화면에서 연결 상태를 볼 수 있습니다. 설치 경로를 직접 지정하려면 `SPIRESMITH_GAME_DIR`을 Steam 게임 폴더로 설정합니다.

[최신 릴리스 다운로드](https://github.com/alphaorderly/Spiresmith/releases/latest) · [사용법과 데이터 이전](docs/llm-guide-setup.md)

## 소스에서 실행

```sh
cargo run --release --locked
```

Windows x64에서는 MSVC Rust와 Windows SDK를, Apple Silicon에서는 기본 Rust 도구 체인과 Xcode Command Line Tools를 사용합니다. 배포 패키지는 Python 3.11 이상에서 `python scripts/package-native.py`로 만듭니다. Windows 설치본에는 NSIS 3이 필요합니다. `main`의 양쪽 빌드가 통과하면 GitHub Actions가 `Cargo.toml`의 버전으로 릴리스를 작성합니다. 같은 버전의 릴리스는 유지합니다.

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

## 이미지 생성 도구 (개발용)

`tools/openai-image-mcp/`는 OpenAI API로 그림을 만드는 로컬 MCP 서버입니다. OpenAI 공식 `openai` 패키지와 MCP 공식 SDK만 사용하며, 프로젝트 루트의 `.mcp.json`으로 이 프로젝트의 Claude Code 세션에만 등록됩니다. 앱 빌드에는 포함되지 않습니다.

```sh
cd tools/openai-image-mcp && npm install && cd ../..
node tools/openai-image-mcp/set-key.mjs           # API 키 입력(화면에 표시되지 않음), OpenAI에서 확인 후 저장
node tools/openai-image-mcp/set-key.mjs --check   # 저장된 키 확인
node tools/openai-image-mcp/set-key.mjs --remove  # 저장된 키 삭제
```

키는 Windows 자격 증명 관리자에 `Spiresmith/OpenAI API key`로 저장되고, 설정 파일이나 환경 변수에는 남지 않습니다. OpenAI가 거절한 키는 저장하지 않습니다. 서버는 `image_models`(무료)와 `generate_image`(호출마다 과금) 두 도구를 제공하고, 그림은 프로젝트 폴더 안에만 저장합니다. 결과물은 git에서 제외되는 `.local/art/` 아래에 두는 것을 권장합니다.
