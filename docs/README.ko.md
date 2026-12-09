[English](../README.md) · 한국어

![Spire Visor 브라스 전술 바이저, 슬레이트 카드, 접힌 첨탑 지도 오브젝트](images/hero.webp)

# Spire Visor

Windows와 macOS에서 동작하는 Slay the Spire 2용 로컬 강화학습 런 코치 및 읽기 전용 인게임 HUD 오버레이입니다.

[**최신 릴리스 다운로드**](https://github.com/spire-visor/spire-visor/releases/latest) · [소스에서 빌드](#소스에서-빌드) · `Windows x64 / macOS arm64` · `Rust + C# 브리지` · `affects_gameplay: false`

## 개요

Spire Visor는 API 키 없이 로컬 신경망으로 전투 연계, 카드 보상, 지도 경로, 상점, 이벤트, 고대인, 휴식, 강화, 다중 선택 화면을 분석합니다. 읽기 전용 C# 브리지 모드가 게임 안에 카드 사용 순서, 대상 표시, 상단 바 실시간 승률, 드로우·버린 더미 트래커, 적 행동 패턴, 협동전 동료 상태를 표시합니다.

![Ironclad 전투 턴 플랜, 상단 바 승률, 적 패턴, 덱 상태를 보여주는 Spire Visor 데스크톱 앱](images/preview-desktop.svg)

## 주요 기능

| 영역 | 내용 |
| --- | --- |
| 로컬 RL 엔진 | 내장 순수 Rust **Spire Mentor**(`즉시`, `표준`, `정밀` 정직한 PIMC MCTS)와 선택형 **SpireNet v2.2** 체크포인트(상태 가치 `V`, 전투 후 예상 HP, 예상 도달 층수) 중 선택합니다. RNG 시드나 뽑을 카드 순서를 엿보지 않습니다. |
| 인게임 HUD 오버레이 | 게임 팔레트에 맞춘 9-patch 패널, 전투 순서 표시, 킬각 판별, 상단 바 실시간 승률, 통합 덱 인스펙터, 적 패턴 인텔, 비전투 다중 선택(`maxSelect`) 전체 추천을 제공합니다. |
| 협동전 지원 | 멀티플레이에서 동료의 덱, 유물, 포션, 실시간 HP/방어도를 추적하며, 솔로 RL이 적용되지 않는 협동전 비전투 화면에서는 선택적으로 자동 LLM 추천을 켤 수 있습니다. |
| 수동 AI 설명 | 솔로 플레이에서는 LLM을 자동 호출하지 않습니다. <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd>(macOS <kbd>Option</kbd>+<kbd>Shift</kbd>+<kbd>R</kbd>) 또는 **AI 설명** 버튼으로 RL 선택의 자연어 근거를 확인할 수 있습니다. |
| Spire Codex 보조 통계 | 공개 선택률·구매율, 관측 승률, 승률 차이(`ΔWR`)와 사용자 커스텀 티어팩을 RL 추천을 덮어쓰지 않는 보조 자료로 함께 표시합니다. |
| 업데이트 및 진단 | `.e2ew`/`.pt` 가중치의 SHA-256 검증 및 `.prev` 롤백, `spire-visor/spire-visor` 기반 앱 내 자동 업데이트, 설정 화면 내 실시간 로그 뷰어를 제공합니다. |

## 로컬 RL 엔진

| 엔진 | 런타임 | 강점 | 가중치 관리 |
| --- | --- | --- | --- |
| Spire Mentor (기본) | 인프로세스 순수 Rust (`GPU 0%`, Python/ONNX 불필요) | `3.69–6.76 ms` 즉시 판단 및 `13.42 ms` 240-sim PIMC MCTS로 모든 솔로 화면 지원 | `tfriedel/spire-mentor` `.e2ew` 자동 동기화 (SHA-256 검증, `.prev` 롤백) |
| SpireNet v2.2 (선택) | 관리형 로컬 Python 사이드카 (CPU / CUDA / MPS) | 고승률 v2.2 캐릭터별 체크포인트, 상태 가치 `V`, 전투 후 예상 HP, 도달 층수 추정 | `YuuLuo/spirenet` 캐릭터별 `.pt` 다운로드(SHA-256 검증) 또는 기존 로컬 SpireAdvisor 모델 폴더 읽기 전용 공유 |

## 추론 자원 벤치마크

**Apple M5 Pro**(18코어 CPU, 24 GB RAM, macOS arm64, 배치 크기 1)에서 측정했습니다. Spire Mentor는 `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`로, SpireNet v2.2(`IRONCLAD-s49r4-h18-v97070-ema.pt`, 78.0 MB, 8-layer `d_model=384`, Python 3.12.15, PyTorch 2.15.0)는 게임 없이 `advisor_server.py` 로컬 TCP 왕복으로 측정했습니다(덱 22장·유물 8개·맵 60노드 중반 런 기준, 워크로드당 warm-up 15회 + 본 측정 80회).

![Apple M5 Pro에서 Spire Mentor 순수 Rust와 SpireNet v2.2 CPU·MPS의 추론 지연 및 메모리 비교 차트](images/benchmarks.svg)

### Spire Mentor (순수 Rust, CPU 전용)

| 작업 / 모드 | 평균 | p50 | p95 | 프로세스 RSS | 비고 |
| --- | ---: | ---: | ---: | ---: | --- |
| 초기 가중치 로드 (`allchar`, 20 MB `.e2ew`) | 21.70 ms | — | — | +49.3 MB (`8.9 → 58.2 MB`) | 앱 시작 시 1회 |
| 지도 경로 (`즉시` · Instinct NN) | 3.69 ms | 3.54 ms | 4.87 ms | 60.9 MB | CPU 1스레드, GPU 0% |
| 카드 보상 (`즉시` · Instinct NN) | 3.78 ms | 3.60 ms | 4.71 ms | 59.1 MB | CPU 1스레드, GPU 0% |
| 전투 턴 (`즉시` · Instinct + PV) | 6.76 ms | 6.72 ms | 6.98 ms | 62.7 MB | CPU 1스레드, GPU 0% |
| 전투 턴 (`표준` · 80-sim PIMC MCTS) | 3.32 ms | 3.13 ms | 5.28 ms | 70.4 MB | 정직한 `beliefdraw` 탐색 |
| 전투 턴 (`정밀` · 240-sim PIMC MCTS) | 13.42 ms | 13.07 ms | 14.98 ms | 84.2 MB | 깊은 전술 탐색 |

### SpireNet v2.2 (로컬 TCP 사이드카, CPU vs MPS)

| 디바이스 / 작업 | E2E 평균 | p50 | p95 | 서버 순수 추론 | 사이드카 RSS | 비고 |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| CPU · 콜드 스타트 + 모델 로드 | 761.0 ms | — | — | — | 399.1 MB | 서버 기동 + 78.0 MB `.pt` |
| CPU · 전투 턴 (손패 7 · 적 3 · 12액션) | 24.27 ms | 24.24 ms | 24.79 ms | 23.42 ms | 404.0 MB | `map_tokens=no_combat` |
| CPU · 지도 경로 (60노드 · 3액션) | 28.43 ms | 28.39 ms | 29.32 ms | 27.61 ms | 403.8 MB | TCP 오버헤드 ~0.82 ms |
| CPU · 카드 보상 (22장 덱 · 4액션) | 30.88 ms | 30.56 ms | 33.92 ms | 29.99 ms | 403.2 MB | TCP 오버헤드 ~0.89 ms |
| MPS · 콜드 스타트 + 모델 로드 | 1,209.0 ms | — | — | — | 577.8 MB | Metal 커널 초기화 |
| MPS · 전투 턴 | 48.41 ms | 48.83 ms | 50.29 ms | 47.50 ms | 600.7 MB | CPU 대비 2.0× 느림 |
| MPS · 지도 경로 | 48.57 ms | 48.60 ms | 49.99 ms | 47.72 ms | 593.6 MB | CPU 대비 1.7× 느림 |
| MPS · 카드 보상 | 48.79 ms | 48.82 ms | 50.24 ms | 47.93 ms | 586.3 MB | CPU 대비 1.6× 느림 |

Apple Silicon 단일 프레임(`batch=1`) 환경에서는 **SpireNet CPU가 MPS보다 1.6–2.0× 빠르고 RSS도 약 190 MB 적으며**, 게임 GPU 렌더링과 경합하지 않습니다. 로컬 TCP 프레이밍 오버헤드는 `1 ms` 미만이며, 게임 내부 C# `SpireNetObs` 인코딩 시간은 오프라인 측정에서 제외되었습니다.

## 빠른 시작

1. **다운로드**: [릴리스 페이지](https://github.com/spire-visor/spire-visor/releases/latest)에서 `SpireVisor-Windows-x64-Setup.exe`(Windows x64) 또는 `SpireVisor-macOS-arm64.zip` 안의 `Spire Visor.app`(Apple Silicon macOS)을 내려받습니다.
2. **브리지 설치**: Slay the Spire 2를 종료한 뒤 **Spire Visor**를 열고 **설정 → Steam 게임에 브리지 설치 / 갱신**을 실행합니다. 게임을 재시작하고 모드 사용 안내를 승인하세요.
3. **선택 설정**:
   - **SpireNet v2.2**: **설정 → RL 엔진**에서 **SpireNet (고승률 v2.2)**을 선택하고 캐릭터별 `.pt` 체크포인트를 다운로드하거나 기존 SpireAdvisor 모델 폴더를 연결합니다.
   - **수동 AI 설명**: **설정 → AI**에서 API 키(`OpenAI`, `Anthropic`, `DeepSeek`, `Z.AI`)를 등록하고 **수동 AI 설명 사용**을 켭니다.

**경로 및 데이터 이전**
- RL 가중치는 `~/Library/Application Support/spire-visor/models/`(macOS) 또는 `%APPDATA%\spire-visor\models\`(Windows)에 저장되며, 런타임 브리지 스냅샷과 IPC 포트는 `~/.spire-visor/`를 사용합니다.
- `Spirepilot` 또는 `Spiresmith`에서 업그레이드하면 첫 실행 시 기존 설정과 API 키를 자동으로 가져오며, `SpireVisorBridge` 설치 시 구버전 `SpirepilotBridge` / `SpiresmithBridge` 폴더도 자동 정리됩니다.
- Steam 게임 경로를 수동 지정하려면 `SPIRE_VISOR_GAME_DIR` 환경 변수에 설치 경로를 설정하세요.

## 인게임 단축키

Slay the Spire 2 창에 포커스가 있을 때 Windows에서는 <kbd>Alt</kbd>+<kbd>Shift</kbd>, macOS에서는 <kbd>Option</kbd>+<kbd>Shift</kbd>와 함께 누릅니다.

| 키 | 동작 |
| --- | --- |
| <kbd>R</kbd> | 수동 AI 설명 요청 또는 취소 |
| <kbd>T</kbd> | 전투 대안 플랜 전환 또는 지도 경로 순환 |
| <kbd>D</kbd> | 상세 근거 서랍 열기/닫기 (페이지 순환) |
| <kbd>V</kbd> | 통합 덱 인스펙터 열기/닫기 (내 덱 및 아군 덱) |
| <kbd>G</kbd> | 현재 인게임 가이드 오버레이 표시 전환 |
| <kbd>M</kbd> | 솔로 전투 중 멀티플레이어 파티 바 미리보기 |

## 동작 구조

![Slay the Spire 2 C# 브리지, Rust 데스크톱 앱, 로컬 RL 엔진, Spire Codex, 수동 LLM을 연결하는 Spire Visor 아키텍처](images/architecture.svg)

## 소스에서 빌드

```sh
cargo run --release --locked
```

- **빌드 환경**: Windows x64는 MSVC Rust + Windows SDK, Apple Silicon macOS는 Rust 도구 체인 + Xcode Command Line Tools가 필요합니다.
- **브리지 모드**: `python3 mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2"` (.NET SDK 필요).
- **패키징**: Python 3.11 이상에서 `python3 scripts/package-native.py` 실행 (Windows 설치본은 NSIS 3 필요).
- **자동 릴리스**: `Cargo.toml` 버전을 올려 `main`에 푸시하면 GitHub Actions가 Windows·macOS 패키지를 빌드하고 `latest.json`, `SHA256SUMS.txt`와 함께 릴리스를 발행합니다.

<details>
<summary>프로젝트 디렉터리 구조</summary>

| 영역 | 위치 |
| --- | --- |
| 게임 타입 수집 및 IL 분석 | `mods/SpireVisorBridge/src/Readers/` |
| 브리지 진입점, TCP/파일 IPC, SpireNetObs 호스트 | `mods/SpireVisorBridge/src/Core/`, `src/SpireNetObs/` |
| 인게임 HUD, 상단 바 승률, 전투 도크, 덱 모달, 9-patch 스킨 | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| 로컬 RL 엔진(`Spire Mentor`, `SpireNet v2.2`), 어댑터, 사이드카, 가중치 동기화 | `src/rl/` |
| 게임 탐지, PCK 리소스, IPC 서버, 자동 업데이터 | `src/platform/` |
| 브리지↔HUD 프로토콜 및 표시 포맷 | `src/protocol/` |
| 코치 오케스트레이션, 지도 분석, Codex 통계, 티어팩, 수동 AI | `src/coach/` |
| 데스크톱 UI (실시간 판단, 보상, 지표, 설정, 실시간 로그) | `src/desktop/` |

</details>

## 관련 문서

- [English README](../README.md)
- [사용법과 데이터 이전](llm-guide-setup.md)
- [게임 업데이트 대응 절차](playtest-overlay-plan.md)
- [오프라인 재생 및 패키지 확인](coach-evaluation.md)
