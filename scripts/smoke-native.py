"""Open the packaged app with one isolated, offline reward and check its reward screen without AI."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path, help="Windows installer, zipped macOS app, .app or native executable")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="spiresmith-smoke-") as temp:
        folder = Path(temp)
        binary = args.package.resolve()
        if binary.name.endswith("-Setup.exe"):
            sevenzip = shutil.which("7z") or next((p for p in (
                Path(os.environ.get("ProgramFiles", "")) / "7-Zip/7z.exe",
                Path(os.environ.get("ProgramData", "")) / "chocolatey/tools/7z.exe"
            ) if p.is_file()), "7z")
            subprocess.run([sevenzip, "e", "-y", f"-o{folder}", binary, "Spiresmith.exe"],
                           check=True, stdout=subprocess.DEVNULL)
            binary = folder / "Spiresmith.exe"
            # WGL imports its core API at process startup. Keep static imports and
            # dynamically loaded GL entry points on the same driver in hosted CI.
            if driver := os.environ.get("SPIRESMITH_CI_GL_DIRECTORY"):
                for dll in Path(driver).glob("*.dll"):
                    shutil.copyfile(dll, folder / dll.name)
        elif binary.suffix == ".zip":
            subprocess.run(["ditto", "-x", "-k", binary, folder], check=True)
            binary = folder / "Spiresmith.app"
        if binary.suffix == ".app":
            binary = binary / "Contents/MacOS/Spiresmith"
        report = folder / "view.json"
        env = {**os.environ, "SPIRESMITH_DATA_DIR": str(folder / "settings"),
               "SPIRESMITH_SMOKE": "1", "SPIRESMITH_SMOKE_REPORT": str(report)}
        if sys.platform == "win32":
            startup = subprocess.STARTUPINFO()
            startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
            startup.wShowWindow = subprocess.SW_HIDE
        else:
            startup = None
        game = folder / "game"
        game.mkdir()
        subprocess.run([binary, "--install-bridge"], env={**env, "SPIRESMITH_GAME_DIR": str(game)},
                       check=True, timeout=10, startupinfo=startup)
        for name in ["SpiresmithBridge.dll", "SpiresmithBridge.json"]:
            installed = game / "mods/SpiresmithBridge" / name
            if installed.read_bytes() != (ROOT / "mods/SpiresmithBridge/dist" / name).read_bytes():
                raise SystemExit(f"Embedded bridge differs from the release source: {name}")
        snapshot = folder / "bridge-v1.json"
        snapshot.write_text(json.dumps({
            "protocol": 1,
            "gameVersion": "v0.111.1",
            "session": "smoke-test",
            "connected": True,
            "screen": "reward",
            "run": {
                "character": "IRONCLAD",
                "players": 1,
                "floor": 4,
                "act": 1,
                "hp": 75,
                "maxHp": 80,
                "gold": 134,
                "deck": [],
                "relics": [],
                "potions": [],
            },
            "options": [
                {"id": "BODY_SLAM", "modelId": "BODY_SLAM", "kind": "card", "name": "몸통 박치기", "description": "방어도만큼의 피해를 줍니다.", "cardType": "Attack", "rarity": "Common", "enabled": True, "cost": 1, "x": 0.32639, "y": 0.57037, "width": 0.11904, "height": 0.31259, "key": "reward:0:BODY_SLAM"},
                {"id": "SPITE", "modelId": "SPITE", "kind": "card", "name": "악의", "description": "피해를 5 줍니다.", "cardType": "Attack", "rarity": "Uncommon", "enabled": True, "cost": 0, "x": 0.5, "y": 0.57037, "width": 0.11904, "height": 0.31259, "key": "reward:1:SPITE"},
                {"id": "IRON_WAVE", "modelId": "IRON_WAVE", "kind": "card", "name": "철의 파동", "description": "방어도를 5 얻습니다. 피해를 5 줍니다.", "cardType": "Attack", "rarity": "Common", "enabled": True, "cost": 1, "x": 0.67361, "y": 0.57037, "width": 0.11904, "height": 0.31259, "key": "reward:2:IRON_WAVE"},
                {"id": "SKIP", "kind": "skip", "name": "넘기기", "description": "넘기기", "enabled": True, "x": 0.5, "y": 0.85231, "width": 0.1369, "height": 0.06759, "key": "reward:3:SKIP"},
            ],
            "enemies": [],
            "map": {},
            "language": "kor",
            "window": {"x": 80, "y": 80, "width": 1280, "height": 720, "units": "pixels", "scale": 1.0, "focused": True, "minimized": False},
            "seq": 1,
        }), encoding="utf-8")
        launched = subprocess.run([binary, "--replay", snapshot],
                                  env=env, capture_output=True, timeout=35, startupinfo=startup)
        if launched.returncode:
            raise SystemExit(f"App exited {launched.returncode}: {launched.stderr.decode(errors='replace')}")
        result = json.loads(report.read_text(encoding="utf-8"))
        if (result["screen"] != "reward" or result["overlayFrames"] != 0 or result["renderedOptions"] != 4
                or result["recommendation"] is not None or not result["koreanFont"]):
            raise SystemExit(f"Offline reward screen failed: {result}")
        print(json.dumps(result, ensure_ascii=True))


if __name__ == "__main__":
    main()
