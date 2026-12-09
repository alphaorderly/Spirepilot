"""Publish validated GitHub Actions packages using the version from Cargo.toml."""
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

ASSETS = (
    ("windows-x64", "SpireVisor-Windows-x64-Setup.exe"),
    ("macos-arm64", "SpireVisor-macOS-arm64.zip"),
)
VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
TAG_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
NOTES = """Windows에서는 설치용 EXE를 실행하세요. Apple Silicon Mac에서는 ZIP을 풀고 Spire Visor.app을 여세요.

두 앱 모두 게임 브리지를 내장합니다. 게임을 종료하고 앱의 **설정 → Steam 게임에 브리지 설치 / 갱신**을 선택한 뒤 게임을 다시 시작하세요.

이미 Spire Visor를 사용 중이라면 앱 내 자동 업데이트로 새 버전을 바로 설치할 수 있습니다."""


def api(path, *args):
    return json.loads(subprocess.check_output(["gh", "api", path, *args]))


def read_cargo_version(cargo_toml: Path = Path("Cargo.toml")) -> str:
    with cargo_toml.open("rb") as source:
        version = tomllib.load(source)["package"]["version"]
    if not VERSION_RE.fullmatch(version):
        raise SystemExit(f"Expected a numeric major.minor.patch version in {cargo_toml}, got {version!r}")
    return version


def parse_tag_tuple(tag: str) -> tuple[int, int, int] | None:
    match = TAG_RE.fullmatch(tag.strip())
    if not match:
        return None
    return int(match.group(1)), int(match.group(2)), int(match.group(3))


def fetch_releases(repo: str) -> list[dict]:
    release_pages = api(f"repos/{repo}/releases?per_page=100", "--paginate", "--slurp")
    return [r for page in release_pages for r in page]


def latest_published_tag(releases: list[dict], exclude_tag: str = "") -> str | None:
    best: tuple[tuple[int, int, int], str] | None = None
    for rel in releases:
        if rel.get("draft") or rel.get("prerelease"):
            continue
        tag = rel.get("tag_name") or ""
        if not tag or tag == exclude_tag:
            continue
        parsed = parse_tag_tuple(tag)
        if parsed and (best is None or parsed > best[0]):
            best = (parsed, tag)
    return best[1] if best else None


def generate_changelog(repo: str, tag: str, sha: str, previous_tag: str | None) -> str:
    cmd = [
        "gh", "api", "-X", "POST", f"repos/{repo}/releases/generate-notes",
        "-f", f"tag_name={tag}",
        "-f", f"target_commitish={sha}",
    ]
    if previous_tag:
        cmd.extend(["-f", f"previous_tag_name={previous_tag}"])
    try:
        data = json.loads(subprocess.check_output(cmd))
        return (data.get("body") or "").strip()
    except subprocess.CalledProcessError:
        return ""


def build_manifest(
    *,
    repo: str,
    version: str,
    tag: str,
    sha: str,
    published_at: str,
    notes: str,
    asset_records: list[tuple[str, str, str, int]],
) -> dict:
    assets_map = {}
    for platform_key, name, digest_hex, size in asset_records:
        assets_map[platform_key] = {
            "name": name,
            "url": f"https://github.com/{repo}/releases/download/{tag}/{name}",
            "sha256": digest_hex,
            "size": size,
        }
    return {
        "schema": 1,
        "version": version,
        "tag": tag,
        "sha": sha,
        "published_at": published_at,
        "repo": repo,
        "release_url": f"https://github.com/{repo}/releases/tag/{tag}",
        "notes": notes[:4000],
        "assets": assets_map,
    }


def build_checksums(asset_records: list[tuple[str, str, str, int]]) -> str:
    return "".join(f"{digest_hex}  {name}\n" for _, name, digest_hex, _ in asset_records)


def main() -> None:
    repo = os.environ["GITHUB_REPOSITORY"]
    sha = os.environ["GITHUB_SHA"]
    run = os.environ["GITHUB_RUN_ID"]
    version = read_cargo_version()
    tag = "v" + version
    releases = fetch_releases(repo)

    release = next((r for r in releases if r["tag_name"] == tag), None)
    if release and not release["draft"]:
        print(f"Release {tag} already published.")
        return
    if release and release["target_commitish"] != sha:
        raise SystemExit(f"Draft {tag} belongs to a different commit.")

    rows = sorted(
        (r for r in api(f"repos/{repo}/actions/runs/{run}/artifacts?per_page=100")["artifacts"] if not r["expired"]),
        key=lambda r: r["id"],
    )
    artifacts = {r["name"]: r for r in rows}
    with tempfile.TemporaryDirectory() as temp:
        temp_dir = Path(temp)
        paths: list[str] = []
        asset_records: list[tuple[str, str, str, int]] = []
        for platform_key, name in ASSETS:
            if name not in artifacts:
                raise SystemExit(f"Missing required artifact {name!r}; found: {sorted(artifacts)}")
            a = artifacts[name]
            path = temp_dir / name
            with path.open("wb") as out:
                subprocess.run(
                    ["gh", "api", f"repos/{repo}/actions/artifacts/{a['id']}/zip"],
                    stdout=out,
                    check=True,
                )
            data = path.read_bytes()
            digest_hex = hashlib.sha256(data).hexdigest()
            if "sha256:" + digest_hex != a["digest"]:
                raise SystemExit(f"Artifact checksum mismatch: {name}")
            paths.append(str(path))
            asset_records.append((platform_key, name, digest_hex, len(data)))

        prev_tag = latest_published_tag(releases, exclude_tag=tag)
        changelog = generate_changelog(repo, tag, sha, prev_tag)
        published_at = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

        manifest = build_manifest(
            repo=repo,
            version=version,
            tag=tag,
            sha=sha,
            published_at=published_at,
            notes=changelog,
            asset_records=asset_records,
        )
        manifest_path = temp_dir / "latest.json"
        manifest_path.write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        checksums_path = temp_dir / "SHA256SUMS.txt"
        checksums_path.write_text(build_checksums(asset_records), encoding="utf-8")
        paths.extend([str(checksums_path), str(manifest_path)])

        body = NOTES if not changelog else f"{NOTES}\n\n{changelog}"
        notes_path = temp_dir / "notes.md"
        notes_path.write_text(body + "\n", encoding="utf-8")

        if release:
            subprocess.run(
                ["gh", "release", "upload", tag, *paths, "--repo", repo, "--clobber"],
                check=True,
            )
            subprocess.run(
                [
                    "gh", "release", "edit", tag,
                    "--repo", repo,
                    "--title", f"Spire Visor {tag}",
                    "--notes-file", str(notes_path),
                    "--draft=false",
                    "--latest",
                ],
                check=True,
            )
        else:
            cmd = [
                "gh", "release", "create", tag, *paths,
                "--repo", repo,
                "--target", sha,
                "--title", f"Spire Visor {tag}",
                "--notes-file", str(notes_path),
                "--latest",
            ]
            if not changelog:
                cmd.append("--generate-notes")
            subprocess.run(cmd, check=True)
        print(f"Published release {tag} with {len(paths)} assets.")


if __name__ == "__main__":
    main()
