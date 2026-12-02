# 게임 업데이트 대응

기준 게임은 Windows의 Slay the Spire 2 v0.114.0, 브리지 통신 규격은 1입니다. 게임 타입 이름은 C# 수집기에서 처리하고 Rust 코치는 화면, 런 상태, 선택지, 선택 가능 여부를 받습니다.

| 패치 후 증상 | 우선 확인할 곳 |
| --- | --- |
| 덱·체력·에너지 또는 런 식별이 비어 있음 | `RunReader.cs`의 `RunManager`, 로컬 플레이어, 저장 프로필 |
| 보상 후보나 건너뛰기 버튼이 다름 | `Choices.cs`의 보상 홀더와 대안 버튼, `FeatureRouter.cs`의 최상단 화면 이름 |
| 적 의도와 실제 공격 횟수 또는 대상이 다름 | `CombatReader.cs`의 `AttackIntent`, 카드별 대상과 `CanPlay` |
| 닫힌 상점에서 후보가 남거나 가격이 다름 | `MapShop.cs`의 `NMerchantInventory.IsOpen`, 슬롯 재고·가격·활성 상태 |
| 지도 배지가 스크롤·창 이동 후 빗나감 | `MapShop.cs`의 `NMapPoint`, `SceneIndex.cs`의 뷰포트 좌표, `src/desktop/platform.rs` |
| 과거 선택을 대조할 수 없음 | `src/game.rs`의 저장 경로와 `src/coach/history.rs`의 `map_point_history`, `card_choices` |
| 그림·한글 이름이 비어 있음 | `src/art.rs`와 설치된 PCK의 `.import`, 텍스처 형식, `localization/kor` |

1. `python mods/SpiresmithBridge/build.py "<게임 폴더>" --check`로 새 게임의 DLL에 대해 수집기를 컴파일합니다. .NET SDK가 필요합니다. 앱의 `--diagnose`로 PCK 표본도 확인합니다.
2. 바뀐 수집기를 고치고 같은 명령에서 `--check`를 빼서 DLL을 갱신합니다. `dist/SpiresmithBridge.json`에 새 브리지 버전을 기록합니다.
3. 게임에서 바뀐 화면을 한 번 확인합니다. 보상에서는 표시된 카드와 건너뛰기 버튼, 상점에서는 열린 동안의 가격과 잔액, 전투에서는 적 의도와 현재 쓸 수 있는 손패를 대조합니다. `~/.spiresmith/bridge-v1.json`을 복사하면 같은 장면을 `--replay`로 다시 열 수 있습니다.
4. 화면 변화가 게임 규칙까지 바꿨다면 해당 Rust 추천 모듈도 수정합니다. 통신 규격이 그대로라면 Rust 추천 모듈을 수정할 필요가 없습니다. 새 브리지를 앱에 포함하려면 `python scripts/package-native.py`를 실행합니다.

브리지는 변경된 관측을 원자적으로 교체하고 같은 경로에서 연결 상태를 갱신합니다. 창 위치·배지만 움직일 때는 Rust가 추천을 다시 요청하지 않습니다. 기능별 수집 실패는 게임 로그에서 `[Spiresmith]`와 수집기 이름을 검색하면 찾을 수 있습니다.
