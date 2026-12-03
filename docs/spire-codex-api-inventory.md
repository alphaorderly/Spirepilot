# Spire Codex 공식 API 전체 목록

- **기준 출처**: `https://spire-codex.com/openapi.json` (v1.0.0) 및 `https://spire-codex.com/developers`
- **총계**: 145개 경로 / 152개 HTTP 오퍼레이션

## 인증 및 호출 한도 공통 규칙

| 등급 | 인증 방식 | 엔드포인트별 호출 한도 | 비고 |
| --- | --- | --- | --- |
| 익명 공개 API | 인증 없음 (IP 기준) | 15회 / 분 | 키 미등록 시 기본 동작 |
| 등록 사용자 키 | `X-API-Key` 헤더 | 60회 / 분 | 계정 단위 버킷(NAT 공유 없음) |
| 학술(Academia) | `X-API-Key` 헤더 | 100회 / 분 | 별도 승인 |
| 후원(Paid) | `X-API-Key` 헤더 | 120회 / 분 | 후원자 등급 |
| 대용량 특수 경로 | 키 무관 공통 예산 | `/api/exports/runs`: 120크레딧/시간<br>`/api/exports/{lang}`: 10회/시간 | `Retry-After` 준수 필수 |
| 개인화 쓰기/조회 | 사용자 JWT / 세션 인증 | 별도 계정 권한 필요 | 차트·티어리스트·내 선택 기록·리플레이 업로드 등 (`X-API-Key`로 대체 불가) |

- **공통 응답 헤더**: `X-RateLimit-Remaining`, `X-RateLimit-Reset`, 한도 초과(`HTTP 429`) 시 `Retry-After`
- **버전/채널 옵션**: 도감 엔티티 엔드포인트는 `?version=<build>` 및 `?channel=beta`를 지원하며, 통계 엔드포인트는 `?bracket=<key>`(예: `solo`, `solo:v0.111.1`) 또는 `?build_id=`를 사용합니다.

## 실측 검증 결과 (브리지 `v0.111.1` 기준)

실제 게임 브리지 출력(`IRONCLAD`, `UNDERDOCKS`, `v0.111.1`, `BODY_SLAM`/`SPITE`/`IRON_WAVE`, `SPIRALING_WHIRLPOOL`, `SLUDGE_SPINNER_WEAK`, `HEAL`/`SMITH`)으로 실서버 응답을 대조해 확인한 규칙입니다.

| 엔드포인트 | 요청 파라미터·바디 주의사항 | 응답 필드·단위 주의사항 |
| --- | --- | --- |
| `GET /api/runs/metrics/cards` | `bracket=solo:v0.111.1` 및 `bracket=solo` 모두 지원 (`character=IRONCLAD`). 미지원 버전은 `HTTP 400` 반환 | `win_rate`, `pick_rate`, `pick_rate_by_act[0..3]`, `hold_rate`, `lift` 모두 **0~100 백분율**. 현재 `upgraded: true` 행은 없으므로 강화 카드도 기본 행으로 폴백 매칭 필요 |
| `GET /api/runs/scores/cards` | `character=IRONCLAD&include_skip=true` 지원 | 최상위 키가 카드 ID 맵(`BODY_SLAM`, `SKIP` 등). `SKIP` 의사 항목은 `elo`, `pick_rate`(%), `offered`, `picked`, `off_act`, `pick_act` 제공 |
| `GET /api/runs/pick-coach` | `character`, `cards`(쉼표), `relics`(쉼표), `offer`(쉼표), `lang=kor\|eng` | `target`/`candidates` 아키타입 + `offers[]`(`coach_score`, `winner_support`는 **%**, `commitment_delta`, `take_score`/`take_base`는 **0~1 소수**) |
| `POST /api/draft-advice` | JSON 바디에 반드시 **`deck`**(`cards` 아님!), `relics`, **`offered`**(`offer` 아님!), `lang` 사용 | `ranked[]`: `score`/`base`는 **0~1 소수**, `reasons[]`: `{from: "cards:ID", lift, winrate(0~1 소수)}` |
| `GET /api/runs/deck-advisor` | `character`, `cards`(쉼표), `relics`(쉼표), `limit`, `lang` | `items[]`: `{id, etype: "cards"\|"relics", support(0~100%), name}` |
| `GET /api/pairings/{item_type}/{item_id}` | `item_type`은 반드시 **복수형**(`cards`, `relics`, `potions`). 단수 `card`는 `HTTP 400` | `winrate`, `conf`, `conf_rev`는 **0~1 소수**, `npmi`는 대칭 시너지 점수 |
| `GET /api/runs/metrics/shops` | `bracket=solo:v0.111.1` / `solo` 지원 | `entity_type`은 복수형(`cards`/`relics`/`potions`), `buy_rate`/`win_rate`/`lift`는 **0~100%** |
| `GET /api/runs/metrics/events` | `bracket=solo:v0.111.1` / `solo` / `all` 지원 (기존 코드는 `all` 고정) | `event` + `option`(예: `OBSERVE`, `DRINK`)으로 브리지 `eventId` 및 `...options.OBSERVE` 토큰과 일치. `share`/`win_rate`/`lift`는 **0~100%** |
| `GET /api/runs/metrics/campfires` | `bracket=solo:v0.111.1` / `solo`, `lang=kor\|eng` 지원 | 행 키가 `choice`(`HEAL`, `SMITH` 등). `share`/`win_rate`/`low_hp_share`/`lift`는 **0~100%** |
| `GET /api/runs/encounter-stats` | `encounter`(쉼표), `act`, `room_type`, `bracket`, `build_id` 지원 | `encounters[]`: `total`, `fatal`, `abandoned`, `avg_damage`, `avg_turns` 및 `characters[]`별 동일 지표 제공 |

