"""Package the native app and the embedded game bridge on the target OS."""
import argparse
import hashlib
import json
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
import zipfile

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


def package_bridge(work, out):
    folder = ROOT / "mods/SpiresmithBridge/dist"
    manifest = "SpiresmithBridge.json"
    version = json.loads((folder / manifest).read_text(encoding="utf-8"))["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Invalid bridge version")
    archive = work / f"SpiresmithBridge-{version}.zip"
    hashes = {}
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
        for name in [manifest, "SpiresmithBridge.dll"]:
            data = (folder / name).read_bytes()
            hashes[name] = hashlib.sha256(data).hexdigest()
            z.writestr("SpiresmithBridge/" + name, data)
        z.writestr("SpiresmithBridge/.spiresmith-install.json", json.dumps({"files": hashes}))
    publish(archive, out)


def windows(work, out, binary, version, portable_only):
    app = work / "Spiresmith"
    app.mkdir()
    shutil.copy2(binary, app / "Spiresmith.exe")
    archive = work / "Spiresmith-Windows-x64.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.write(app / "Spiresmith.exe", "Spiresmith/Spiresmith.exe")
    outputs = [archive]
    if not portable_only:
        nsis = os.environ.get("MAKENSIS") or shutil.which("makensis") or Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
        setup = work / "Spiresmith-Windows-x64-Setup.exe"
        subprocess.run([str(nsis), "/V2", f"/DVERSION={version}", f"/DSOURCE={app}",
                        f"/DOUTFILE={setup}", str(ROOT / "packaging/windows/installer.nsi")], check=True)
        outputs.append(setup)
    for artifact in outputs:
        publish(artifact, out)


def macos(work, out, binary, version):
    app = work / "Spiresmith.app"
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copy2(binary, contents / "MacOS/Spiresmith")
    shutil.copy2(ROOT / "packaging/macos/spiresmith.icns", contents / "Resources/Spiresmith.icns")
    with (contents / "Info.plist").open("wb") as file:
        plistlib.dump({
            "CFBundlePackageType": "APPL", "CFBundleExecutable": "Spiresmith",
            "CFBundleName": "Spiresmith", "CFBundleDisplayName": "Spiresmith",
            "CFBundleIdentifier": "app.spiresmith.coach", "CFBundleIconFile": "Spiresmith",
            "CFBundleVersion": version, "CFBundleShortVersionString": version,
            "NSHighResolutionCapable": True,
        }, file)
    subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
    subprocess.run(["codesign", "--verify", "--strict", str(app)], check=True)
    archive = work / "Spiresmith-macOS-arm64.zip"
    subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
    publish(archive, out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "out")
    parser.add_argument("--portable-only", action="store_true", help="Skip the optional Windows setup executable")
    args = parser.parse_args()
    with (ROOT / "Cargo.toml").open("rb") as file:
        version = os.environ.get("SPIRESMITH_VERSION") or tomllib.load(file)["package"]["version"]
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
    subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = ROOT / target / (requested or "") / "release" / ("spiresmith.exe" if sys.platform == "win32" else "spiresmith")
    out = args.output.resolve()
    out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=out, prefix=".package-") as temp:
        if sys.platform == "win32":
            windows(Path(temp), out, binary, version, args.portable_only)
        else:
            macos(Path(temp), out, binary, version)
        package_bridge(Path(temp), out)


if __name__ == "__main__":
    main()
