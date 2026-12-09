"""Sync read-only SpireNet observation encoder + local inference server from YuuLuo/spire-advisor (MIT).

Usage:
    python scripts/sync-spireadvisor.py .local/spire-advisor-upstream
    python scripts/sync-spireadvisor.py --from-github
"""
import argparse
import hashlib
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SERVER_DEST = ROOT / "vendor" / "spirenet-server"
OBS_DEST = ROOT / "mods" / "SpireVisorBridge" / "src" / "SpireNetObs"

SERVER_FILES = [
    "advisor_server.py",
    "infer.py",
    "mirror_probe.py",
    "protocol.py",
    "ux_guard.py",
    "requirements.txt",
    "start_server.ps1",
    "start_server.sh",
]

VOCAB_FILES = [
    "vocab.json",
    "catalog.json",
    "removal-ratings.json",
    "fair-localization-eng.json",
    "v01131/vocab.json",
    "v01131/catalog.json",
    "v01131/removal-ratings.json",
]

MOD_EXTRA_CS = [
    "Shim/IgnoresAccessChecksTo.cs",
    "Shim/RunContext.cs",
    "src/Advisor/FrameSource.cs",
    "src/Decisions/CardSelect.cs",
    "src/Decisions/Labels.cs",
    "src/Decisions/Rooms.cs",
    "src/Decisions/Scanner.cs",
    "src/Game/Capture.cs",
    "src/Game/DrawKnowledgeTracker.cs",
    "src/Game/InputLog.cs",
    "src/Game/WinHistory.cs",
]


def sha256_lf(path: Path) -> str:
    data = path.read_bytes().replace(b"\r\n", b"\n")
    return hashlib.sha256(data).hexdigest()


def copy_text_normalized(src: Path, dst: Path, transforms=None) -> str:
    text = src.read_text(encoding="utf-8").replace("\r\n", "\n")
    if transforms:
        for old, new in transforms:
            if old not in text:
                raise RuntimeError(f"Expected patch anchor not found in {src.name}: {old!r}")
            text = text.replace(old, new)
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_text(text, encoding="utf-8", newline="\n")
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def write_spire_visor_shims(obs_dest: Path):
    """Write minimal Spire Visor-owned shims (logging + Godot tree helper + RunContext provider)."""
    shim_code = """using System;
using System.Collections.Generic;
using Godot;
using SpireHost.Driver;

namespace SpireAdvisor
{
    /// <summary>Redirects vendored SpireAdvisor diagnostics to SpireVisorBridge's logger.</summary>
    public static class Log
    {
        public static string Dir = "";

        public static void Open(string dir) { Dir = dir; }

        public static void Info(string s)
        {
            try { Console.WriteLine("[SpireVisor][SpireNetObs] " + s); } catch { }
        }

        public static void Warn(string s) => SpireVisorBridge.Diagnostics.Warn("spirenet-obs", s);

        public static void Error(string s) => SpireVisorBridge.Diagnostics.Warn("spirenet-obs-err", s);
    }
}

namespace SpireAdvisor.Game
{
    /// <summary>
    /// Minimal read-only Godot tree traversal helper (replaces SpireAdvisor's Assist.FindAll without
    /// pulling in any click-injection or auto-play code).
    /// </summary>
    internal static class Assist
    {
        public static List<T> FindAll<T>(Node? root) where T : Node
        {
            List<T> result = new List<T>();
            if (root == null) return result;
            Queue<Node> q = new Queue<Node>();
            q.Enqueue(root);
            while (q.Count > 0)
            {
                Node cur = q.Dequeue();
                if (cur is T match) result.Add(match);
                int count = cur.GetChildCount();
                for (int i = 0; i < count; i++)
                {
                    Node? child = cur.GetChild(i);
                    if (child != null) q.Enqueue(child);
                }
            }
            return result;
        }
    }

    /// <summary>Hook bridge so DrawKnowledgeTracker queries SpireVisorBridge's active RunContext.</summary>
    public static class SpireVisorRunContextBridge
    {
        public static Func<bool, RunContext?>? Provider;
    }
}
"""
    shim_path = obs_dest / "SpireVisorShims.cs"
    shim_path.write_text(shim_code, encoding="utf-8", newline="\n")


