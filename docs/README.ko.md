<div align="center">

<p>
  <a href="../README.md">English</a> · <b>한국어</b>
</p>

![Spire Visor — Slay the Spire 2 실시간 런 코치 & 인게임 오버레이](images/banner-ko.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/spire-visor/spire-visor?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/spire-visor/spire-visor/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/spire-visor/spire-visor/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/spire-visor/spire-visor/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Spire%20Mentor%20RL%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>Slay the Spire 2의 전투·카드 보상·상점·지도·이벤트·고대인·휴식·강화를 실시간으로 분석하는 데스크톱 런 코치</strong><br>
  내장된 순수 Rust <strong>Spire Mentor RL</strong> 엔진이 오프라인·API 비용 0원으로 약 4~7 ms 만에 즉시 추천을 제공하고,<br>
  원할 때만 수동으로 <strong>AI 설명</strong>을 호출해 자연어 근거를 확인할 수 있습니다.
</p>

<p>
  <a href="https://github.com/spire-visor/spire-visor/releases/latest"><b>최신 릴리스 다운로드</b></a> ·
  <a href="#미리보기">미리보기</a> ·
  <a href="#주요-기능">주요 기능</a> ·
  <a href="#추론-자원-벤치마크">자원 벤치마크</a> ·
  <a href="#빠른-시작">빠른 시작</a> ·
  <a href="#인게임-단축키">단축키</a> ·
  <a href="#소스에서-실행">개발자 가이드</a>
</p>

</div>

---

## 미리보기

### 즉각적인 로컬 RL 추천 & 수동 AI 자연어 설명

내 차례나 선택지 화면이 열리면 내장 **Spire Mentor RL** 엔진이 현재 손패·에너지·유물·덱·적 의도를 밀리초 단위로 계산해 추천 카드, 사용 순서, 대상 조준선, 신뢰도(`RL %`)를 게임 화면 위에 바로 표시합니다. **왜 이 선택이 최선인지 궁금할 때만** `AI 설명` 버튼(또는 `R`)을 눌러 LLM 자연어 해설을 받을 수 있습니다.

<div align="center">
  <img src="images/demo-combat-ai.webp" alt="인게임 RL 전투 추천 및 카드 플레이 오버레이 데모" width="920">
</div>

<br>

<table>
  <tr>
    <th width="50%">카드 보상 RL · Spire Codex 통계 → 지도 경로</th>
    <th width="50%">Spire Visor 데스크톱 앱 (실시간 판단 · 설정)</th>
  </tr>
  <tr>
    <td align="center">
      <img src="images/demo-reward-map.webp" alt="카드 보상 RL 추천, 선택지 상세 통계 및 지도 경로 데모" width="100%">
      <sub>비전투 화면이 열리면 로컬 RL 추천(<code>RL %</code>)과 보조 자료인 Spire Codex 통계가 자동 표시되며, 지도에서는 추천 동선을 그려줍니다.</sub>
    </td>
    <td align="center">
      <img src="images/demo-desktop-app.webp" alt="Spire Visor 데스크톱 앱 전투 플랜, 카드 보상, 지도 그래프, 설정 화면" width="100%">
      <sub>실제 게임 파일의 카드 아트·유물 아이콘을 불러와 RL 추천, 수동 AI 설명, 지도 그래프, 가중치 자동 업데이트 상태를 한눈에 볼 수 있습니다.</sub>
    </td>
  </tr>
</table>

### 장면별 인게임 오버레이

<table>
  <tr>
    <td width="50%" align="center">
      <img src="images/ingame-combat-lethal.webp" alt="전투 RL 턴 플랜 및 킬각 오버레이" width="100%">
      <br><sub><b>전투 · 실시간 RL 턴 플랜</b> — 카드 사용 순서, 킬각 경로, 대상 하이라이트(<code>① → ②</code>)</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/ingame-reward.webp" alt="카드 보상 RL 신뢰도와 Spire Codex 통계" width="100%">
      <br><sub><b>카드 보상</b> — RL 신뢰도·승률 차이와 보조 자료인 Spire Codex 티어·선택률·승률</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="images/ingame-map.webp" alt="지도 추천 경로 오버레이" width="100%">
      <br><sub><b>지도 경로</b> — 엘리트·휴식·상점 구성을 반영한 RL 추천 동선 및 인게임 경로 그리기</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/ingame-event.webp" alt="이벤트·고대인 RL 추천과 선택지 통계" width="100%">
      <br><sub><b>이벤트 · 고대인</b> — 선택지별 RL 평가, 공개 통계, 필요 시 수동 AI 설명 호출</sub>
    </td>
  </tr>
</table>

---

## 주요 기능

| 영역 | 제공 기능 |
| --- | --- |
| **내장 로컬 RL 엔진 (`Spire Mentor`)** | 순수 Rust 신경망(**Instinct**)과 정직한 **PIMC MCTS**(`즉시` / `표준` / `정밀`)를 앱 내부에서 직접 실행합니다. **Python·ONNX 런타임과 API 비용이 전혀 없으며**, 시드나 뽑을 카드 순서를 엿보지 않는 읽기 전용 공정성 원칙을 지킵니다. |
| **수동 호출 전용 AI 설명** | LLM은 **자동으로 호출되지 않습니다.** 전투·비전투 어떤 화면에서든 **AI 설명** 버튼(또는 `Opt/Alt + Shift + R`)을 누를 때만 RL 모델의 선택을 덮어쓰지 않고 자연어로 해설합니다. RL 미지원 화면(예: 멀티플레이 협동전)에서는 같은 버튼으로 AI 직접 추천 폴백을 제공합니다. |
| **원클릭 AI 추천 켜기/끄기** | 인게임 HUD(전투·비전투 공용)와 데스크톱 앱 상단의 **AI 켬 / AI 끔** 버튼으로 추천을 즉시 끄거나 켤 수 있습니다. 꺼도 덱/드로우·버린 더미 트래커, 유물, 적 패턴, 파티 현황은 그대로 유지됩니다. |
| **가중치 자동 업데이트** | 앱 시작 시 `tfriedel/spire-mentor` 최신 릴리스를 확인하고 **SHA-256** 해시와 모델 호환성을 검증한 뒤 `.e2ew` 가중치를 원자적으로 갱신합니다(`.prev` 백업 및 롤백 지원). |
| **Spire Codex 보조 통계 · 커스텀 티어** | 비전투 화면에서 RL 추천(`RL %`, `ΔWR`)과 함께 **Spire Codex** 공개 통계(티어, 선택률/구매율, 관측 승률, 승률 차이) 및 사용자 커스텀 티어팩을 보조 자료로 표시합니다. |
| **저지연 로컬 IPC & 오프라인 HUD** | 로컬 TCP NDJSON 스트림(파일 폴링 자동 폴백)으로 게임과 앱 간 지연을 최소화했습니다. 앱이 꺼져 있어도 모드의 드로우/버린 더미 트래커, 협동전 동료 HUD, 적 패턴 인텔, 통합 덱 인스펙터는 계속 동작합니다. |

---

## 추론 자원 벤치마크

**Apple M5 Pro** (18코어 CPU, 24 GB RAM, macOS arm64, `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`, 순수 CPU 추론 / GPU 0%):

| 작업 / 탐색 모드 | 평균 지연 (mean) | 중앙값 (p50) | 상위 95% (p95) | 프로세스 RSS | 비고 |
| --- | ---: | ---: | ---: | ---: | --- |
| **초기 모델 로드** (`allchar`, 20 MB `.e2ew`) | **21.7 ms** | — | — | **+49.3 MB** (`8.9 → 58.2 MB`) | 앱 시작 시 1회 로드 |
| **카드 보상** (`즉시` · Instinct 신경망) | **3.78 ms** | 3.60 ms | 4.71 ms | 59.1 MB | 단일 스레드 CPU |
| **지도 경로** (`즉시` · Instinct 신경망) | **3.69 ms** | 3.54 ms | 4.87 ms | 60.9 MB | 단일 스레드 CPU |
| **전투 턴 플랜** (`즉시` · Instinct + PV) | **6.76 ms** | 6.72 ms | 6.98 ms | 62.7 MB | 단일 스레드 CPU |
| **전투 턴 플랜** (`표준` · 80-sim PIMC MCTS) | **3.32 ms** | 3.13 ms | 5.28 ms | 70.4 MB | 정직한 `beliefdraw` 탐색 |
| **전투 턴 플랜** (`정밀` · 240-sim PIMC MCTS) | **13.42 ms** | 13.07 ms | 14.98 ms | 84.2 MB | 깊은 전술 탐색 |

- **CPU 사용량**: 판단 시점에만 **단일 CPU 스레드 1개**를 ~4~13 ms 동안 짧게 사용하며, 대기 시에는 **CPU 0%**를 유지해 게임 프레임에 영향을 주지 않습니다.
- **GPU / VRAM**: **0% / 0 MB** (100% 순수 Rust CPU 추론).
- **메모리 (RAM)**: 기본 `즉시` 모드 기준 **약 59~63 MB RSS**, `표준`/`정밀` MCTS 포함 시 **약 70~84 MB RSS** (OS 피크 메모리 풋프린트 **70.6 MB**).
- **디스크 용량**: 사전 학습 `.e2ew` 가중치 **약 40 MB** (`allchar` 20 MB + `fool-v0114` 20 MB). 별도의 Python·CUDA·ONNX 런타임 설치가 필요 없습니다.

---

## 빠른 시작

### 1. 다운로드

| 환경 | 배포 파일 |
| --- | --- |
| **Windows x64** | `SpireVisor-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `SpireVisor-macOS-arm64.zip` 안의 `Spire Visor.app` |

> [!NOTE]
> 읽기 전용 브리지 DLL과 매니페스트는 Windows와 macOS 실행 파일에 내장되어 있습니다.  
> RL 모델 가중치는 앱 번들에 포함되거나 첫 실행 시 `~/.spire-visor/models/`로 자동 다운로드됩니다.

### 2. 브리지 설치 및 실행

1. **Slay the Spire 2를 종료**한 상태에서 Spire Visor를 실행합니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 실행하고 게임의 모드 사용 안내를 확인합니다. 앱의 **실시간 판단** 화면에서 연결 상태를 확인할 수 있습니다.

> [!TIP]
> Steam 게임 폴더가 자동 탐지되지 않으면 환경 변수 `SPIRE_VISOR_GAME_DIR`에 게임 설치 경로를 지정하세요.

### 3. 수동 AI 설명 프로필 설정 (선택)

로컬 RL 추천은 **API 키 없이 바로 동작**합니다.  
RL 선택에 대한 자연어 해설이나 RL 미지원 화면(협동전 등) 수동 추천이 필요할 때만 **설정 → AI**에서 제공자(`OpenAI`, `Anthropic`, `DeepSeek`, `Z.AI`) API 키와 단일 AI 프로필을 등록하고 **수동 AI 설명 사용**을 켜세요. 자세한 안내와 기존 데이터 이전 방법은 [사용법과 데이터 이전 가이드](llm-guide-setup.md)를 참고하세요.

---

## 인게임 단축키

게임 창에 포커스가 있을 때 Windows에서는 `Alt + Shift`, macOS에서는 `Option + Shift`와 아래 키를 함께 누릅니다.

| 키 | 동작 |
| :---: | --- |
| `R` | 수동 **AI 설명** 요청 / 취소 (전투·비전투 모든 화면 공용) |
| `T` | 전투 대안 플랜 / 지도 대안 경로 전환 |
| `D` | 상세 근거 서랍 열기/닫기 (여러 페이지면 다음 페이지로 이동) |
| `V` | 통합 덱 인스펙터 열기/닫기 (내 덱 · 아군 덱) |
| `G` | 현재 인게임 가이드 표시 전환 |
| `M` | 솔로 전투 중 멀티플레이어 파티 바 미리보기 |

---

## 동작 구조

```mermaid
flowchart LR
    Game["Slay the Spire 2 (읽기 전용 C# SpireVisorBridge)"] <-->|"저지연 TCP NDJSON IPC (파일 폴링 폴백)"| App["Spire Visor 데스크톱 앱 (Rust + egui)"]
    App <-->|"~4–13 ms 로컬 추론 (GPU 0%)"| RL["내장 Spire Mentor RL (sts2-advisor + sts2-e2e)"]
    App -.->|"가중치 자동 동기화 (SHA-256 검증)"| Weights["spire-mentor 릴리스 (.e2ew)"]
    App -->|"보조 통계 · 티어 조회"| Codex["Spire Codex API"]
    App -.->|"수동 버튼 · 단축키 호출 시에만"| LLM["사용자 AI 프로필 (RL 설명 / 폴백)"]
    Pck["SlayTheSpire2.pck"] -.->|"카드 아트 · 유물 아이콘"| App
```

- **로컬 RL 우선**: `src/rl/`이 `sts2-advisor` + `sts2-e2e`를 순수 Rust로 실행하며 `"seedless": true`와 비정렬 드로우 요약만 사용합니다(`affects_gameplay: false`).
- **Spire Codex 보조**: 공개 통계와 커스텀 티어팩은 비전투 선택지의 참고 자료로 함께 표시되며 RL 추천을 덮어쓰지 않습니다.
- **수동 AI 설명**: LLM은 사용자가 `AI 설명` 버튼이나 `Opt/Alt + Shift + R`을 누를 때만 호출됩니다.

---

## 소스에서 실행

```sh
cargo run --release --locked
```

- **빌드 환경**: Windows x64에서는 MSVC Rust + Windows SDK, Apple Silicon에서는 기본 Rust 도구 체인 + Xcode Command Line Tools를 사용합니다.
- **추론 자원 벤치마크 재현**: `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`
- **배포 패키징**: Python 3.11 이상에서 `python3 scripts/package-native.py`로 패키지를 만듭니다. Windows 설치본에는 NSIS 3이 필요합니다.
- **릴리스 자동화**: `main`의 Windows·macOS 빌드가 모두 통과하면 GitHub Actions가 `Cargo.toml` 버전으로 릴리스를 작성합니다(같은 버전의 릴리스는 유지).

<details>
<summary><b>프로젝트 디렉터리 구조 보기</b></summary>

<br>

| 수정 대상 | 위치 |
| --- | --- |
| 게임 내부 타입과 화면별 수집 · IL 분석 | `mods/SpireVisorBridge/src/Readers/` |
| 브리지 진입점, TCP/파일 IPC 채널, 씬 인덱스 | `mods/SpireVisorBridge/src/Core/` |
| 게임 화면별 HUD · 전투 도크 · 덱 모달 · 위젯 | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| 내장 Spire Mentor RL 엔진, 어댑터, 가중치 자동 업데이터 | `src/rl/` (`mod.rs`, `adapter.rs`, `weights.rs`, `types.rs`) |
| 게임 설치 탐지, PCK 리소스, TCP/파일 IPC | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`) |
| 브리지↔HUD 와이어 프로토콜 및 표시 포맷 | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| 코치 오케스트레이션, 지도 분석, 공개 통계, 수동 AI 설명 | `src/coach/` (`combat/`, `map/`, `remote/`, `workers.rs` 등) |
| 데스크톱 앱 UI (실시간 화면, 보상, 설정) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs` 등) |

</details>

---

## 관련 문서

- [사용법과 데이터 이전](llm-guide-setup.md)
- [게임 업데이트 대응 절차](playtest-overlay-plan.md)
- [오프라인 재생 및 패키지 확인](coach-evaluation.md)
