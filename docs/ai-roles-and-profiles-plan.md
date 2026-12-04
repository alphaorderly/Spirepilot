# AI 역할 분리 · 자동 실행 · 프로필 관리 개편 설계

빠른 모델(예: `gpt-6-luna`)은 턴 단위 실시간 브리핑에, 똑똑한 모델(예: `gpt-6-astra`)은 전투 전체 전략과 시간이 급하지 않은 결정에 씁니다. 사용자가 직접 호출하는 일은 최소화하되 모든 자동 동작은 끌 수 있어야 합니다. 멀티플레이처럼 보드가 빠르게 바뀌는 상황에서는 LLM을 다시 부르는 대신 로컬에서 계획을 수선합니다.

## 1. 목표와 비목표

**목표**
- 역할별 프로필: `실시간`(필수)과 `분석`(선택). 분석이 없으면 지금과 똑같이 동작합니다.
- 기본값은 자동 실행입니다. 사용자는 예외 상황에만 버튼을 누릅니다.
- 자동 동작은 전체 모드와 세부 토글로 끌 수 있습니다.
- 멀티플레이에서 아군 행동마다 LLM을 부르지 않습니다.
- 설정 화면은 사이드바(마스터-디테일) 구조로 바꾸고, 프로바이더별 공용 API 키를 정식 기능으로 노출합니다.

**비목표**
- 키 저장소를 OS 키체인으로 옮기는 일 (별도 과제)
- 프로바이더 추가
- 로컬 솔버(L0) 알고리즘 변경

## 2. 현재 상태 (출발점)

| 영역 | 현재 | 위치 |
| --- | --- | --- |
| 모델 선택 | `Settings.live_profile` 하나 | `src/coach/settings.rs` |
| 추론 워커 | 스레드 1개 + 최신 작업 슬롯 1개, 전역 `rev`가 바뀌면 작업 폐기 | `src/coach/mod.rs` `worker()` |
| 전투 트리거 | `combat_auto_mode` = `manual`(기본) / `danger` / `always`; 드로우 재분석은 턴당 1회(`claim_auto_reanalysis`) | `src/coach/mod.rs` |
| 같은 턴 유지 | 아군 행동·드로우에도 `briefing_anchor.reconciled()`로 브리핑 유지, 진행 중 요청 취소 안 함 | `src/coach/mod.rs` `update()` |
| 키 저장 | `key_ref`가 비면 `spirepilot-keys/<provider>.txt` 공용, 체크하면 `<provider>-<id>.txt` 전용 | `Profile::key_name()` |
| 설정 UI | "플레이 프로필"과 "프로필 편집" 콤보 두 개, 키 입력이 프로필 저장과 묶임 | `src/desktop/preferences.rs` |

공용 키는 저장 구조에 이미 있으므로 키 파일 이전은 필요 없습니다. 바뀌는 것은 UI와 API 경계입니다.

## 3. 목표 아키텍처

```
bridge frame
   │
   ├─▶ L0 combat::analyze()              매 프레임, 0ms      → HUD (항상)
   │
   ├─▶ Trigger 판정 (triggers.rs)        결정적 코드
   │      ├─ 턴 시작 / 무효화 / 수동      → RealtimeQueue (rev 기반 취소)   → CombatPlan
   │      └─ 새 전투 / 국면 변화          → StrategyQueue (전투 키 기반 취소) → CombatStrategy
   │
   └─▶ 같은 턴 보드 변화 → LocalRepair (계획 수선, 0ms) 또는 디바운스 후 재분석
```

| 계층 | 역할 | 모델 | 빈도 | 취소 기준 |
| --- | --- | --- | --- | --- |
| L0 | 킬각·피해·순서 계산 | 없음 | 매 프레임 | — |
| L1 | 이번 턴 브리핑, `notSimulated` 카드 판단, 드로우 뒤 재계획 | 실시간 역할 | 턴 시작 + 무효화 시 | `rev` (현행) |
| L2 | 승리 조건, 처치 순서, 적별 위협, 포션·HP 예산, 아낄 카드 | 분석 역할 | 전투 시작 + 국면 변화 | `StrategyKey` 변경 |

