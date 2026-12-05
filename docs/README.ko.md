<div align="center">

<p>
  <a href="../README.md">English</a> · <b>한국어</b>
</p>

![Spirepilot — Slay the Spire 2 실시간 런 코치 & 인게임 오버레이](images/banner-ko.webp)

<br>

[![Latest Release](https://img.shields.io/github/v/release/alphaorderly/Spirepilot?style=flat-square&color=E5B769&labelColor=0D2729&label=Release)](https://github.com/alphaorderly/Spirepilot/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/alphaorderly/Spirepilot/build.yml?branch=main&style=flat-square&labelColor=0D2729&label=Build)](https://github.com/alphaorderly/Spirepilot/actions/workflows/build.yml)
![Platforms](https://img.shields.io/badge/Platform-Windows%20x64%20%7C%20macOS%20arm64-95D5B2?style=flat-square&labelColor=0D2729)
![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui%20%7C%20C%23%20Bridge-7FB7BE?style=flat-square&labelColor=0D2729)

<p>
  <strong>Slay the Spire 2의 전투·카드 보상·상점·지도·이벤트·고대인·휴식·강화를 실시간으로 분석하는 데스크톱 런 코치</strong><br>
  C# 게임 브리지가 화면 위에 직접 가이드를 띄우고, Rust + egui 데스크톱 앱이 공개 통계와 AI 전략 브리핑을 제공합니다.
</p>

<p>
  <a href="https://github.com/alphaorderly/Spirepilot/releases/latest"><b>최신 릴리스 다운로드</b></a> ·
  <a href="#미리보기">미리보기</a> ·
  <a href="#주요-기능">주요 기능</a> ·
  <a href="#빠른-시작">빠른 시작</a> ·
  <a href="#인게임-단축키">단축키</a> ·
  <a href="#소스에서-실행">개발자 가이드</a>
</p>

</div>

---

## 미리보기

### 전투 AI 전략 브리핑 & 실시간 하이라이트

내 차례에 **전략 브리핑**을 요청하면 AI가 현재 손패·에너지·적 의도를 계산해 추천 카드, 대상 조준선, 사용 순서를 게임 화면 위에 바로 표시합니다.

<div align="center">
  <img src="images/demo-combat-ai.webp" alt="인게임 전투 AI 연계 요청 및 카드 사용 데모" width="920">
</div>

<br>

<table>
  <tr>
    <th width="50%">카드 보상 통계 · 상세 비교 → 지도 경로</th>
    <th width="50%">Spirepilot 데스크톱 앱 (실시간 판단 · 설정)</th>
  </tr>
  <tr>
    <td align="center">
      <img src="images/demo-reward-map.webp" alt="카드 보상 AI 추천, 선택지 상세 통계 및 지도 경로 데모" width="100%">
      <sub>보상 화면이 열리면 Spire Codex 통계와 AI 추천(<code>★</code>)이 자동 표시되며, 지도에서는 갈림길 동선을 그려줍니다.</sub>
    </td>
    <td align="center">
      <img src="images/demo-desktop-app.webp" alt="Spirepilot 데스크톱 앱 전투 브리핑, 카드 보상, 지도 그래프, 설정 화면" width="100%">
      <sub>실제 게임 파일의 카드 아트·유물 아이콘을 불러와 전투 브리핑, 보상 비교, 지도 그래프, 오버레이 설정을 한눈에 볼 수 있습니다.</sub>
    </td>
  </tr>
</table>

### 장면별 인게임 오버레이

<table>
  <tr>
    <td width="50%" align="center">
      <img src="images/ingame-combat-lethal.webp" alt="전투 자동 킬각 감지 오버레이" width="100%">
      <br><sub><b>전투 · 자동 킬각 감지</b> — 치명타 경로와 대상 하이라이트(<code>① → ②</code>)</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/ingame-reward.webp" alt="카드 보상 Spire Codex 티어와 AI 추천" width="100%">
      <br><sub><b>카드 보상</b> — Spire Codex 티어·선택률·승률과 AI 추천 카드(<code>✦</code>)</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="images/ingame-map.webp" alt="지도 추천 경로 오버레이" width="100%">
      <br><sub><b>지도 경로</b> — 엘리트·휴식·상점 구성을 반영한 추천 동선 표시</sub>
    </td>
    <td width="50%" align="center">
      <img src="images/ingame-event.webp" alt="이벤트 선택지 통계와 AI 추천" width="100%">
      <br><sub><b>이벤트 · 고대인</b> — 선택지별 통계와 현재 덱 기준 추천 근거</sub>
    </td>
  </tr>
</table>

---

## 주요 기능

| 영역 | 제공 기능 |
| --- | --- |
| **전투 코치 & HUD** | 내 차례에 **연계 요청 / 전략 브리핑**을 누르면 AI가 카드 사용 순서와 대상을 제시하고 게임 안에 강조 표시합니다. 예고 피해·방어도·최소 피격 계산과 킬각 감지를 실시간으로 제공합니다. |
| **비전투 선택지 자동 분석** | 카드 보상·상점·이벤트·고대인·휴식·카드 선택·강화 화면이 열리면 자동으로 분석합니다. **Spire Codex** 공개 통계(티어, 선택률/구매율, 관측 승률, 승률 차이)와 현재 덱 기반 AI 추천(`★`)을 함께 보여줍니다. |
| **지도 경로 추천** | 현재 체력·덱·유물·포션·골드를 기준으로 갈림길부터 보스까지의 동선을 비교해 게임 지도와 앱 그래프에 동시에 표시하며, 다른 출발점 대안 경로도 미리 볼 수 있습니다. |
| **협동전 & 오프라인 로컬 정보** | 앱을 열기 전이나 닫은 뒤에도 게임 안에서 **뽑을 카드 남은 매수**, **동료의 손패·HP·방어도·상태 효과**, 상점 가격·강화 미리보기 등 모드의 로컬 정보와 상세 보기를 계속 사용할 수 있습니다. |
| **유연한 AI 프로필** | **OpenAI**, **Anthropic**, **DeepSeek**, **Z.AI** 중 원하는 모델과 API 키를 설정에서 선택할 수 있습니다. AI는 기본 비활성화 상태이며, 앱을 닫으면 추천만 만료됩니다. |

---

## 빠른 시작

### 1. 다운로드

| 환경 | 배포 파일 |
| --- | --- |
| **Windows x64** | `Spirepilot-Windows-x64-Setup.exe` |
| **Apple Silicon Mac** | `Spirepilot-macOS-arm64.zip` 안의 `Spirepilot.app` |

> [!NOTE]
> 브리지 DLL과 매니페스트는 Windows와 macOS 실행 파일에 내장되어 있습니다.  
> 게임 안에서 AI 추천과 단축키를 사용하려면 **브리지 1.4.0 이상**이 필요합니다.

### 2. 브리지 설치 및 실행

1. **Slay the Spire 2를 종료**한 상태에서 Spirepilot을 실행합니다.
2. **설정 → Steam 게임에 브리지 설치 / 갱신**을 누릅니다.
3. 게임을 다시 실행하고 게임의 모드 사용 안내를 확인합니다. 앱의 **실시간 판단** 화면에서 연결 상태를 확인할 수 있습니다.

> [!TIP]
> Steam 게임 폴더가 자동 탐지되지 않으면 환경 변수 `SPIREPILOT_GAME_DIR`에 게임 설치 경로를 지정하세요.

### 3. AI 프로필 설정 (선택)

실시간 AI 추천에는 모델 프로필과 API 키가 필요합니다. **설정 → AI**에서 제공자(`OpenAI`, `Anthropic`, `DeepSeek`, `Z.AI`)와 모델을 등록한 뒤 AI 추천 사용을 켜세요. 자세한 설정과 기존 Spiresmith 데이터 이전 방법은 [사용법과 데이터 이전 가이드](llm-guide-setup.md)를 참고하세요.

---

## 인게임 단축키

게임 창에 포커스가 있을 때 Windows에서는 `Alt + Shift`, macOS에서는 `Option + Shift`와 아래 키를 함께 누릅니다.

| 키 | 동작 |
| :---: | --- |
| `R` | 내 차례에 전투 연계 / 전략 브리핑 요청 |
| `G` | 현재 인게임 가이드 표시 전환 |
| `D` | 상세 근거 표시 전환 (여러 페이지면 다음 페이지로 이동) |

---

## 동작 구조

```mermaid
flowchart LR
    Game["Slay the Spire 2 (C# SpirepilotBridge 모드)"] <-->|"로컬 IPC (게임 상태 / HUD 가이드)"| App["Spirepilot 데스크톱 앱 (Rust + egui)"]
    App -->|"공개 통계 · 티어 조회"| Codex["Spire Codex API"]
    App -->|"전투 연계 · 선택지 분석"| LLM["사용자 AI 프로필 (OpenAI / Anthropic / DeepSeek / Z.AI)"]
    Pck["SlayTheSpire2.pck"] -.->|"카드 아트 · 유물 아이콘"| App
```

- 공개 통계는 **Spire Codex**에서 받으며, AI는 현재 게임 상태와 조회된 공개 통계를 함께 참고합니다.
- 카드 그림과 유물 아이콘은 외부 이미지 서버가 아니라 **사용자의 게임 파일**에서 직접 읽습니다.

---

## 소스에서 실행

```sh
cargo run --release --locked
```

- **빌드 환경**: Windows x64에서는 MSVC Rust + Windows SDK, Apple Silicon에서는 기본 Rust 도구 체인 + Xcode Command Line Tools를 사용합니다.
- **배포 패키징**: Python 3.11 이상에서 `python scripts/package-native.py`로 패키지를 만듭니다. Windows 설치본에는 NSIS 3이 필요합니다.
- **릴리스 자동화**: `main`의 Windows·macOS 빌드가 모두 통과하면 GitHub Actions가 `Cargo.toml` 버전으로 릴리스를 작성합니다(같은 버전의 릴리스는 유지).
- **번들 카드 스냅샷**: 개발 시 `node scripts/update-card-snapshot.cjs`로 갱신합니다. 정식 채널 데이터만 받으려면 `--release`를 붙입니다.

<details>
<summary><b>프로젝트 디렉터리 구조 보기</b></summary>

<br>

| 수정 대상 | 위치 |
| --- | --- |
| 게임 내부 타입과 화면별 수집 · IL 분석 | `mods/SpirepilotBridge/src/Readers/` |
| 브리지 진입점, IPC 채널, 씬 인덱스 | `mods/SpirepilotBridge/src/Core/` |
| 게임 화면별 HUD · 전투 도크 · 덱 모달 · 위젯 | `mods/SpirepilotBridge/src/{Views,Combat,Modal,Widgets,Theme}/` |
| 게임 설치 탐지, PCK 리소스, 브리지 연결 | `src/platform/` (`game.rs`, `art.rs`, `bridge.rs`) |
| 브리지↔HUD 와이어 프로토콜 및 표시 포맷 | `src/protocol/` (`hud.rs`, `hud_presentation.rs`, `format.rs`) |
| 코치 엔진, 전투 시뮬레이터, 지도 분석, 공개 통계, AI | `src/coach/` (`combat/`, `map/`, `remote/`, `catalog.rs` 등) |
| 데스크톱 앱 UI (실시간 화면, 보상, 설정) | `src/desktop/` (`live/`, `preferences/`, `reward.rs`, `metrics.rs` 등) |

</details>

---

## 관련 문서

- [사용법과 데이터 이전](llm-guide-setup.md)
- [게임 업데이트 대응 절차](playtest-overlay-plan.md)
- [오프라인 재생 및 패키지 확인](coach-evaluation.md)
