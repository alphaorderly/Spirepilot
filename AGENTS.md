# Spirepilot 에이전트 지침

## 작업 완료 전 필수: 앱 재빌드

코드나 리소스를 바꾼 작업은 끝났다고 보고하기 전에 반드시 앱을 새로 빌드합니다. 빌드가 실패하면 완료로 보고하지 않습니다.

1. `mods/SpirepilotBridge/src/`를 바꿨다면 먼저 모드 DLL을 다시 만듭니다. 앱이 `dist/SpirepilotBridge.dll`을 내장해 게임에 설치하므로 이 단계를 건너뛰면 게임에는 예전 모드가 남습니다.

   ```sh
   python3 mods/SpirepilotBridge/build.py "$HOME/Library/Application Support/Steam/steamapps/common/Slay the Spire 2"
   ```

2. 앱을 릴리스로 빌드하고 패키징합니다. `out/Spirepilot-macOS-arm64.zip` (Windows에서는 `out/Spirepilot-Windows-x64-Setup.exe`)이 갱신됩니다.

   ```sh
   python3 scripts/package-native.py
   ```

3. macOS 실행용 `out/Spirepilot.app`을 새 패키지로 교체합니다.

   ```sh
   rm -rf out/Spirepilot.app && ditto -x -k out/Spirepilot-macOS-arm64.zip out
   ```

4. 새 앱으로 게임에 모드를 설치하고, 설치된 DLL이 빌드 결과와 같은지 확인합니다. 게임은 재시작해야 새 모드를 불러옵니다.

   ```sh
   out/Spirepilot.app/Contents/MacOS/Spirepilot --install-bridge
   cmp mods/SpirepilotBridge/dist/SpirepilotBridge.dll "$HOME/Library/Application Support/Steam/steamapps/common/Slay the Spire 2/SlayTheSpire2.app/Contents/MacOS/mods/SpirepilotBridge/SpirepilotBridge.dll"
   ```

완료 보고에는 실행한 명령과 결과(성공 여부, 실패 시 출력)를 포함합니다.
