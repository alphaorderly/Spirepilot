<div align="center">

<p>
  <a href="../README.md">English</a> · <b>한국어</b>
</p>

![Spire Visor — Slay the Spire 2 실시간 RL 코치 & 인게임 오버레이](images/banner-ko.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/spire-visor/spire-visor?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/spire-visor/spire-visor/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/spire-visor/spire-visor/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/spire-visor/spire-visor/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Local%20RL%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>Slay the Spire 2의 전투·카드 보상·상점·지도·이벤트·고대인·휴식·강화·다중 선택을 실시간으로 분석하는 데스크톱 런 코치</strong><br>
  내장 순수 Rust <strong>Spire Mentor</strong>(약 4~7 ms, 런타임·API 비용 0원)와 선택형 <strong>SpireNet v2.2</strong> 로컬 RL 엔진을 지원하며,<br>
  상단 바 실시간 승률·Spire Codex 통계·원할 때만 호출하는 수동 <strong>AI 설명</strong>을 함께 제공합니다.
</p>

<p>
  <a href="https://github.com/spire-visor/spire-visor/releases/latest"><b>최신 릴리스 다운로드</b></a> ·
  <a href="#미리보기">미리보기</a> ·
  <a href="#주요-기능">주요 기능</a> ·
  <a href="#로컬-rl-엔진">RL 엔진</a> ·
  <a href="#추론-자원-벤치마크">자원 벤치마크</a> ·
  <a href="#빠른-시작">빠른 시작</a> ·
  <a href="#인게임-단축키">단축키</a> ·
  <a href="#소스에서-실행">개발자 가이드</a>
</p>

</div>

---

## 미리보기

### 즉각적인 로컬 RL 추천 & 수동 AI 자연어 설명

내 차례나 선택지 화면이 열리면 활성화된 로컬 RL 엔진(**Spire Mentor** 또는 **SpireNet v2.2**)이 현재 손패·에너지·유물·덱·적 의도를 분석해 추천 카드, 사용 순서, 대상 조준선, 상단 바 실시간 승률, 신뢰도(`RL %`)를 게임 화면 위에 바로 표시합니다. **왜 이 선택이 최선인지 궁금할 때만** `AI 설명` 버튼(또는 `Opt/Alt + Shift + R`)을 눌러 LLM 자연어 해설을 받을 수 있습니다.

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
      <sub>실제 게임 파일의 카드 아트·유물 아이콘을 불러와 RL 추천, 수동 AI 설명, 지도 그래프, 가중치 자동 동기화, 실시간 로그를 한눈에 볼 수 있습니다.</sub>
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
| **선택형 로컬 RL 엔진** | **Spire Mentor**(내장 순수 Rust **Instinct** 신경망 + 정직한 **PIMC MCTS** `즉시`/`표준`/`정밀`, 외부 런타임 불필요)와 **SpireNet v2.2**(관리형 로컬 사이드카로 고승률 체크포인트, 상태 가치 `V`, 전투 후 예상 HP, 예상 도달 층수 제공) 중 선택해 실행합니다. 시드나 뽑을 카드 순서를 엿보지 않는 읽기 전용 원칙(`affects_gameplay: false`)을 지킵니다. |
| **상단 바 실시간 승률 & 상세 RL 지표** | 게임 상단 바에 런 전체 실시간 승률 추정치를 상시 표시하며, 선택지별 RL 신뢰도·승률 차이(`ΔWR`)·로짓 격차·전투 예측 지표를 함께 제공합니다. |
| **STS2 네이티브 9-Patch HUD & 다중 선택 추천** | 게임 미학에 맞춘 9-patch 스킨 패널, 컴팩트 상단 바, 통합 덱 인스펙터(`V`), 적 패턴 인텔과 함께 비전투 다중 선택(`maxSelect`) 화면의 모든 선택지를 한 번에 추천합니다. |
| **협동전 파티 HUD & 비전투 옵트인 자동 AI** | 멀티플레이에서 동료의 덱·유물·포션·실시간 HP/방어도를 추적하며, 솔로 RL 모델이 적용되지 않는 협동전 비전투 화면에서는 선택적으로 자동 LLM 추천을 켤 수 있습니다. |
| **수동 AI 설명 & 원클릭 AI 추천 켜기/끄기** | 솔로 플레이에서는 LLM이 **자동 호출되지 않습니다.** **AI 설명** 버튼(`Opt/Alt + Shift + R`)을 누를 때만 RL 선택의 근거를 자연어로 해설합니다. **AI 켬 / AI 끔** 토글로 추천을 즉시 숨겨도 더미 트래커·유물·적 패턴·파티 HUD는 계속 유지됩니다. |
| **Spire Codex 보조 통계 · 커스텀 티어** | 비전투 화면에서 RL 추천과 함께 **Spire Codex** 공개 통계(티어, 선택률/구매율, 관측 승률, 승률 차이) 및 사용자 커스텀 티어팩을 보조 자료로 표시합니다. |
| **가중치 자동 동기화 & 앱 내 자동 업데이트** | `.e2ew` / `.pt` 가중치를 **SHA-256** 검증과 원자적 교체(`.prev` 롤백 지원)로 관리하며, `spire-visor/spire-visor` 릴리스의 `latest.json`을 확인해 앱 안에서 원클릭 자동 업데이트를 지원합니다. |
| **저지연 로컬 IPC & 실시간 로그 뷰어** | 로컬 TCP NDJSON 스트림(파일 폴링 자동 폴백)으로 지연을 최소화했으며, 데스크톱 설정에서 실시간 로그를 바로 확인할 수 있습니다. 앱이 꺼져 있어도 C# 브리지의 드로우/버린 더미 트래커, 협동전 HUD, 적 패턴 인텔, 덱 인스펙터는 그대로 동작합니다. |

---

## 로컬 RL 엔진

| 엔진 | 런타임 및 자원 | 특징 | 가중치 및 동기화 |
| --- | --- | --- | --- |
| **Spire Mentor** *(기본 · 경량 Rust)* | 인프로세스 순수 Rust (`GPU 0%`, `약 59~84 MB RSS`, Python/ONNX 불필요) | 전투(`즉시`/`표준`/`정밀` PIMC MCTS), 카드 보상, 지도, 상점, 이벤트, 휴식, 강화를 ~4~13 ms 만에 즉시 평가 | `tfriedel/spire-mentor` `.e2ew` 가중치 자동 동기화 (SHA-256 검증 및 `.prev` 롤백) |
| **SpireNet v2.2** *(선택 · 고승률)* | 관리형 로컬 Python 사이드카 (CPU / CUDA / MPS 선택) | 고승률 v2.2 체크포인트 기반 상태 가치 `V`, 전투 후 예상 HP, 예상 도달 층수 및 상단 바 승률 보정 | `YuuLuo/spirenet` 캐릭터별 `.pt` 다운로드(SHA-256 검증) 또는 기존 로컬 SpireAdvisor 모델 폴더 읽기 전용 공유 |

---

## 추론 자원 벤치마크

**Apple M5 Pro** (18코어 CPU, 24 GB RAM, macOS arm64, 기본 **Spire Mentor** 순수 Rust 엔진 기준 `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`, 순수 CPU 추론 / GPU 0%):

| 작업 / 탐색 모드 | 평균 지연 (mean) | 중앙값 (p50) | 상위 95% (p95) | 프로세스 RSS | 비고 |
| --- | ---: | ---: | ---: | ---: | --- |
| **초기 모델 로드** (`allchar`, 20 MB `.e2ew`) | **21.7 ms** | — | — | **+49.3 MB** (`8.9 → 58.2 MB`) | 앱 시작 시 1회 로드 |
| **카드 보상** (`즉시` · Instinct 신경망) | **3.78 ms** | 3.60 ms | 4.71 ms | 59.1 MB | 단일 스레드 CPU |
| **지도 경로** (`즉시` · Instinct 신경망) | **3.69 ms** | 3.54 ms | 4.87 ms | 60.9 MB | 단일 스레드 CPU |
| **전투 턴 플랜** (`즉시` · Instinct + PV) | **6.76 ms** | 6.72 ms | 6.98 ms | 62.7 MB | 단일 스레드 CPU |
| **전투 턴 플랜** (`표준` · 80-sim PIMC MCTS) | **3.32 ms** | 3.13 ms | 5.28 ms | 70.4 MB | 정직한 `beliefdraw` 탐색 |
| **전투 턴 플랜** (`정밀` · 240-sim PIMC MCTS) | **13.42 ms** | 13.07 ms | 14.98 ms | 84.2 MB | 깊은 전술 탐색 |

- **CPU 사용량**: 판단 시점에만 **단일 CPU 스레드 1개**를 ~4~13 ms 동안 짧게 사용하며, 대기 시에는 **CPU 0%**를 유지해 게임 프레임에 영향을 주지 않습니다.
- **GPU / VRAM**: 기본 Spire Mentor 모드 기준 **0% / 0 MB** (100% 순수 Rust CPU 추론).
- **메모리 (RAM)**: 기본 `즉시` 모드 기준 **약 59~63 MB RSS**, `표준`/`정밀` MCTS 포함 시 **약 70~84 MB RSS** (OS 피크 메모리 풋프린트 **70.6 MB**).
- **디스크 용량**: 사전 학습 `.e2ew` 가중치 **약 40 MB** (`allchar` 20 MB + `fool-v0114` 20 MB). 기본 모드에서는 Python·CUDA·ONNX 런타임 설치가 필요 없습니다.

---

## 빠른 시작

### 1. 다운로드

| 환경 | 배포 파일 |
| --- | --- |
| **Windows x64** | `SpireVisor-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `SpireVisor-macOS-arm64.zip` 안의 `Spire Visor.app` |

> [!NOTE]
> 읽기 전용 `SpireVisorBridge` DLL과 매니페스트는 Windows와 macOS 실행 파일에 내장되어 있습니다.  
> RL 가중치는 앱 데이터 폴더(macOS `~/Library/Application Support/spire-visor/models/`, Windows `%APPDATA%\spire-visor\models\`)에 저장되며, 런타임 브리지 스냅샷과 IPC 포트는 `~/.spire-visor/`를 사용합니다.

### 2. 브리지 설치 및 실행

1. **Slay the Spire 2를 종료**한 상태에서 **Spire Visor**를 실행합니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 실행하고 게임의 모드 사용 안내를 확인합니다. 앱의 **실시간 판단** 화면에서 연결 상태를 확인할 수 있습니다.

> [!TIP]
> **기존 Spirepilot / Spiresmith에서 업그레이드하시나요?**  
> 첫 실행 시 이전 `spirepilot`(또는 `spiresmith`) 설정과 API 키를 자동으로 가져오며, `SpireVisorBridge` 설치 시 구버전 `SpirepilotBridge` / `SpiresmithBridge` 폴더도 안전하게 자동 정리됩니다.  
> Steam 게임 폴더가 자동 탐지되지 않으면 환경 변수 `SPIRE_VISOR_GAME_DIR`에 게임 설치 경로를 지정하세요.

### 3. 선택 기능 설정 (SpireNet v2.2 / 수동 AI 설명)

기본 **Spire Mentor** 로컬 RL 추천은 **API 키 없이 바로 동작**합니다.

- **SpireNet v2.2 (선택)**: **설정 → RL 엔진**에서 **SpireNet (고승률 v2.2)**을 선택하고 캐릭터별 `.pt` 체크포인트를 다운로드(또는 기존 SpireAdvisor 모델 폴더 연결)한 뒤 CPU/CUDA/MPS를 지정하세요.
- **수동 AI 설명 (선택)**: **설정 → AI**에서 제공자(`OpenAI`, `Anthropic`, `DeepSeek`, `Z.AI`) API 키와 AI 프로필을 등록하고 **수동 AI 설명 사용**을 켜세요. 자세한 안내는 [사용법과 데이터 이전 가이드](llm-guide-setup.md)를 참고하세요.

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
    Game["Slay the Spire 2 (읽기 전용 C# SpireVisorBridge + SpireNetObs)"] <-->|"저지연 TCP NDJSON IPC (파일 폴링 폴백)"| App["Spire Visor 데스크톱 앱 (Rust + egui)"]
    App <-->|"~4–13 ms 순수 Rust CPU 추론"| Mentor["내장 Spire Mentor RL (sts2-advisor + sts2-e2e)"]
    App <-->|"선택형 바이너리 TCP 사이드카"| SpireNet["관리형 SpireNet v2.2 서버 (.pt)"]
    App -.->|"SHA-256 검증 동기화 및 앱 업데이트"| Releases["GitHub Releases (가중치 · Spire Visor)"]
    App -->|"보조 통계 · 티어 조회"| Codex["Spire Codex API"]
    App -.->|"수동 버튼 · 단축키 (또는 협동 옵트인)"| LLM["사용자 AI 프로필 (RL 설명 / 폴백)"]
    Pck["SlayTheSpire2.pck"] -.->|"카드 아트 · 유물 아이콘"| App
```

- **로컬 RL 우선**: `src/rl/`이 `sts2-advisor` + `sts2-e2e`를 순수 Rust로 실행하며 `"seedless": true`와 비정렬 드로우 요약만 사용하거나(`affects_gameplay: false`), 읽기 전용 `SpireNetObs` 패킷을 로컬 `SpireNet v2.2` 사이드카로 전달합니다.
- **Spire Codex 보조**: 공개 통계와 커스텀 티어팩은 비전투 선택지의 참고 자료로 함께 표시되며 RL 추천을 덮어쓰지 않습니다.
- **수동 AI 설명 & 자동 업데이트**: 솔로 LLM 호출은 사용자가 `AI 설명` 버튼이나 `Opt/Alt + Shift + R`을 누를 때만 수행됩니다. 앱 자동 업데이터는 `latest.json`과 SHA-256 해시를 검증한 뒤 안전하게 교체합니다.

---

## 소스에서 실행

```sh
cargo run --release --locked
```

- **빌드 환경**: Windows x64에서는 MSVC Rust + Windows SDK, Apple Silicon에서는 기본 Rust 도구 체인 + Xcode Command Line Tools를 사용합니다.
- **브리지 모드 빌드**: `python3 mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2"` (.NET SDK 필요).
- **추론 자원 벤치마크 재현**: `cargo test --release --locked -- --ignored benchmark_inference_resources --nocapture`
- **배포 패키징**: Python 3.11 이상에서 `python3 scripts/package-native.py`로 패키지를 만듭니다. Windows 설치본에는 NSIS 3이 필요합니다.
- **릴리스 자동화**: `main`의 Windows·macOS 빌드가 모두 통과하면 GitHub Actions가 `Cargo.toml` 버전으로 릴리스와 `latest.json`, `SHA256SUMS.txt`를 자동 발행합니다(이미 존재하는 버전 태그는 유지).

<details>
<summary><b>프로젝트 디렉터리 구조 보기</b></summary>

<br>

| 수정 대상 | 위치 |
| --- | --- |
| 게임 내부 타입과 화면별 수집 · IL 분석 | `mods/SpireVisorBridge/src/Readers/` |
| 브리지 진입점, TCP/파일 IPC 채널, SpireNetObs 호스트, 씬 인덱스 | `mods/SpireVisorBridge/src/Core/`, `src/SpireNetObs/` |
| 게임 화면별 HUD · 상단 바 승률 · 전투 도크 · 덱 모달 · 9-patch 스킨 · 위젯 | `mods/SpireVisorBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| 로컬 RL 엔진(`Spire Mentor` · `SpireNet v2.2`), 어댑터, 사이드카, 가중치 동기화 | `src/rl/` (`mod.rs`, `adapter.rs`, `weights.rs`, `spirenet.rs`, `sidecar.rs`, `spirenet_weights.rs`, `types.rs`) |
| 게임 설치 탐지, PCK 리소스, TCP/파일 IPC, 앱 내 자동 업데이터 | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`, `updater.rs`) |
| 브리지↔HUD 와이어 프로토콜 및 표시 포맷 | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| 코치 오케스트레이션, 지도 분석, 공개 통계, 커스텀 티어팩, 수동 AI 설명 | `src/coach/` (`combat/`, `map/`, `remote/`, `workers.rs`, `tier_pack.rs` 등) |
| 데스크톱 앱 UI (실시간 화면, 보상, 지표, 설정, 실시간 로그 뷰어) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs`, `icons.rs` 등) |

</details>

---

## 관련 문서

- [사용법과 데이터 이전](llm-guide-setup.md)
- [게임 업데이트 대응 절차](playtest-overlay-plan.md)
- [오프라인 재생 및 패키지 확인](coach-evaluation.md)