## 전체 엔드포인트 목록

| 메서드 | 경로 | 사용 목적 | 연결할 화면 | 인증 | 호출 한도 | 현재 연동 여부 |
| --- | --- | --- | --- | --- | --- | --- |
| `GET` | `/` | Root | 메타/기타(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/achievements` | Get Achievements | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/achievements/{achievement_id}` | Get Achievement | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/acts` | Get Acts | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/acts/{act_id}` | Get Act | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/afflictions` | Get Afflictions | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/afflictions/{affliction_id}` | Get Affliction | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/ancient-pools` | 고대인별 유물 풀 전체 목록 | 고대인 선택 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/ancient-pools/{ancient_id}` | 특정 고대인의 유물 풀 조회 | 고대인 선택 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/announcements` | Active Announcements — The active banner messages, newest first. `message` may contain | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/ascensions` | Get Ascensions | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/ascensions/{ascension_id}` | Get Ascension | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/badges` | Get Badges | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/badges/{badge_id}` | Get Badge | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/beta/diff` | Beta Diff — What the current beta adds, changes, and removes, per entity type. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/beta/version` | Beta Version — The current beta version (from the data-beta latest pointer). | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/cards` | Get Cards | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/cards/{card_id}` | Get Card | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/changelogs` | List Changelogs — Return all changelogs (summary only, no category details). | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/changelogs/recent-additions` | Recent Additions — Return the most recent entity additions, scanning newest changelogs first. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/changelogs/{tag}` | Get Changelog — Return full changelog for a specific tag (e.g. '1.0.3'). On the beta | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/characters` | Get Characters | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/characters/{character_id}` | Get Character | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/charts` | Save Chart — Save a chart spec to the signed-in player's profile. Capped at 100 | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/charts/meta` | Charts Meta — Everything the explorer UI needs to draw its controls, including the | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/charts/mine` | My Saved Charts — The signed-in player's saved charts, newest first. Scoped to the | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/charts/public` | Public Saved Charts — Newest public saved charts, for the builder's Recently shared shelf. | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `PATCH` | `/api/charts/{chart_id}` | Patch Saved Chart — Owner-only update of title, visibility, or the spec. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `DELETE` | `/api/charts/{chart_id}` | Delete Saved Chart — Owner-only delete. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/charts/{chart_key}` | Get Chart — One pre-aggregated chart. See /api/charts/meta for the available | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/competitive` | Competitive — Leaderboards (most wins, win rate, fastest win), most used cards, | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/draft-advice` | 보유 카드·유물 리프트 기반 제시 카드 순위·근거 | 카드 보상 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/draft-recs/{item_type}/{item_id}` | 특정 보유 카드/유물 기준 추천 드래프트 카드 | 카드 보상 / 덱 점검 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/enchantments` | Get Enchantments | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/enchantments/{enchantment_id}` | Get Enchantment | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/encounters` | Get Encounters | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/encounters/{encounter_id}` | Get Encounter | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (AI 참고용 보스 인카운터) |
| `GET` | `/api/epochs` | Get Epochs | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/epochs/{epoch_id}` | Get Epoch | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/events` | Get Events | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/events/{event_id}` | Get Event | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (AI 참고용 이벤트 정보) |
| `GET` | `/api/exports/runs` | 공식 제출 런 전체/기간별 대량 JSONL.gz 내보내기 | 오프라인 데이터 분석(비연동) | 공개 (키 선택) | 별도(120크레딧/시간) | 미연동 |
| `GET` | `/api/exports/runs/manifest` | Export Runs Manifest — When the daily full-corpus dump was generated, how many runs it holds, | 메타/기타(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/exports/{lang}` | 언어별 전체 게임 데이터 ZIP 내보내기 | 오프라인 사전 동기화(비연동) | 공개 (키 선택) | 별도(10회/시간) | 미연동 |
| `GET` | `/api/game-modes` | Get Game Modes | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/game-modes/{mode_id}` | Get Game Mode | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/glossary` | Get Glossary | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/glossary/{term_id}` | Get Glossary Term | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/guides` | Get Guides | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (AI 참고용 가이드 검색) |
| `POST` | `/api/guides` | Submit Guide | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/guides/{slug}` | Get Guide | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/history/{entity_type}/{entity_id}` | Get Entity History — Return version history entries for a specific entity across all changel... | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/images` | List Image Categories — Every registered dump's categories (main and beta channels), each with | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/images/game/{version}/{category}/browse` | Browse Game Category — One folder of a dump category: subfolders plus a page of files. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/images/game/{version}/{category}/download` | Download Game Folder — Zip of one dump folder's files (not its subfolders); folders above | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/images/search` | Search Images — Filename substring search across the registered dumps. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/intents` | Get Intents | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/intents/{intent_id}` | Get Intent | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/keywords` | Get Keywords | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/keywords/{keyword_id}` | Get Keyword | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/languages` | Languages — Get list of available languages. | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/leaderboards/elo` | Elo Board — The Spire Codex top players by hidden Elo over solo A10 standard runs | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/localizations` | Get Localizations — Every localization table for the language, or only the ones named in | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/localizations/tables` | Get Localization Tables — Names of the localization tables available for the language. | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/localizations/{table}` | Get Localization — One localization table for the language, as ICU MessageFormat | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/mechanics/constants` | 카드 희귀도·포션·물음표 방 확률 등 게임 메커니즘 상수 | 지도 경로 / 보상 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/mechanics/sections` | List Mechanic Sections — Index of all mechanics pages — `{slug, title, description, category... | 메타/기타(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/mechanics/sections/{slug}` | Get Mechanic Section — One mechanics page as markdown. | 메타/기타(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/merchant/config` | 상점 가격 범위·제거 비용 공식 등 게임 규칙 상수 | 상점 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/mod/latest` | Latest Mod Version — Latest published mod build + the newest game version it was verified ag... | 메타/기타(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/modifiers` | Get Modifiers | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/modifiers/{modifier_id}` | Get Modifier | 이벤트 / 런 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/monsters` | Get Monsters | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/monsters/{monster_id}` | Get Monster | 전투 / 지도 참고 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (AI 참고용 몬스터 패턴) |
| `GET` | `/api/names/{entity_type}/{entity_id}` | Get Localized Names — Return {lang_code: display_name} for an entity across all languages. | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/news` | List News — List archived Steam news entries, newest first. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/news/codex` | Codex News — Published Spire Codex site news (admin-authored), newest first, plus | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/news/codex/{slug}` | Codex News Entry — One published Spire Codex news entry, for article pages. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/news/thumb.webp` | News Thumb — Small webp thumbnail of a Steam news image (first frame for GIFs). | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/news/{gid}` | Get News Item — Return a single archived news entry by Steam `gid`. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/orbs` | Get Orbs | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/orbs/{orb_id}` | Get Orb | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/pairings/{item_type}/{item_id}` | 카드·유물·포션 간 동시 채택 시너지(NPMI)·승률 | 덱 점검 / 상점 / 보상 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/players/flair` | Players Flair — Supporter flair for a batch of usernames: the theme each active | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/players/profiles` | Players Profiles — Which of a batch of usernames have a public player page, as | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/players/{username}/insights` | Player Insights — One player's public insights: their runs through the same | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/players/{username}/profile` | Player Profile — Whether a public profile exists for this username, and the name as the | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/players/{username}/stats` | Player Stats — One player's own cards, relics, potions, events, shops and campfire | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/potions` | Get Potions | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/potions/{potion_id}` | Get Potion | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/powers` | Get Powers | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/powers/{power_id}` | Get Power | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/presence` | Post Presence — Heartbeat from the in-game mod. Needs a bearer token; the verified | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/presence/active` | Get Active — Public roster of live runs, competitive runs first, then deepest first. | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/presence/count` | Get Active Count — How many players are in a run right now. A cheap number for badges | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/presence/{steam_id}` | Get Player — One player's full live run (deck, relics, potions, map) for the live | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/rate-limits` | 공개 호출 한도 등급 정보 조회 | 설정(API 키 테스트) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/relics` | Get Relics | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/relics/{relic_id}` | Get Relic | 도감/참고(보상·전투·상점) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/replays` | Browse Replays — Runs that have a replay to watch, newest first. Same filters and row | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/replays/summary` | Replays Summary — How many replays are watchable, overall and per character. | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs` | Submit Run Endpoint — Submit a run for community stats. Paste the .run file JSON content. Op... | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/archetypes` | 캐릭터별 커뮤니티 덱 아키타입 정의 | 덱 점검 / 보상 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs/claim` | Claim Runs Endpoint — Attach the signed-in account to previously-submitted runs by hash. | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/community-stats` | 커뮤니티 전체 통계·위험 전투·이벤트 요약 | 통계/참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs/competitive/start` | Competitive Start — The mod reports that a run began with competitive mode on, so a run | 런 업로드·복기(보조/비연동) | 모드/계정 토큰 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/deck-advisor` | 유사 승리 덱 기준 부족한 카드·유물 추천 | 덱 점검 / 상점 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/encounter-builds` | 특정 전투에서 아키타입별 사망률 비교 | 전투 / 지도 경로 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/encounter-series` | 전투별 브래킷·패치 추이 통계 | 지도 경로 / 복기 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/encounter-stats` | 전투별 등장 횟수·치명률·평균 피해·평균 턴 통계 | 지도 경로 / 전투 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/leaderboard` | Get Leaderboard — Leaderboard for winning runs. | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/leaderboard/rank/{run_hash}` | Get Run Rank — Rank of a single winning run on the leaderboard it appears on: its | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/leaderboard/seed-rank` | Get Seed Rank — Seed + global standing for the in-game mod (F9 panel, post-run card). | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/list` | 제출된 커뮤니티 런 목록 필터·검색 | 런 복기 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/me/picks` | My Picks — The signed-in player's own pick rates across decision surfaces (card | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/metrics/campfires` | 휴식 장소 선택지(HEAL/SMITH 등)별 선택률·저체력 비율·승률·Lift | 휴식 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/metrics/events` | 이벤트 선택지별 선택률·승률·Lift 테이블 | 이벤트 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (이벤트 선택률·표본) |
| `GET` | `/api/runs/metrics/shops` | 상점 진열 품목별 구매율·승률·Lift 테이블 | 상점 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (상점 구매율·표본) |
| `GET` | `/api/runs/metrics/{entity_type}` | 카드·유물·포션 승률·선택률·Codex Score·Elo·Lift 테이블 | 카드 보상 / 상점 / 런 복기 | 공개 (키 선택) | 기본(15/60/분) | 연동 중 (`cards`, `relics`, `potions` — 보상·보유 런 통계) |
| `GET` | `/api/runs/pick-coach` | 부분 덱 기반 아키타입·제시 카드 추천 점수 | 카드 보상 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/pulse` | Runs Pulse — Community totals as of the store cursor, plus the hot overlay's | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs/replay` | Upload Replay By Header — Store a gzipped NDJSON replay without naming the run. The run is f... | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/scores/{entity_type}` | 엔티티별 Codex Score·Elo·SKIP 의사 항목 조회 | 카드 보상 / 덱 점검 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/shared/{run_hash}` | 공유된 런 상세 데이터 조회 | 런 복기 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/snapshot-status` | 통계 스냅샷 로드/재빌드 상태 확인 | 연결 진단 / 상태 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/stats` | Get Community Stats — Get aggregated run stats. Community-wide by default; pass | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/stats/{entity_type}/{entity_id}` | 단일 카드·유물·포션의 상세 런 통계 | 런 복기 / 상세 패널 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/stats/{entity_type}/{entity_id}/history` | 단일 카드·유물·포션의 일별 점수·Elo 이력 | 런 복기 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/top/{entity_type}/{character}` | 캐릭터별 최다 선택 카드·유물·포션 | 덱 점검 / 참고 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/versions` | 통계 스냅샷이 지원하는 게임 버전(패치) 목록 조회 | 공통(패치 필터/폴백) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs/{run_hash}/hidden` | Set Hidden From Run Page — Hide or unhide a run from its own page or the owner's profile. | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `POST` | `/api/runs/{run_hash}/replay` | Upload Replay — Store the gzipped NDJSON replay for a run you own. Upload the .run | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/{run_hash}/replay` | Get Replay — The stored replay, served as the original gzip bytes. | 런 업로드·복기(보조/비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `DELETE` | `/api/runs/{run_hash}/replay` | Delete Replay — Remove the replay for a run you own (signed-in owner only). | 런 업로드·복기(보조/비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/runs/{run_hash}/similar` | 특정 런과 유사한 승리 솔로 덱 비교 | 런 복기 | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/search` | Global Search — Search every entity type, reference entry, mechanics page, guide, | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/search/semantic` | Semantic Search Route — Meaning-based entity search over Workers AI embeddings. Returns the | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/stats` | Stats — Get total counts of all game entities. | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/stories` | Get Stories | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/stories/{story_id}` | Get Story | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/thanks` | Get Thanks — Who to thank: GitHub contributors, the special thanks list, and Ko-fi | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/tierlists` | List My Tierlists — All tier lists owned by the signed-in user, newest first. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `POST` | `/api/tierlists` | Create Tierlist — Save a new tier list to the signed-in user's account. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/tierlists/shared/{share_id}` | Get Shared Tierlist — Public read-only view by share handle. No auth required. | 웹 커뮤니티 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/tierlists/{tierlist_id}` | Get My Tierlist — Owner-scoped fetch for the editor. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `PATCH` | `/api/tierlists/{tierlist_id}` | Update My Tierlist — Owner-only update of a saved tier list. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `DELETE` | `/api/tierlists/{tierlist_id}` | Delete My Tierlist — Owner-only delete; the share link stops working. | 웹 커뮤니티 기능(비연동) | 사용자 JWT/세션 필요 | 기본(15/60/분) | 미연동 |
| `GET` | `/api/translations` | Translations — Get translation maps for the given language (section titles, descriptions,  | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/unlocks` | Get Unlocks — Return all unlockable entities grouped by type, with epoch context. | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/update-history/{entity_type}/{entity_id}` | Get Update History — Game-patch changes for one entity, newest first. Every entry is our | 도감/웹 사이트 기능(비연동) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/api/versions` | List Versions — Game versions the data endpoints can serve, newest first. | 다국어/검색/메타(보조) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
| `GET` | `/health` | API 서버 상태 및 데이터 배포 버전 확인 | 설정(연결 진단) | 공개 (키 선택) | 기본(15/60/분) | 미연동 |
