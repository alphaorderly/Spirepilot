"""Package the native app and the embedded game bridge on the target OS."""
import argparse
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import uuid

ROOT = Path(__file__).resolve().parents[1]


def publish(artifact, out):
    # Files moved from a private Windows temp directory retain its restricted ACL.
    # Create the public artifact in the requested output directory so it inherits access there.
    pending = out / f".{artifact.name}.{uuid.uuid4().hex}.tmp"
    try:
        with artifact.open("rb") as source, pending.open("xb") as dest:
            shutil.copyfileobj(source, dest)
        os.replace(pending, out / artifact.name)
    finally:
        pending.unlink(missing_ok=True)


def bundle_local_weights(models_dir: Path):
    dev_dir = ROOT / "ext/spire-mentor/sts2-pycli/data/e2e"
    if not dev_dir.is_dir():
        return
    files = sorted(dev_dir.glob("*.e2ew"))
    if not files:
        return
    models_dir.mkdir(parents=True, exist_ok=True)
    for weight in files:
        shutil.copy2(weight, models_dir / weight.name)


def bundle_spirenet_server(dest_dir: Path):
    src = ROOT / "vendor" / "spirenet-server"
    if not (src / "server" / "advisor_server.py").is_file():
        return
    if dest_dir.exists():
        shutil.rmtree(dest_dir)
    shutil.copytree(
        src,
        dest_dir,
        ignore=shutil.ignore_patterns("__pycache__", "*.pyc", ".venv", "*.pt", "tests"),
    )


def windows(work, out, binary, version):
    app = work / "Spirepilot"
    app.mkdir()
    shutil.copy2(binary, app / "Spirepilot.exe")
    bundle_local_weights(app / "models")
    bundle_spirenet_server(app / "spirenet-server")
    nsis = os.environ.get("MAKENSIS") or shutil.which("makensis") or Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
    setup = work / "Spirepilot-Windows-x64-Setup.exe"
    subprocess.run([str(nsis), "/V2", f"/DVERSION={version}", f"/DSOURCE={app}",
                    f"/DOUTFILE={setup}", str(ROOT / "packaging/windows/installer.nsi")], check=True)
    publish(setup, out)


def macos(work, out, binary, version, min_os="11.0"):
    app = work / "Spirepilot.app"
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copy2(binary, contents / "MacOS/Spirepilot")
    shutil.copy2(ROOT / "packaging/macos/spirepilot.icns", contents / "Resources/Spirepilot.icns")
    bundle_local_weights(contents / "Resources/models")
    bundle_spirenet_server(contents / "Resources/spirenet-server")
    with (contents / "Info.plist").open("wb") as file:
        plistlib.dump({
            "CFBundlePackageType": "APPL", "CFBundleExecutable": "Spirepilot",
            "CFBundleName": "Spirepilot", "CFBundleDisplayName": "Spirepilot",
            "CFBundleIdentifier": "app.spirepilot.coach", "CFBundleIconFile": "Spirepilot",
            "CFBundleVersion": version, "CFBundleShortVersionString": version,
            "LSMinimumSystemVersion": min_os,
            "NSHighResolutionCapable": True,
        }, file)
    subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
    subprocess.run(["codesign", "--verify", "--strict", str(app)], check=True)
    archive = work / "Spirepilot-macOS-arm64.zip"
    subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
    publish(archive, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "out")
    args = parser.parse_args()
    version = os.environ.get("SPIREPILOT_APP_VERSION", "").strip()
    if not version:
        with (ROOT / "Cargo.toml").open("rb") as file:
            version = tomllib.load(file)["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        parser.error("Expected a numeric major.minor.patch version")
    if sys.platform not in ("win32", "darwin"):
        parser.error("Run on Windows x64 or Apple Silicon macOS")
    host = subprocess.check_output(["rustc", "-vV"], text=True)
    triple = "x86_64-pc-windows-msvc" if sys.platform == "win32" else "aarch64-apple-darwin"
    if f"host: {triple}" not in host:
        parser.error(f"Expected {triple} Rust host")
    requested = os.environ.get("CARGO_BUILD_TARGET")
    if requested and requested != triple:
        parser.error(f"Packaging expects native target {triple}")
    build_env = os.environ.copy()
    macos_min_os = build_env.get("MACOSX_DEPLOYMENT_TARGET", "").strip() or "11.0"
    if sys.platform == "darwin":
        build_env["MACOSX_DEPLOYMENT_TARGET"] = macos_min_os
    subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, env=build_env, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = ROOT / target / (requested or "") / "release" / ("spirepilot.exe" if sys.platform == "win32" else "spirepilot")
    out = args.output.resolve()
    out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=out, prefix=".package-") as temp:
        if sys.platform == "win32":
            windows(Path(temp), out, binary, version)
        else:
            macos(Path(temp), out, binary, version, min_os=macos_min_os)


if __name__ == "__main__":
    main()