### 핵심 규칙
1. **큐 분리.** L2는 별도 스레드에서 돕니다. 느린 L2가 L1을 막으면 안 됩니다.
2. **L2는 L1의 입력입니다.** L1 프롬프트에 최신 `CombatStrategy`와 버전을 넣고, 전략을 제약 조건으로 다루게 합니다.
3. **도착 순서 규칙.** 턴 도중 L2가 도착하면 HUD 전략 칸만 갱신하고, 이미 표시된 L1 계획은 덮지 않습니다. 반영은 다음 L1 호출부터입니다.
4. **전략은 손패 ref를 쓰지 않습니다.** 적 id, 카드 모델 id, 덱 단위 개념으로만 써야 손패가 바뀌어도 낡지 않습니다.
5. **분석 역할이 없으면** L2를 건너뛰고 지금의 단일 모델 동작을 그대로 씁니다.

## 4. 데이터 모델

### 설정 (`src/coach/settings.rs`)

`Settings`에 필드를 평평하게 추가했습니다. 새 필드는 모두 `#[serde(default)]`로 채워지므로 기존 설정 파일을 변환하는 코드는 필요 없습니다.

| 필드 | 의미 | 기본값 |
| --- | --- | --- |
| `live_profile` (기존) | 실시간 역할 | `default` |
| `analysis_profile` | 분석 역할, 빈 문자열이면 단일 모델 모드 | `""` |
| `decisions_use_analysis` | 지도·보상·상점·이벤트 결정을 분석 역할로 | `false` |
| `combat_auto_mode: AutoMode` | `always` / `danger` / `manual` / `off` | `always` |
| `combat_auto_continue` (기존) | 드로우 뒤 재분석 | `true` |
| `auto_strategy` | 전투 시작·적 합류 시 L2 전략 | `true` |
| `auto_reanalyze_allies` | 아군 행동으로 계획이 깨지면 재분석 | `true` |
| `auto_turn_budget` | 턴당 자동 L1 호출 수, 0이면 자동 호출 없음 | `3` |
| `auto_combat_budget` | 전투당 L2 호출 수, 0이면 전략 없음 | `3` |

- `combat_auto_mode`는 문자열에서 `AutoMode` enum으로 바꿨습니다. 직렬화 값은 기존 문자열과 같아서 저장된 `manual`, `danger`, `always`는 그대로 읽힙니다.
- **기존 사용자의 모드는 바뀌지 않습니다.** 저장된 파일에는 `combat_auto_mode`가 항상 들어 있기 때문입니다. 기본값 `always`는 설정 파일이 없는 새 설치에만 적용됩니다.
- `Off`: 전투 중 LLM 호출이 없습니다. L0와 통계만 표시하고, 재분석 버튼도 숨깁니다.
- 공용 키는 `settings::write_provider_key` / `optional_provider_key`가 맡습니다. 저장 위치는 기존 `<provider>.txt` 그대로입니다.

### 전투 전략 (`src/coach/strategy.rs`, 신규)

```rust
pub struct StrategyKey { session: String, combat_id: u64, phase: u32 }

pub struct CombatStrategy {
    pub win_condition: String,
    pub target_order: Vec<String>, // enemy ids, most urgent first
    pub threats: Vec<String>,
    pub potion_policy: String,
    pub hp_budget: i64,            // negative when unconstrained
    pub hold_cards: Vec<String>,   // card ids, never hand refs
}
```

`StrategyTracker`가 현재 전투의 키, 이미 본 적 id, 요청 수, 대기 여부를 관리합니다. 전략의 승리 조건은 브리핑의 `contingencies` 첫 줄(🧠)로 표시되므로 인게임 HUD도 브리지 변경 없이 보여 줍니다.

