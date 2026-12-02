using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text.Json;
using System.Threading;
using Godot;
using MegaCrit.Sts2.Core.Modding;
using Environment = System.Environment;

namespace SpiresmithBridge;

public sealed class Fields : Dictionary<string, object?> { }

// Disk work and JSON conversion always run off the Godot thread. Frames contain only copied CLR data.
internal sealed class Publisher : IDisposable {
    private readonly string directory = Environment.GetEnvironmentVariable("SPIRESMITH_BRIDGE_DIR")
        ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".spiresmith");
    private readonly object gate = new();
    private readonly Thread worker;
    private Fields? latest;
    private bool stopping;
    private long sequence;

    public Publisher() {
        worker = new Thread(WriteLoop) { Name = "Spiresmith snapshot writer", IsBackground = true };
        worker.Start();
    }

    public void Offer(Fields frame) {
        lock (gate) {
            latest = frame;
            Monitor.Pulse(gate);
        }
    }

    private void WriteLoop() {
        string? previous = null;
        long lastWrite = -2000;
        string target = Path.Combine(directory, "bridge-v1.json");
        string pending = target + "." + Environment.ProcessId + ".tmp";
        while (true) {
            Fields? frame;
            lock (gate) {
                while (latest == null && !stopping) Monitor.Wait(gate);
                frame = latest;
                latest = null;
                if (frame == null && stopping) break;
            }
            if (frame == null) continue;
            try {
                var payload = JsonSerializer.Serialize(frame);
                long now = Environment.TickCount64;
                if (payload == previous) {
                    if (now - lastWrite < 1000) continue;
                    if (File.Exists(target)) {
                        File.SetLastWriteTimeUtc(target, DateTime.UtcNow);
                        lastWrite = now;
                        continue;
                    }
                }
                frame["seq"] = ++sequence;
                Directory.CreateDirectory(directory);
                File.WriteAllBytes(pending, JsonSerializer.SerializeToUtf8Bytes(frame));
                File.Move(pending, target, true);
                previous = payload;
                lastWrite = now;
            } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or ArgumentException or NotSupportedException) {
                System.Diagnostics.Trace.TraceWarning(ex.Message);
                Thread.Sleep(250);
            }
        }
        try { File.Delete(pending); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }

    public void Dispose() {
        lock (gate) { stopping = true; Monitor.Pulse(gate); }
        worker.Join(300);
    }
}

[ModInitializer(nameof(Initialize))]
public static class Bridge {
    private static Publisher? publisher;
    private static SceneIndex? scene;
    private static string gameVersion = "unknown";
    private static readonly string session = Guid.NewGuid().ToString("N");
    private static ulong nextSample;
    private static readonly Dictionary<string, ulong> retryAt = new();

    public static void Initialize() {
        if (publisher != null || Engine.GetMainLoop() is not SceneTree tree) return;
        // Godot's executable path points into the macOS app bundle; release_info is in Resources there.
        var executable = Path.GetDirectoryName(OS.GetExecutablePath()) ?? "";
        foreach (var path in new[] {Path.Combine(executable, "release_info.json"), Path.Combine(executable, "../Resources/release_info.json")}) {
            try {
                using var release = JsonDocument.Parse(File.ReadAllBytes(path));
                gameVersion = release.RootElement.GetProperty("version").GetString() ?? "unknown";
                break;
            } catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or KeyNotFoundException) {}
        }
        publisher = new Publisher();
        scene = new SceneIndex(tree);
        tree.ProcessFrame += OnFrame;
        tree.Root.TreeExiting += Close;
        GD.Print("[Spiresmith] Read-only bridge ready (" + gameVersion + ")");
    }

    private static void Close() {
        if (publisher == null) return;
        publisher.Offer(Base(false));
        publisher.Dispose();
        publisher = null;
        scene?.Dispose();
        scene = null;
    }

    private static Fields Base(bool connected) => new() {
        ["protocol"] = 1, ["gameVersion"] = gameVersion, ["session"] = session, ["pid"] = Environment.ProcessId,
        ["connected"] = connected, ["screen"] = "idle", ["run"] = new Fields(),
        ["options"] = Array.Empty<Fields>(), ["enemies"] = Array.Empty<Fields>(), ["map"] = new Fields()
    };

    private static bool Read(string name, Action read, ulong now) {
        if (retryAt.TryGetValue(name, out var retry) && now < retry) return false;
        try {
            read();
            retryAt.Remove(name);
            return true;
        } catch (Exception e) {
            if (!retryAt.ContainsKey(name)) GD.PrintErr($"[Spiresmith] {name} reader: {e.GetType().Name}: {e.Message}");
            retryAt[name] = now + 3000;
            return false;
        }
    }

    private static void OnFrame() {
        ulong now = Time.GetTicksMsec();
        if (now < nextSample || publisher == null || scene == null) return;
        nextSample = now + 125;
        var frame = Base(true);
        var capabilities = new List<string>();
        Read("language", () => {
            if (MegaCrit.Sts2.Core.Localization.LocManager.Instance?.Language is { Length: > 0 } language)
                frame["language"] = language;
        }, now);
        if (Read("window", () => frame["window"] = WindowInfo.Get(), now)) capabilities.Add("window");
        Read("readers", () => FeatureRouter.Capture(frame, scene, (name, read) => Read(name, read, now), capabilities), now);
        frame["capabilities"] = capabilities;
        if (Equals(frame["screen"], "idle")) nextSample = now + 350;
        publisher.Offer(frame);
    }
}
