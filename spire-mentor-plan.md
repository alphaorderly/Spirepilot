# `tfriedel/spire-mentor` 기반 Spirepilot 아키텍처 전환 계획

> **최종 확정 계획 (`main` 커밋 `53b190d` 기준)**  
> 기존 **빠른 AI(실시간 L1 LLM) 및 자동 LLM 호출 체계를 전면 제거**하고, MIT 라이선스 오픈소스 **`tfriedel/spire-mentor`** RL 엔진을 Spirepilot의 유일한 자동 의사결정 계층(L1)으로 통합한다.  
> 기존 **느린 AI(분석 LLM)**는 명칭에서 "느린"을 제거해 **단일 `AI` 프로필**로 통합하며, **항상 수동 호출 전용**으로 전환해 RL 모델의 선택을 자연어로 설명하는 역할(단, RL 미지원 예외 구간은 수동 LLM 폴백 허용)을 맡는다.

---

## 1. 채택 근거 및 핵심 설계 원칙

### 채택 대상
- **[`tfriedel/spire-mentor`](https://github.com/tfriedel/spire-mentor)** (코드 + 사전학습 가중치 모두 **MIT 라이선스** — 실행·재배포·파인튜닝·증류 허용).
  - **전 6캐릭터 지원**: Ironclad(100% 패리티), Silent·Defect·Necrobinder·Regent·The Fool(99.4~99.8% 패리티, v0.111~v0.114+).
  - **사전학습 모델(`fetch-weights`)**: 5캐릭터 통합 모델(11B 결정 학습), The Fool 전용 모델, Ironclad 대형 모델 공개 (A10 탐색 없는 정책 기준 52.9% ~ 83.8% 승률).
  - **고속 Rust 엔진**: 1코어 ~59k fights/s, 락스텝 퍼징 검증, MCTS 및 `sts2-py` 포함.

### 확정된 제품·아키텍처 원칙
1. **단순 2+1 계층 단일 책임 구조**
   - **HUD 경량 수치 (`0ms`, 항상 자동)**: 적 총 예정 피해(`incomingDamage`), 현재 방어도(`currentBlock`), 미방어 피해 등 단순 합산 수치 및 `src/coach/map/` 로컬 경로 프리뷰. *(기존 `src/coach/combat/sim.rs`의 자체 로컬 킬각/턴 탐색 솔버는 제거 — 시뮬레이터 이중 유지보수를 없애고, 처치(Fatal) 보상·회복·유물 카운터 등 메타 스케일링을 망치는 강제 킬각 오버라이드를 방지)*
   - **L1 — `spire-mentor` RL 엔진 (`5~200ms`, 항상 자동·로컬)**: 전투(킬각 판단 포함 — MCTS/PV 종료 상태 기반) 및 비전투(보상·상점·이벤트·고대인·휴식·업그레이드·지도) 전 화면의 **유일한 자동 의사결정**(`choice`, `target`, PV 수순, `WR / ΔWR`, 상위 대안) 담당. API 키/네트워크 없이 단독 동작.
   - **L2 — 수동 AI 해설 (단일 LLM 프로필, 항상 수동 호출)**: 사용자가 버튼/단축키(`Alt+Shift+R`)를 눌렀을 때만 호출.
     - RL 정상 커버 시: **RL의 선택·수순·대안 수치를 자연어로 설명만 함** (`choice`/`target`/`PV` 절대 덮어쓰지 않음).
     - RL 미지원 예외 시(`RlCoverage::Unsupported`): 실플레이 공백을 막기 위해 **수동 LLM이 직접 판단 폴백 허용**.
2. **빠른 AI · 자동 LLM · 자체 전투 시뮬레이터 전면 제거**
   - 실시간/분석 이중 프로필, 전투 자동 실행 모드(`AutoMode`), 턴/전투 예산, 디바운스 재분석, 자동 전투 전략 스레드(`strategy.rs`), 빠른 AI 맵 게이트키퍼(`MapReviewJob`), 전투 포커스 버튼(`균형/방어/공세/협동`), 자체 로컬 킬각/턴 시뮬레이터(`combat/sim.rs`) 전부 제거.
3. **가중치 자동 업데이트**
   - EA 패치나 업스트림 `spire-mentor` 가중치 갱신 시 RL 미지원·패리티 저하가 최소화되도록 **백그라운드 가중치 자동 확인·다운로드·무결성 검증·원자적 교체** 파이프라인을 앱에 내장 (`~/.spirepilot/models/`).
4. **Spire Codex 공개 통계 유지 (보조 자료)**
   - 비전투 화면(보상·상점·이벤트·지도)에서 RL `ΔWR`을 메인 지표로 두고, Spire Codex 커뮤니티 통계(픽률·승률·티어) 및 사용자 커스텀 티어팩은 보조 자료로 병행 표시 (향후 필요 시 분리·제거 가능하도록 결합도 최소화).
5. **불변 안전 원칙**
   - `SpirepilotBridge` 읽기 전용(`"affects_gameplay": false`) 유지.
   - `drawPile`은 비정렬 멀티셋(`PileSummary`)만 사용 — 드로우 순서/RNG 시드 피킹 금지 (PIMC Determinization으로 처리).
   - 로컬 개발·검증 환경: Apple M5 Pro (`arm64`, 18 CPU 코어, 24GB RAM), `cargo`/`rustc`, `uv`.

---

## 2. 데이터·모듈 개편 청사진

### A. 제거 대상 (빠른 AI · 자동 LLM · 포커스 · 자체 로컬 킬각 솔버)
| 영역 | 대상 파일 / 심볼 | 비고 |
| --- | --- | --- |
| 자체 로컬 킬각/턴 시뮬레이터 | `src/coach/combat/sim.rs` (~2,000줄 DFS 탐색·킬각 솔버), `src/protocol/hud.rs`·`Views/RunHud.Combat.cs`의 `lethal_plan` 강제 오버라이드 | `spire-mentor` 시뮬레이터/MCTS로 일원화. HUD용 단순 피해/방어 합산(~50줄)만 유지, "이번 턴 처치" 배지는 RL PV 결과에서 파생 |
| 자동 트리거·예산 | `src/coach/triggers.rs` 전체 | `TurnBudget`, `SETTLE`, `DANGER_DELTA`, `classify` 삭제 |
| 자동 전투 전략 | `src/coach/strategy.rs` 전체 | `StrategyTracker`, `CombatStrategy`, `strategy_worker` 삭제 |
| 빠른 AI 워커·맵 게이트키퍼 | `src/coach/workers.rs` (`MapReviewJob`, `MapReviewKept/Replan/Failed`, `StrategyJob`) | `RlWorker` + 수동 `ExplainWorker`로 재편 |
| 턴 브리핑 수선기 | `src/coach/trackers.rs` (`BriefingAnchor`), `src/coach/combat/briefing.rs` | RL이 매 행동마다 즉시 재계산하므로 수선기 불필요 (해설은 `(scene_rev, rl_fingerprint)`에 바인딩) |
| 이중 역할·자동화 설정 | `src/coach/settings.rs` (`AutoMode`, `live_profile`, `analysis_profile`, `combat_auto_*`, `auto_*`, `decisions_use_analysis`) | 단일 `ai_profile` + `rl_*` 설정으로 마이그레이션 (`analysis_profile` 우선 승계 → 없으면 `live_profile`) |
| 전투 포커스 & 자동 토글 UI | `src/desktop/mod.rs`, `src/desktop/preferences/ai_settings.rs`, `src/protocol/hud.rs`, `mods/SpirepilotBridge/src/Core/HudProtocol.cs`, `Views/RunHud.cs`, `Views/RunHud.Combat.cs`, `Combat/CombatDockView.cs` | `균형/방어/공세/협동` 버튼, `setAutoMode`, `CombatAutoMode`, `StrategyPending` 제거 |

### B. 신규 추가 대상 (`src/rl/`)
| 모듈 | 책임 |
| --- | --- |
| `src/rl/types.rs` | `RlRecommendation`, `RlStep`, `RlCandidate`, `RlCoverage` (`Exact` / `Approximate(reasons)` / `Unsupported(reason)`), `RlSearchMode` (`Fast` / `Balanced` / `Deep`) |
| `src/rl/adapter.rs` | `bridge-v1.json` 스냅샷 ↔ `spire-mentor` 상태 변환, `PileSummary` 기반 PIMC determinization 샘플러, `RlCoverage` 판정기 (Co-op `players > 1`, `effectsIncomplete`, 미지원 카드/유물/이벤트, `NCombatPileCardSelectScreen` 감지) |
| `src/rl/engine.rs` | 확정된 추론 백엔드 실행기 (0-search 즉시 추론 + 선택적 PIMC/MCTS 정밀 탐색 2단계 스트리밍) |
| `src/rl/weights.rs` | 가중치 저장소(`~/.spirepilot/models/`), 매니페스트 버전 확인, SHA-256 검증, 백그라운드 자동 다운로드 & 원자적 교체, 직전 정상 가중치 롤백 및 실행 중 핫스왑(또는 안전 리로드) |

### C. 수동 AI 해설 & UI/HUD 개편
- **프롬프트·스키마 전환 (`src/coach/remote/prompt.rs`, `llm.rs`)**:
  - **RL 커버 모드(기본)**: `explain_combat` / `explain_decision` — 입력에 `game` + `rlRecommendation`(선택, PV, `WR`, 상위 2~3개 후보 `ΔWR`) + (선택) Codex 보조 통계를 주입. 출력은 자연어 필드(`headline`, `why`, `stepNotes`, `alternativeNote`, `caveat` / 비전투 `summary`, `optionNotes`)만 허용하고 **`choice`/`target`/`PV` 변경 금지**.
  - **RL 미지원 폴백 모드(`RlCoverage::Unsupported`)**: 기존 직접 의사결정 프롬프트(단, 포커스·자동 전략 제거된 슬림 버전)를 수동 호출에 한해 허용.
- **전 화면 통일 수동 호출 UX**:
  - 전투(`CombatDockView.cs`), 비전투(`RunHudView.cs`, `RunHud.cs`), 데스크톱 앱(`src/desktop/mod.rs`, `live/`) 모두 공통 **"AI 설명" 버튼 (`Alt+Shift+R`) + 요청 중 "취소"** 제공.
  - 비전투 화면 자동 LLM 호출 제거 — 진입 즉시 RL 추천 + 선택지별 `ΔWR` 배지 표시 + Spire Codex 보조 통계 비동기 보강.
  - 설정 UI(`src/desktop/preferences/ai_settings.rs`):
    - **로컬 RL 엔진 (Spire Mentor)** 섹션: 모델 가중치 버전·상태·자동 업데이트 토글·즉시 업데이트 확인 버튼·탐색 모드(`즉시 / 표준 / 정밀`).
    - **AI 설명 (선택, 수동 호출)** 섹션: 단일 `AI 프로필` 선택 + 기존 공용 프로바이더 API 키 관리 유지.

---

## 3. 단계별 실행 로드맵

기존 코드를 먼저 지우지 않고 **RL 검증 완료 후 한 번에 교체**하여 중간에 앱이 깨지지 않도록 진행한다.

### Step 1 — `spire-mentor` 독립 스파이크 & 추론/가중치 구조 감사
- `tfriedel/spire-mentor` 클론(별도 작업 디렉터리 또는 gitignored 경로) 후 라이선스·크레이트 구조·의존성·가중치 배포 포맷(`fetch-weights` URL·버전·크기·체크섬) 확인.
- Apple Silicon(`aarch64-apple-darwin`) 빌드 및 사전학습 가중치 확보.
- **추론 통합 방식 확정**: Rust 크레이트 직접 임베딩 vs ONNX 변환 + `ort` vs 로컬 사이드카 중 바이너리 크기·추론 속도·Windows/macOS 크로스 배포·유지보수성 기준으로 결정.
- 벤치마크: 단일 결정 지연시간(거시/전투 0-search, 경량 PIMC, PIMC+MCTS) 및 메모리 사용량 측정.

### Step 2 — `bridge-v1` ↔ `spire-mentor` 어댑터 & 정확도 검증
- `src/rl/{types.rs, adapter.rs, engine.rs}` 구현.
- `bridge-v1` 스냅샷(`RunReader.cs`, `CombatReader.cs`, `Choices.cs`, `MapShop.cs`) 누락 필드 점검 및 필요 시 읽기 전용 브리지 필드 최소 보완.
- `CombatTrace` / 리플레이 샘플(전투·보상·상점·이벤트·고대인·휴식·지도)로 상태 매핑·데미지/블록 패리티 검증 (**목표 일치율 ≥ 95%**).
- `PileSummary` 기반 PIMC 샘플링 및 `RlCoverage`(`Exact` / `Approximate` / `Unsupported`) 경계 테스트.

### Step 3 — 가중치 자동 업데이트 시스템 (`src/rl/weights.rs`)
- 앱 기동 시(비차단 백그라운드) 및 설정 화면 수동 버튼으로 최신 가중치 매니페스트 확인.
- 조건:
  - SHA-256 해시 검증 + 임시 파일 다운로드 후 원자적 교체(부분 다운로드 오염 방지).
  - 네트워크 불가·다운로드 실패 시 기존 로컬 가중치 유지, 새 가중치 로드 실패 시 이전 버전 자동 롤백.
  - 게임 버전(`gameVersion`) 또는 스키마 호환성 태그를 확인해 호환되지 않는 가중치는 자동 적용하지 않음.
- 설정에 `rl_auto_update_weights: bool` (기본 `true`) 및 상태 표시(최신 / 업데이트 중 / 오프라인) 노출.

### Step 4 — 빠른 AI·자체 킬각 솔버 제거 · RL 메인 엔진 전환 & IPC `<20ms`
- `triggers.rs`, `strategy.rs`, `combat/sim.rs`(자체 킬각/DFS 시뮬레이터 및 HUD 강제 킬각 오버라이드 — 단순 피해/방어 합산만 유지), `MapReviewJob`, `BriefingAnchor`, `combat_focus`, `AutoMode` 및 이중 프로필 설정 제거·마이그레이션.
- `src/coach/workers.rs` & `src/coach/mod.rs` 재편:
  - `RlWorker` (자동, 0-search → 탐색 2단계 결과 발행)
  - `CodexWorker` (비전투 보조 통계 비동기 조회)
  - `ExplainWorker` (수동 호출 전용, `scene_rev` 기반 취소)
- IPC 지연 해소: 파일 폴링(~150–300ms RTT: `Bridge.cs` 125ms + `platform/bridge.rs` 60ms + `desktop/mod.rs` 70ms)을 로컬호스트 UDS/Named Pipe 스트림 IPC(RTT `< 20ms`, 파일 폴링 폴백 유지)로 업그레이드.

### Step 5 — 수동 AI 해설 프롬프트 · UI/HUD 통일 개편
- `src/coach/remote/prompt.rs`, `llm.rs`: RL 해설 전용 프롬프트/스키마 구현 + `RlCoverage::Unsupported` 수동 폴백 경로 연결.
- 데스크톱 UI (`src/desktop/mod.rs`, `live/`, `reward.rs`, `preferences/ai_settings.rs`) 및 프로토콜 (`src/protocol/hud.rs`, `hud_presentation.rs`) 개편.
- C# 인게임 HUD (`mods/SpirepilotBridge/src/Core/HudProtocol.cs`, `Views/RunHud.cs`, `Views/RunHud.Combat.cs`, `Views/RunHudView.cs`, `Combat/CombatDockView.cs`):
  - 자동/수동 토글·포커스 버튼·전략 대기 표시 제거.
  - 전 화면 공통 "AI 설명" 버튼(`Alt+Shift+R`) + RL `WR / ΔWR` 배지 및 Codex 보조 통계 표시 정리.

### Step 6 — 패키징, 배포 검증 & EA 패치 운영
- `scripts/package-native.py`에 기본 가중치 번들(또는 첫 실행 부트스트랩 다운로드) 및 추론 런타임 반영 (`macOS arm64` / `Windows x64`).
- `cargo test --locked` 전수 통과 및 `AGENTS.md` 4단계 검증(모드 DLL 빌드 → `package-native.py` → `out/Spirepilot.app` 교체 → `--install-bridge` 및 `cmp`).

---

## 4. 주요 참조 파일 (`53b190d` 기준)

- **브리지/HUD (C#)**:
  - 코어/프로토콜: `mods/SpirepilotBridge/src/Core/Bridge.cs`, `Core/HudChannel.cs`, `Core/HudProtocol.cs`
  - 리더: `mods/SpirepilotBridge/src/Readers/RunReader.cs`, `Readers/CombatReader.cs`, `Readers/CombatTrace.cs`, `Readers/Choices.cs`, `Readers/MapShop.cs`
  - 뷰: `mods/SpirepilotBridge/src/Views/RunHud.cs`, `Views/RunHud.Combat.cs`, `Views/RunHudView.cs`, `Combat/CombatDockView.cs`
- **Rust 코어**:
  - 코치/워커: `src/coach/mod.rs`, `src/coach/workers.rs`, `src/coach/trackers.rs`, `src/coach/settings.rs`, `src/coach/triggers.rs`, `src/coach/strategy.rs`
  - 원격/해설/통계: `src/coach/remote/mod.rs`, `src/coach/remote/llm.rs`, `src/coach/remote/prompt.rs`, `src/coach/remote/codex.rs`
  - 로컬 분석: `src/coach/combat/mod.rs`, `src/coach/combat/sim.rs`, `src/coach/combat/briefing.rs`, `src/coach/map/mod.rs`
  - 플랫폼/프로토콜/UI: `src/platform/bridge.rs`, `src/protocol/hud.rs`, `src/protocol/hud_presentation.rs`, `src/desktop/mod.rs`, `src/desktop/preferences/ai_settings.rs`
- **패키징/규칙**: `scripts/package-native.py`, `AGENTS.md`

---

## 5. 실행 시작 가이드

> 다음 단계는 **Step 1 (`tfriedel/spire-mentor` 클론 · 로컬 빌드 · `fetch-weights` 구조/용량/업데이트 경로 감사 · 추론 백엔드 확정)**부터 바로 진행하면 된다.
