"""Open the packaged app with one isolated, offline reward and check its egui overlay."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path, help="Spiresmith portable ZIP, .app or executable")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="spiresmith-smoke-") as temp:
        folder = Path(temp)
        binary = args.package.resolve()
        if binary.suffix == ".zip":
            if sys.platform == "darwin":
                subprocess.run(["ditto", "-x", "-k", binary, folder], check=True)
                binary = folder / "Spiresmith.app"
            else:
                with zipfile.ZipFile(binary) as archive:
                    with archive.open("Spiresmith/Spiresmith.exe") as source:
                        binary = folder / "Spiresmith.exe"
                        with binary.open("wb") as file:
                            shutil.copyfileobj(source, file)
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
        subprocess.run([binary, "--replay", ROOT / "tests/replays/reward.json"],
                       env=env, check=True, timeout=35, startupinfo=startup)
        result = json.loads(report.read_text(encoding="utf-8"))
        if (result["screen"] != "reward" or result["overlayFrames"] < 1 or result["compared"] != 4
                or not result["recommendation"] or not result["koreanFont"]):
            raise SystemExit(f"Reward overlay failed: {result}")
        print(json.dumps(result, ensure_ascii=True))


if __name__ == "__main__":
    main()