- `phase`는 적 구성(id 집합)이 바뀔 때 증가합니다. 보스 페이즈 필드가 브리지에 생기면 함께 반영합니다.
- 응답 검증은 기존 combat parse와 같은 방식입니다. 존재하지 않는 적 id나 카드 id는 버립니다.

### 이벤트와 작업 (`src/coach/mod.rs`)

- `Event::Strategy(rev, StrategyKey, Result<CombatStrategy, String>)` 추가
- `LiveJob`에 `strategy: Option<CombatStrategy>` 추가 (L1 프롬프트 주입용)
- `LiveQueue`를 제네릭 `JobQueue<T>`로 바꾸고, 전략용 `strategy_worker`와 `strategy_rev`를 따로 둠
- `auto_reanalyzed_turn`은 `triggers::TurnBudget`으로 대체 (전투당 예산은 `StrategyTracker`가 관리)

`mod.rs`와 `combat.rs`가 이미 3,400줄 안팎이므로 새 로직은 새 모듈에 둡니다.

| 모듈 | 내용 |
| --- | --- |
| `coach/strategy.rs` | `CombatStrategy`, L2 프롬프트·스키마·파서, `StrategyQueue` |
| `coach/triggers.rs` | `AutoPolicy` 평가, `AutoBudget`, 무효화 판정기, 디바운스 |
| `desktop/ai_settings.rs` | 사이드바 설정 UI (`preferences.rs`에서 AI 탭 분리) |

## 5. 트리거와 무효화

### 자동 실행 시점

| 이벤트 | L1 | L2 | 조건 |
| --- | --- | --- | --- |
| 새 `combatId` | — | 실행 | `strategy_on_start`, 분석 역할 존재, 전투 예산 |
| 적 구성 변화(소환 등) | — | 실행 | 위와 같음, `phase += 1` |
| 내 턴 시작 + `ready` | 실행 | — | 모드 `Auto`, 또는 `Danger`이면서 `is_dangerous_turn` |
| 같은 턴 보드 변화 | 아래 표 | — | — |
| 수동 버튼 | 실행 | — | `Off`가 아닐 때, 예산과 무관 |

### 무효화 판정기 (`triggers::classify`)

입력은 직전 프레임, 현재 프레임, 표시 중인 계획, 전략입니다. 결과는 `Keep | LocalRepair | Reanalyze(reason)` 중 하나입니다.

| 보드 변화 | 결과 |
| --- | --- |
| 적 HP 감소, 디버프 추가 | `LocalRepair`: L0 재계산, 가이드 유지 |
| 계획의 타겟 사망 | `LocalRepair`: `target_order`에서 다음 생존 적으로 교체 |
| L0가 새 확정 킬각 발견 | `LocalRepair`: L0 라인을 우선 표시 |
| 받을 피해 변화가 임계값 초과 | `Reanalyze(Danger)` |
| 내 손패 변화(드로우·생성) | `Reanalyze(Draw)` (`reanalyze_on_draw`) |
| 아군 행동으로 계획 단계가 불가능해짐 | `Reanalyze(Allies)` (`reanalyze_on_allies`) |
| 내가 턴 종료(`ready == false`) | 모든 L1 대기·요청 취소 |

`Reanalyze`는 바로 실행하지 않습니다. 보드가 **정착 구간**(초기값 500ms) 동안 바뀌지 않으면 한 번 실행하고, 그 사이의 변화는 하나로 합칩니다. 예산이 다 떨어지면 "계획이 낡았을 수 있음" 힌트만 표시합니다.

## 6. 멀티플레이

