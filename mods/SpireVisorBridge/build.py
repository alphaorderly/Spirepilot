"""Build (or check) the bridge against the assemblies from the selected STS2 installation."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent


def find_references(location):
    if location.is_file():
        location = location.parent
    for folder in (location, *location.glob("data_sts2_*"),
                   *location.glob("Contents/Resources/data_sts2_*"),
                   *location.glob("*.app/Contents/Resources/data_sts2_*")):
        if (folder / "sts2.dll").is_file() and (folder / "GodotSharp.dll").is_file():
            return folder.resolve()
    raise SystemExit(f"Select the installed game or its data_sts2 directory: {location}")


def compiler_path():
    sdk_rows = subprocess.check_output(["dotnet", "--list-sdks"], text=True).splitlines()
    versions = [re.fullmatch(r"(\S+) \[(.+)\]", row) for row in sdk_rows]
    sdks = [Path(m[2]) / m[1] for m in versions if m]
    if not sdks:
        raise SystemExit("A .NET SDK is required to compile SpireVisorBridge.")
    return sdks[-1] / "Roslyn/bincore/csc.dll"


def latest_runtime_folder():
    rows = subprocess.check_output(["dotnet", "--list-runtimes"], text=True).splitlines()
    runtimes = [m for line in rows if (m := re.fullmatch(r"Microsoft\.NETCore\.App ([\d.]+) \[(.+)\]", line))]
    if not runtimes:
        raise SystemExit("No compatible .NET runtime found.")
    runtime = max(runtimes, key=lambda m: tuple(map(int, m[1].split("."))))
    return runtime[1], Path(runtime[2]) / runtime[1]


def publicize_sts2(references, work, compiler):
    version, folder = latest_runtime_folder()
    tool = work / "publicizer.dll"
    assemblies = [
        "System.Private.CoreLib", "System.Runtime", "System.Console", "System.Collections",
        "System.Reflection.Metadata", "System.Reflection.Primitives", "System.Collections.Immutable",
        "System.Security.Cryptography", "System.Memory", "System.IO.FileSystem",
    ]
    subprocess.run(
        ["dotnet", str(compiler), "-nologo", "-nostdlib+", "-target:exe", "-langversion:latest", "-nullable:enable",
         f"-out:{tool}", *[f"-r:{folder / (n + '.dll')}" for n in assemblies if (folder / (n + '.dll')).is_file()],
         str(ROOT / "publicizer.cs")],
        check=True,
    )
    tool.with_suffix(".runtimeconfig.json").write_text(json.dumps({"runtimeOptions": {
        "framework": {"name": "Microsoft.NETCore.App", "version": version}}}), encoding="utf-8")
    out_dll = work / "sts2.publicized.dll"
    subprocess.run(["dotnet", str(tool), str(references / "sts2.dll"), str(out_dll)], check=True)
    return out_dll


def check_named_bindings(references, work, compiler):
    # These references use names at runtime so a successful bridge compilation alone cannot check them.
    bindings = set()
    sources = sorted(
        p for p in (ROOT / "src").rglob("*.cs")
        if "SpireNetObs" not in p.relative_to(ROOT / "src").parts
    )
    for source in sources:
        for line in source.read_text(encoding="utf-8").splitlines():
            names = re.findall(r'"(N[A-Z]\w+)"', line)
            members = re.findall(r'typeof\((\w+)\)\.Get(?:Field|Property|Method)\("(\w+)"', line)
            for name in names + [f"{owner}.{member}" for owner, member in members]:
                bindings.add((source.relative_to(ROOT).as_posix(), name))
    manifest = work / "bindings.tsv"
    manifest.write_text("".join(f"{path}\t{name}\n" for path, name in sorted(bindings)), encoding="utf-8")
    version, folder = latest_runtime_folder()
    tool = work / "check-bindings.dll"
    assemblies = ["System.Private.CoreLib", "System.Runtime", "System.Console", "System.Collections",
                  "System.Reflection.Metadata", "System.Collections.Immutable", "System.Linq"]
    subprocess.run(["dotnet", str(compiler), "-nologo", "-nostdlib+", "-target:exe", f"-out:{tool}",
                    *[f"-r:{folder / (n + '.dll')}" for n in assemblies], str(ROOT / "check-bindings.cs")], check=True)
    tool.with_suffix(".runtimeconfig.json").write_text(json.dumps({"runtimeOptions": {
        "framework": {"name": "Microsoft.NETCore.App", "version": version}}}), encoding="utf-8")
    subprocess.run(["dotnet", str(tool), str(references / "sts2.dll"), str(manifest)], check=True)
    print(f"Verified {len(bindings)} named reader bindings.")


def compile_bridge(references, publicized_sts2, output, compiler):
    # Include the managed game framework plus publicized sts2.dll, GodotSharp.dll, and 0Harmony.dll.
    dlls = sorted({
        *references.glob("System*.dll"),
        publicized_sts2,
        *(references / n for n in ("GodotSharp.dll", "0Harmony.dll", "netstandard.dll", "mscorlib.dll")),
    })
    dlls = [p for p in dlls if p.is_file() and not p.name.endswith(".Native.dll")]
    icon_resources = [
        *[f"-resource:{svg},svg/{svg.name}" for svg in sorted((ROOT.parents[1] / "assets/icons/svg").glob("*.svg"))],
        *[f"-resource:{png},emblem/{png.name}" for png in sorted((ROOT.parents[1] / "assets/icons/emblems").glob("*.png"))],
        *[f"-resource:{png},ui/{png.name}" for png in sorted((ROOT.parents[1] / "assets/ui").glob("*.png"))],
    ]
    args = ["dotnet", str(compiler), "-nologo", "-deterministic+", "-optimize+", "-langversion:latest",
            "-nullable:enable", "-unsafe+", "-nowarn:CS8632,CS0618,CS0436,CS1998",
            "-target:library", "-nostdlib+", f"-out:{output}",
            f"-pathmap:{ROOT}=SpireVisorBridge", *[f"-r:{p}" for p in dlls],
            *[f"-resource:{font},{font.name}" for font in sorted((ROOT.parents[1] / "assets/fonts").glob("*"))],
            *icon_resources,
            *map(str, sorted((ROOT / "src").rglob("*.cs")))]
    result = subprocess.run(args)
    if result.returncode:
        raise SystemExit("Bridge compilation failed. The reader named by the compiler diagnostic needs attention.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game", type=Path, help="STS2 install folder, .app, or data_sts2_* directory")
    parser.add_argument("--check", action="store_true", help="compile all readers without replacing the bundled DLL")
    args = parser.parse_args()
    refs = find_references(args.game)
    release = next((p / "release_info.json" for p in (refs.parent, refs.parent.parent)
                    if (p / "release_info.json").is_file()), None)
    version = json.loads(release.read_text(encoding="utf-8")).get("version") if release else "unknown"
    with tempfile.TemporaryDirectory(prefix="spire-visor-bridge-") as work:
        built = Path(work) / "SpireVisorBridge.dll"
        compiler = compiler_path()
        publicized_sts2 = publicize_sts2(refs, Path(work), compiler)
        compile_bridge(refs, publicized_sts2, built, compiler)
        check_named_bindings(refs, Path(work), compiler)
        if not args.check:
            dest = ROOT / "dist" / built.name
            dest.parent.mkdir(exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=dest.parent, delete=False) as pending:
                with built.open("rb") as stream:
                    shutil.copyfileobj(stream, pending)
            os.replace(pending.name, dest)
    print(f"Compatible at compile time: {version} ({refs}). Check displayed values in a live run after game updates.")


if __name__ == "__main__":
    main()
