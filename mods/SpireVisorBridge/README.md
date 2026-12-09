# Spire Visor Bridge

게임의 공식 모드 로더가 `dist/SpireVisorBridge.dll`을 불러옵니다. `dist/SpireVisorBridge.json`과 DLL은 게임의 `mods/SpireVisorBridge/`에 함께 설치합니다. 게임이 처음 모드를 사용할 때는 게임 내 모드 설정에서 모드를 활성화하고 재시작합니다.

## 게임 업데이트 후 점검

Python 3와 .NET SDK가 있는 환경에서 설치된 게임을 지정합니다. 게임 폴더, macOS 앱 번들, `data_sts2_*` 폴더를 지정할 수 있습니다.

```sh
python mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2" --check
python mods/SpireVisorBridge/build.py "/path/to/Slay the Spire 2"
```

첫 명령은 해당 게임의 `sts2.dll`과 `GodotSharp.dll`에 대해 바인딩을 확인합니다. 두 번째 명령은 배포 DLL을 갱신합니다. 새 게임 버전에서 API가 바뀌면 진단에 표시된 리더의 필드와 화면 판별을 수정한 후, 해당 화면 한 곳에서 실제 값과 위치를 확인합니다.

| 수정 대상 | 역할 |
| --- | --- |
| `src/Readers/RunReader.cs` | 플레이어, 덱, 저장 경로와 런 시작 시각, 카드 수치 |
| `src/Readers/CombatReader.cs` | 손패, 사용 가능 여부와 타깃, 적의 의도 |
| `src/Readers/MapShop.cs` | 지도 좌표와 연결, 현재 갈 수 있는 지점, 상점 재고와 가격 |
| `src/Readers/Choices.cs` | 카드 보상·넘기기, 선택·강화, 이벤트·고대 존재, 휴식 |
| `src/Readers/FeatureRouter.cs` | 화면 우선순위, 기능 단위 예외 격리 |
| `src/SceneIndex.cs` | 씬 컨트롤 인덱스, HUD에서 사용할 컨트롤과 그림 연결 |
| `src/Bridge.cs` | 모드 진입점, 스냅샷 발행과 연결 상태 |

## 게임 내 런 HUD

브리지 1.4.0은 9개 결정 화면의 현재 게임 컨트롤에 HUD를 붙입니다. `RunHud.cs`가 화면 수명, 입력과 추천 유효성을 관리하고, `RunHudView.cs`와 `HudMarks.cs`가 패널·카드 배지·대상·지도 경로를 표시합니다. 전투의 뽑을 카드와 동료 손패는 로컬에서 읽습니다. 캐릭터별 에너지 카운터는 게임이 원래 위치에서 그립니다. 두 굵기의 경기천년바탕과 라이선스는 DLL에 포함합니다.

앱이 `hud-settings-v2.json`에 표시 설정과 클라이언트 식별자를 발행합니다. 마지막 언어·위치·크기·표시 설정은 앱 종료 후에도 적용됩니다. 게임이 화면의 표시와 입력을 맡으면 스냅샷에 `hudOwner=mod`, `hudProtocol=2`, `hudRevision`을 보냅니다. 앱은 `hud-v2.json`으로 판단 결과를 반환합니다. 게임은 세션·화면·판단 리비전·클라이언트, 수동 요청 시 요청 번호까지 검사합니다. 응답 하트비트는 2초, 만료는 6초입니다. 스크롤 중에는 게임 컨트롤의 위치를 다시 읽어 표식을 이동합니다.

## 데스크톱 연결

브리지가 `~/.spire-visor/bridge-v1.json`을 기록합니다. 개발용 출력 디렉터리는 `SPIRE_VISOR_BRIDGE_DIR` 환경 변수로 변경할 수 있습니다. 게임 스레드는 최근 상태만 전달하고, 백그라운드 작업자가 JSON 직렬화와 파일 교체를 수행합니다. 상태가 그대로면 1초마다 파일 수정 시각만 갱신합니다. `session`과 `seq`로 실제 상태 변경을 구분합니다.

브리지 1.1.0은 손패의 카드 인스턴스마다 고유 키를 부여합니다. `combatTurn`의 `playerTurn`과 `ready`는 플레이어 차례와 입력 가능 상태를 구분합니다. `plays`에는 이번 턴에 로컬 플레이어가 사용을 마친 카드 키와 그 대상 ID가 순서대로 담깁니다. `interruptions`는 드로우, 버리기, 물약, 자동 사용 등 연계를 중단할 사건의 수입니다.

화면 이름은 `idle`, `reward`, `selection`, `upgrade`, `combat`, `map`, `shop`, `rest`, `event`, `ancient`입니다. 화면별 선택지는 `options`에 있으며 `enabled`는 게임에서 입력할 수 있는 상태를 나타냅니다. 지도는 화면 밖 노드를 포함해 `map.nodes[].children`으로 연결을 전달합니다.
