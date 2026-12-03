"""Publish the two packages validated in this GitHub Actions run."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

ASSETS = ("Spirepilot-Windows-x64-Setup.exe", "Spirepilot-macOS-arm64.zip")
NOTES = """Windows에서는 설치용 EXE를 실행하세요. Apple Silicon Mac에서는 ZIP을 풀고 Spirepilot.app을 여세요.

두 앱 모두 게임 브리지를 내장합니다. 게임을 종료하고 앱의 **설정 → Steam 게임에 브리지 설치 / 갱신**을 선택한 뒤 게임을 다시 시작하세요."""


def api(path, *args):
    return json.loads(subprocess.check_output(["gh", "api", path, *args]))


def main():
    repo = os.environ["GITHUB_REPOSITORY"]
    sha = os.environ["GITHUB_SHA"]
    run = os.environ["GITHUB_RUN_ID"]
    with Path("Cargo.toml").open("rb") as source:
        version = tomllib.load(source)["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit("Expected a numeric release version")
    tag = "v" + version
    pages = api(f"repos/{repo}/releases?per_page=100", "--paginate", "--slurp")
    release = next((r for page in pages for r in page if r["tag_name"] == tag), None)
    if release and not release["draft"]:
        print(f"Release {tag} already published.")
        return
    if release and release["target_commitish"] != sha:
        raise SystemExit(f"Draft {tag} belongs to a different commit.")
    rows = api(f"repos/{repo}/actions/runs/{run}/artifacts")["artifacts"]
    artifacts = {r["name"]: r for r in rows if not r["expired"]}
    with tempfile.TemporaryDirectory() as temp:
        paths = []
        for name in ASSETS:
            a = artifacts[name]
            path = Path(temp) / name
            with path.open("wb") as out:
                subprocess.run(["gh", "api", f"repos/{repo}/actions/artifacts/{a['id']}/zip"], stdout=out, check=True)
            if "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest() != a["digest"]:
                raise SystemExit(f"Artifact checksum mismatch: {name}")
            paths.append(str(path))
        notes = Path(temp) / "notes.md"
        notes.write_text(NOTES, encoding="utf-8")
        if release:
            subprocess.run(["gh", "release", "upload", tag, *paths, "--repo", repo, "--clobber"], check=True)
            subprocess.run(["gh", "release", "edit", tag, "--repo", repo, "--draft=false"], check=True)
        else:
            subprocess.run(["gh", "release", "create", tag, *paths, "--repo", repo, "--target", sha,
                            "--title", f"Spirepilot {tag}", "--notes-file", str(notes), "--generate-notes"], check=True)


if __name__ == "__main__":
    main()