- **턴 시작이 가장 중요합니다.** 디버프를 아군 공격보다 먼저 거는 타이밍 가치가 여기서 나옵니다. L1이 도착하기 전에도 L0 + L2로 "먼저 하면 좋은 것"(디버프 카드, `alliesActing > 0`)을 즉시 보여 줍니다.
- 진행 중인 L1 요청은 아군 행동으로 취소하지 않습니다(현행 유지). 도착한 계획은 `reconciled()`와 `LocalRepair`를 거쳐 현재 보드에 맞춰 표시합니다.
- **아군이 모두 `ready`이고 나만 남으면** 보드가 확정됩니다. 그 턴에 재분석이 대기 중이면 정착 구간 없이 바로 실행합니다.
- 멀티에서는 포커스 기본값을 `coop`으로 둡니다. 사용자가 고른 포커스가 있으면 그것을 따릅니다.
- HUD에는 계획의 기준 상태를 표시합니다: `아군 행동 반영됨 (로컬)` / `재분석 중…` / `계획이 낡았을 수 있음`.

## 7. 설정 UI

설정 탭은 `일반 · 오버레이`, `Spire Codex API`, `AI` 세 개로 둡니다. `AI` 탭은 사이드바 구조입니다.

```
┌ 사이드바 ──────────────┐┌ 상세 ───────────────────────────────┐
│ 역할 · 자동화           ││ (선택한 항목의 편집 화면)            │
│ API 키                 ││                                     │
│   OpenAI      ✓ 2개 사용 ││ 프로필: 이름 / 제공자 / 모델 / 추론   │
│   Anthropic   –         ││   키: [공용 OpenAI 키 ✓ ▾ | 전용 키]  │
│   DeepSeek    –         ││   [연결 테스트] [모델 목록] [저장]    │
│   Z.ai        –         ││                                     │
│ 프로필            [+]   ││ 키: 입력 · 테스트 · 삭제(사용 중 표시) │
│   Luna 빠름   ⚡실시간   ││                                     │
│   Astra 깊이  🧠분석  • ││ (• = 저장 안 된 변경)                │
└───────────────────────┘└─────────────────────────────────────┘
```

- **역할 · 자동화 페이지**: AI 추천 사용, 실시간·분석 프로필 선택, 비전투 결정 라우팅, 자동 모드 4종, 세부 토글과 예산(고급 섹션에 접기). 기존 "플레이 프로필" 콤보는 없앱니다.
- **API 키 페이지**: 프로바이더별로 입력, 테스트, 삭제. 프로필 저장과 독립적으로 저장합니다. 삭제할 때 "이 키를 쓰는 프로필 N개"를 보여 줍니다.
- **프로필 페이지**: 키 항목은 "공용 / 전용" 선택지입니다. 전용을 고르면 그 자리에서 키를 입력합니다.
- 복제와 삭제는 사이드바 행 메뉴로 옮깁니다. 역할에 지정된 프로필을 삭제할 때는 역할을 먼저 바꾸라고 안내합니다.
- 창이 좁으면 사이드바를 상단 선택 목록으로 접습니다.
- **HUD 전투 도크**: 자동/수동 빠른 토글, 기준 상태 표시, "다시 분석" 버튼.

### Coach API 변경
- `provider_has_key(provider)`, `set_provider_key(provider, key)`를 추가했습니다. 빈 키를 넣으면 삭제입니다.
- `apply_settings(proposed, edited_id, key)`는 유지합니다. 프로필 저장 시 전용 키를 함께 저장하는 경로로만 씁니다.
- `set_combat_auto_mode(mode)`: HUD 빠른 토글이 설정 파일까지 저장합니다.
- `Settings::key_users(name)`: 키 삭제 경고에 쓰는 사용 프로필 목록입니다.

## 8. 단계별 계획

각 단계는 독립적으로 배포할 수 있습니다. 단계를 마칠 때마다 `cargo test --locked`를 돌리고, `AGENTS.md`의 재빌드 절차를 따릅니다(브리지를 바꾼 단계는 DLL 빌드부터).

