# Spire Visor 에이전트 지침

## 필수: 변경 시 버전 올리기 (마이너 / 패치 구분)

코드, 리소스, 브리지, 패키징 등 프로젝트에 변경을 가하는 작업은 앱을 재빌드하거나 커밋하기 전에 **반드시 `Cargo.toml`의 `[package].version` (`MAJOR.MINOR.PATCH`)을 올리고 `Cargo.lock`도 함께 갱신**해야 합니다. 버전을 올리지 않은 채 작업을 완료하거나 푸시하지 않습니다.

- `Cargo.toml`의 `version`이 앱 표시 버전, macOS/Windows 패키지 버전, GitHub Release 태그(`vX.Y.Z`), 앱 내 자동 업데이터의 단일 기준(Single Source of Truth)입니다.
- 이미 배포된 버전 태그가 존재하면 CI 릴리즈가 건너뛰어지므로, `main`에 반영될 변경에는 반드시 이전보다 높은 새 버전이 포함되어야 합니다.
- 변경 성격에 따라 **마이너**와 **패치**를 명확히 구분해 올립니다:
  - **마이너 증가 (`X.(Y+1).0`)**: 새 기능 추가, UI/UX 개편, AI/RL 엔진 추가·교체, 브리지/프로토콜 확장 등 사용자 체감 기능이나 구조가 확장되는 변경 (`feat` 성격). 마이너를 올릴 때 패치는 `0`으로 초기화합니다.
  - **패치 증가 (`X.Y.(Z+1)`)**: 버그 수정, 안정화, 성능·지연 개선, 리팩터링, 문구·스타일 미세 조정, 빌드·CI·문서·지침 수정 등 기존 기능 범위 내 변경 (`fix`, `perf`, `refactor`, `chore`, `docs` 성격).
  - **메이저 증가 (`(X+1).0.0`)**: 사용자가 명시적으로 요청하거나 대규모 호환성 변경이 있을 때만 올립니다.
- `Cargo.toml` 수정 후에는 `cargo check` 등으로 `Cargo.lock`의 `spire-visor` 버전을 동기화해 `cargo build --release --locked`가 실패하지 않도록 합니다.
- 완료 보고에는 **변경 전 버전 → 변경 후 버전**과 마이너/패치 선택 이유를 반드시 명시합니다.

## 작업 완료 전 필수: 앱 재빌드

코드나 리소스를 바꾼 작업은 끝났다고 보고하기 전에 반드시 앱을 새로 빌드합니다. 빌드가 실패하면 완료로 보고하지 않습니다.

1. `mods/SpireVisorBridge/src/`를 바꿨다면 먼저 모드 DLL을 다시 만듭니다. 앱이 `dist/SpireVisorBridge.dll`을 내장해 게임에 설치하므로 이 단계를 건너뛰면 게임에는 예전 모드가 남습니다.

   ```sh
   python3 mods/SpireVisorBridge/build.py "$HOME/Library/Application Support/Steam/steamapps/common/Slay the Spire 2"
   ```

2. 앱을 릴리스로 빌드하고 패키징합니다. `out/SpireVisor-macOS-arm64.zip` (Windows에서는 `out/SpireVisor-Windows-x64-Setup.exe`)이 갱신됩니다.

   ```sh
   python3 scripts/package-native.py
   ```

3. macOS 실행용 `out/Spire Visor.app`을 새 패키지로 교체합니다.

   ```sh
   rm -rf "out/Spire Visor.app" && ditto -x -k out/SpireVisor-macOS-arm64.zip out
   ```

4. 새 앱으로 게임에 모드를 설치하고, 설치된 DLL이 빌드 결과와 같은지 확인합니다. 게임은 재시작해야 새 모드를 불러옵니다.

   ```sh
   "out/Spire Visor.app/Contents/MacOS/Spire Visor" --install-bridge
   cmp mods/SpireVisorBridge/dist/SpireVisorBridge.dll "$HOME/Library/Application Support/Steam/steamapps/common/Slay the Spire 2/SlayTheSpire2.app/Contents/MacOS/mods/SpireVisorBridge/SpireVisorBridge.dll"
   ```

완료 보고에는 실행한 명령과 결과(성공 여부, 실패 시 출력)를 포함합니다.