def sync_from_dir(upstream: Path):
    if not (upstream / "server" / "advisor_server.py").is_file():
        raise SystemExit(f"Not a valid spire-advisor checkout: {upstream}")

    rev = "unknown"
    try:
        rev = subprocess.check_output(
            ["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True
        ).strip()
    except Exception:
        pass

    # 1. Sync vendor/spirenet-server/
    if SERVER_DEST.exists():
        shutil.rmtree(SERVER_DEST)
    SERVER_DEST.mkdir(parents=True, exist_ok=True)
    server_hashes = []

    shutil.copy2(upstream / "LICENSE", SERVER_DEST / "LICENSE")
    (SERVER_DEST / "UPSTREAM_REV.txt").write_text(
        f"repo: https://github.com/YuuLuo/spire-advisor\ncommit: {rev}\n",
        encoding="utf-8",
        newline="\n",
    )

    for rel in SERVER_FILES:
        src = upstream / "server" / rel
        dst = SERVER_DEST / "server" / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        server_hashes.append((f"server/{rel}", sha256_lf(dst)))

    for py in sorted((upstream / "server" / "spire").glob("*.py")):
        dst = SERVER_DEST / "server" / "spire" / py.name
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(py, dst)
        server_hashes.append((f"server/spire/{py.name}", sha256_lf(dst)))

    if (upstream / "server" / "tests" / "test_server.py").is_file():
        dst = SERVER_DEST / "server" / "tests" / "test_server.py"
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(upstream / "server" / "tests" / "test_server.py", dst)
        server_hashes.append(("server/tests/test_server.py", sha256_lf(dst)))

    for rel in VOCAB_FILES:
        src = upstream / "vocab" / rel
        if not src.is_file():
            raise SystemExit(f"Missing required vocab file: {src}")
        dst = SERVER_DEST / "vocab" / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)
        server_hashes.append((f"vocab/{rel}", sha256_lf(dst)))

    (SERVER_DEST / "SOURCES.sha256").write_text(
        "".join(f"{h}  {p}\n" for p, h in sorted(server_hashes)),
        encoding="utf-8",
        newline="\n",
    )

    # 2. Sync mods/SpireVisorBridge/src/SpireNetObs/ (read-only C# observation pipeline)
    if OBS_DEST.exists():
        shutil.rmtree(OBS_DEST)
    OBS_DEST.mkdir(parents=True, exist_ok=True)
    obs_hashes = []

    host_src = upstream / "mod" / "HostSrc"
    for cs in sorted(host_src.rglob("*.cs")):
        rel = cs.relative_to(host_src).as_posix()
        dst = OBS_DEST / "HostSrc" / rel
        h = copy_text_normalized(cs, dst)
        obs_hashes.append((f"HostSrc/{rel}", h))

    for rel in MOD_EXTRA_CS:
        src = upstream / "mod" / rel
        dst = OBS_DEST / rel
        transforms = None
        if rel == "src/Game/DrawKnowledgeTracker.cs":
            transforms = [
                (
                    'private const string HarmonyId = "yuuluo.spireadvisor.drawknowledge";',
                    'private const string HarmonyId = "com.spirevisor.bridge.spirenet.drawknowledge";',
                ),
                (
                    "try { Entry.Loop?.CurrentRunContext?.DrawKnowledge.Clear(); } catch { }",
                    "try { SpireVisorRunContextBridge.Provider?.Invoke(false)?.DrawKnowledge.Clear(); } catch { }",
                ),
                (
                    "private static RunContext? CurrentCtx() => IsFullyInstalled ? Entry.Loop?.CurrentRunContextFromHook : null;",
                    "private static RunContext? CurrentCtx() => IsFullyInstalled ? SpireVisorRunContextBridge.Provider?.Invoke(true) : null;",
                ),
            ]
        h = copy_text_normalized(src, dst, transforms=transforms)
        obs_hashes.append((rel, h))

    write_spire_visor_shims(OBS_DEST)
    (OBS_DEST / "SOURCES.sha256").write_text(
        f"# synced from YuuLuo/spire-advisor@{rev}\n"
        + "".join(f"{h}  {p}\n" for p, h in sorted(obs_hashes)),
        encoding="utf-8",
        newline="\n",
    )

    print(
        f"Synced SpireAdvisor@{rev[:10]}: "
        f"{len(server_hashes)} server/vocab files -> {SERVER_DEST.relative_to(ROOT)}, "
        f"{len(obs_hashes)} read-only C# files -> {OBS_DEST.relative_to(ROOT)}"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", nargs="?", type=Path, help="Local path to spire-advisor checkout")
    parser.add_argument("--from-github", action="store_true", help="Shallow clone YuuLuo/spire-advisor from GitHub")
    parser.add_argument("--branch", default="main", help="Git branch/tag when using --from-github")
    args = parser.parse_args()

    if args.from_github:
        with tempfile.TemporaryDirectory(prefix="spire-advisor-sync-") as tmp:
            clone_dir = Path(tmp) / "spire-advisor"
            subprocess.run(
                ["git", "clone", "--depth", "1", "--branch", args.branch,
                 "https://github.com/YuuLuo/spire-advisor.git", str(clone_dir)],
                check=True,
            )
            sync_from_dir(clone_dir)
    elif args.source:
        sync_from_dir(args.source.resolve())
    else:
        parser.error("Provide a local source directory or pass --from-github")


if __name__ == "__main__":
    main()