| 단계 | 내용 | 주요 파일 | 완료 기준 |
| --- | --- | --- | --- |
| P0 측정 | 멀티 2~4인 세션 트레이스, luna·astra 응답 시간(턴 시작 기준 p50/p90), 아군 행동 프레임 간격 | `scripts/combat-trace-report.py` | 정착 구간과 피해 임계값, 기본 예산을 숫자로 확정 |
| P1 공용 키 UI | API 키 페이지, 키 저장 API 분리, 사용 중 프로필 표시 | `settings.rs`, `mod.rs`, `preferences.rs` | 기존 키 파일이 그대로 동작, 공용 키 삭제 시 영향 프로필 표시 테스트 |
| P2 설정 모델 + 사이드바 | `AiRoles`, `AutoPolicy`, 레거시 마이그레이션, `ai_settings.rs` | `settings.rs`, `desktop/ai_settings.rs` | 레거시 설정 파일별 마이그레이션 테스트, 기존 `manual` 사용자는 그대로 `Manual` |
| P3 자동 트리거 | `triggers.rs`(판정기·예산·디바운스), `Off` 모드, HUD 토글과 상태 표시 | `triggers.rs`, `mod.rs`, `desktop/hud*.rs` | 프레임 픽스처 기반 `classify` 테스트, 예산 초과 시 호출 없음, `Off`에서 HTTP 0회 |
| P4 L2 전략 | `strategy.rs`, `StrategyQueue`, L1 프롬프트 주입, HUD 전략 칸 | `strategy.rs`, `remote.rs`, `mod.rs` | 느린 L2 mock(수 초 지연)에서도 L1 응답이 지연되지 않음, 턴 중 L2 도착 시 L1 계획 유지 |
| P5 멀티 튜닝 | P0 수치 반영, 전원 `ready` 즉시 실행, `coop` 기본값 | `triggers.rs` | 멀티 트레이스 재생에서 턴당 L1 호출 수 ≤ 예산, 조언 뒤집힘 횟수 기록 |
| P6 비전투 라우팅 | 맵·보상·상점·이벤트를 `DecisionRoute`에 따라 분석 역할로 | `mod.rs` | 라우팅별 mock 테스트 |

P0은 P1·P2와 병렬로 진행할 수 있습니다. P3 이후의 수치는 P0 결과에 의존합니다.

### 구현 상태 (2026-12-04)

| 단계 | 상태 |
| --- | --- |
| P0 측정 | **미실시.** 실제 멀티 세션이 필요합니다. `SETTLE = 500ms`, `DANGER_DELTA = 6`, 예산 3/3은 임시값입니다 |
| P1 공용 키 UI | 완료 |
| P2 설정 모델 + 사이드바 | 완료 (`src/desktop/preferences/ai_settings.rs`) |
| P3 자동 트리거 | 완료 (`src/coach/triggers.rs`) |
| P4 L2 전략 | 완료 (`src/coach/strategy.rs`) |
| P5 멀티 | 협동 기본 포커스, 전원 ready 즉시 실행, 디바운스 완료. P0 수치 반영은 남음 |
| P6 비전투 라우팅 | 완료. 분석 프로필을 쓸 수 없으면 실시간 프로필로 대체 |

## 9. 리스크와 미해결 질문

| 항목 | 대응 |
| --- | --- |
| luna가 아군 행동 속도보다 느림 | L1 턴 시작 응답은 참고용으로 두고 L0 + L2 조합을 주력으로 표시 |
| 두 모델의 조언 충돌 | L1이 전략을 제약으로 받고, HUD에는 통합된 결과만 표시 |
| 자동 실행으로 비용 증가 | 예산 상한, 기존 사용자 모드 유지, 설정에 예상 호출 수 표시 |
| 국면 변화 감지 부정확 | 1차는 적 구성 변화만 사용, 브리지에 페이즈 정보가 생기면 확장 |
| 디바운스 값이 너무 길거나 짧음 | P0 측정값으로 시작해 설정에 숨은 값으로 두고 트레이스로 조정 |

- 아군 행동 프레임이 실제로 몇 ms 간격으로 들어오는지는 아직 측정하지 않았습니다.
- 비전투 결정을 분석 역할로 보낼 때 응답 대기 체감이 괜찮은지는 P6에서 플레이 테스트로 확인해야 합니다.
