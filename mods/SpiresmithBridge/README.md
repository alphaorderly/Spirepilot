# Spiresmith Bridge

게임의 공식 모드 로더가 `dist/SpiresmithBridge.dll`을 불러옵니다. `dist/SpiresmithBridge.json`과 DLL은 게임의 `mods/SpiresmithBridge/`에 함께 설치합니다. 게임이 처음 모드를 사용할 때는 게임 내 모드 설정에서 모드를 활성화하고 재시작합니다.

## 게임 업데이트 후 점검

Python 3와 .NET SDK가 있는 환경에서 설치된 게임을 지정합니다. 게임 폴더, macOS 앱 번들, `data_sts2_*` 폴더를 지정할 수 있습니다.

```sh
python mods/SpiresmithBridge/build.py "/path/to/Slay the Spire 2" --check
python mods/SpiresmithBridge/build.py "/path/to/Slay the Spire 2"
```

첫 명령은 해당 게임의 `sts2.dll`과 `GodotSharp.dll`에 대해 바인딩을 확인합니다. 두 번째 명령은 배포 DLL을 갱신합니다. 새 게임 버전에서 API가 바뀌면 진단에 표시된 리더의 필드와 화면 판별을 수정한 후, 해당 화면 한 곳에서 실제 값과 위치를 확인합니다.

| 수정 대상 | 역할 |
| --- | --- |
| `src/Readers/RunReader.cs` | 플레이어, 덱, 저장 경로와 런 시작 시각, 카드 수치 |
| `src/Readers/CombatReader.cs` | 손패, 사용 가능 여부와 타깃, 적의 의도 |
| `src/Readers/MapShop.cs` | 지도 좌표와 연결, 현재 갈 수 있는 지점, 상점 재고와 가격 |
| `src/Readers/Choices.cs` | 카드 보상·넘기기, 선택·강화, 이벤트·고대 존재, 휴식 |
| `src/Readers/FeatureRouter.cs` | 화면 우선순위, 기능 단위 예외 격리 |
| `src/SceneIndex.cs` | 씬 컨트롤 인덱스, 표시된 컨트롤의 위치와 크기 |
| `src/Bridge.cs` | 모드 진입점, 스냅샷 발행과 연결 상태 |

## 데스크톱 연결

브리지가 `~/.spiresmith/bridge-v1.json`을 기록합니다. 개발용 출력 디렉터리는 `SPIRESMITH_BRIDGE_DIR` 환경 변수로 변경할 수 있습니다. 게임 스레드는 최근 상태만 전달하고, 백그라운드 작업자가 JSON 직렬화와 파일 교체를 수행합니다. 상태가 그대로면 1초마다 파일 수정 시각만 갱신합니다. `session`과 `seq`로 실제 상태 변경을 구분합니다.

브리지 1.1.0은 손패의 카드 인스턴스마다 고유 키를 부여합니다. `combatTurn`의 `playerTurn`과 `ready`는 플레이어 차례와 입력 가능 상태를 구분합니다. `plays`에는 이번 턴에 로컬 플레이어가 사용을 마친 카드 키와 그 대상 ID가 순서대로 담깁니다. `interruptions`는 드로우, 버리기, 물약, 자동 사용 등 연계를 중단할 사건의 수입니다.

화면 이름은 `idle`, `reward`, `selection`, `upgrade`, `combat`, `map`, `shop`, `rest`, `event`, `ancient`입니다. 화면별 선택지는 `options`에 있으며 `enabled`는 게임에서 입력할 수 있는 상태를 나타냅니다. 지도는 화면 밖 노드를 포함해 `map.nodes[].children`으로 연결을 전달합니다.

컨트롤의 `x`, `y`는 게임 클라이언트 영역 안에서 정규화한 중앙점입니다. `width`, `height`는 회전과 배율을 반영한 경계 사각형의 정규화 크기입니다. 스크롤과 애니메이션 중에는 화면 밖 좌표도 발생합니다. `window`는 데스크톱의 실제 게임 클라이언트 사각형입니다. Windows는 `units=pixels`를, macOS의 AppKit 경로는 `units=points`를 반환합니다. 데스크톱의 원점은 주 모니터 좌측 상단입니다. headless 실행에서는 컨트롤 좌표를 생략합니다.
