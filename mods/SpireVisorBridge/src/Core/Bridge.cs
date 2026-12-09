using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Threading;
using Godot;
using MegaCrit.Sts2.Core.Modding;
using Environment = System.Environment;

namespace SpireVisorBridge;

public sealed class Fields : Dictionary<string, object?> { }

// Disk work and JSON conversion always run off the Godot thread. Frames contain only copied CLR data.
internal sealed class Publisher : IDisposable {
    private readonly string directory = BridgePaths.Directory;
    public readonly HudChannel Hud = new();
    private readonly object gate = new();
    private readonly Thread worker;
    private Fields? latest;
    private Fields? latestSpireNetObs;
    private bool stopping;
    private long sequence;

    public Publisher() {
        worker = new Thread(WriteLoop) { Name = "Spire Visor snapshot writer", IsBackground = true };
        worker.Start();
    }

    public void Offer(Fields frame) {
        lock (gate) {
            latest = frame;
            Monitor.Pulse(gate);
        }
    }

    /// <summary>
    /// Enqueue a decision-driven SpireNet binary OBS packet onto the low-latency TCP side-channel
    /// (never written into bridge-v1.json).
    /// </summary>
    public void OfferSpireNetObs(Fields obs) {
        lock (gate) {
            latestSpireNetObs = obs;
            Monitor.Pulse(gate);
        }
    }

    private TcpClient? ipcClient;
    private NetworkStream? ipcStream;
    private int ipcPort;
    private long nextIpcRetry;
    private readonly object ipcWriteGate = new();

    private void CloseIpc() {
        lock (ipcWriteGate) {
            try { ipcStream?.Dispose(); } catch (Exception) { }
            try { ipcClient?.Dispose(); } catch (Exception) { }
            ipcStream = null;
            ipcClient = null;
            ipcPort = 0;
        }
    }

    private bool EnsureIpc(long now) {
        if (ipcStream != null || now < nextIpcRetry) return false;
        nextIpcRetry = now + 2000;
        try {
            string portFile = Path.Combine(directory, "ipc-v1.port");
            if (!File.Exists(portFile)) return false;
            if (!int.TryParse(File.ReadAllText(portFile).Trim(), out int port) || port <= 0 || port > 65535) return false;
            var client = new TcpClient { NoDelay = true };
            if (!client.ConnectAsync("127.0.0.1", port).Wait(150)) {
                client.Dispose();
                return false;
            }
            var stream = client.GetStream();
            lock (ipcWriteGate) {
                ipcClient = client;
                ipcStream = stream;
                ipcPort = port;
            }
            var readerThread = new Thread(() => ReadIpcLoop(client, stream)) {
                Name = "Spire Visor IPC reader",
                IsBackground = true
            };
            readerThread.Start();
            return true;
        } catch (Exception) {
            CloseIpc();
            return false;
        }
    }

    private void ReadIpcLoop(TcpClient client, NetworkStream stream) {
        try {
            using var reader = new StreamReader(stream, Encoding.UTF8, false, 8192, leaveOpen: true);
            while (!stopping) {
                string? line = reader.ReadLine();
                if (line == null) break;
                if (line.Length == 0) continue;
                try {
                    using var doc = JsonDocument.Parse(line);
                    if (doc.RootElement.TryGetProperty("kind", out var k) &&
                        doc.RootElement.TryGetProperty("data", out var d) &&
                        k.GetString() is { Length: > 0 } kind) {
                        Hud.AcceptPush(kind, d);
                    }
                } catch (JsonException) { }
            }
        } catch (Exception) {
        } finally {
            lock (ipcWriteGate) {
                if (ReferenceEquals(ipcClient, client)) CloseIpc();
            }
        }
    }

    private bool TryPushEnvelope(ReadOnlySpan<byte> prefix, byte[] payloadJson) {
        lock (ipcWriteGate) {
            if (ipcStream == null) return false;
            try {
                ReadOnlySpan<byte> suffix = "}\n"u8;
                byte[] frame = new byte[prefix.Length + payloadJson.Length + suffix.Length];
                prefix.CopyTo(frame);
                Buffer.BlockCopy(payloadJson, 0, frame, prefix.Length, payloadJson.Length);
                suffix.CopyTo(frame.AsSpan(prefix.Length + payloadJson.Length));
                ipcStream.Write(frame, 0, frame.Length);
                ipcStream.Flush();
                return true;
            } catch (Exception) {
                CloseIpc();
                return false;
            }
        }
    }

    private bool TryPushFrame(byte[] frameJson) =>
        TryPushEnvelope("{\"kind\":\"frame\",\"data\":"u8, frameJson);

    private bool TryPushSpireNetObs(byte[] obsJson) =>
        TryPushEnvelope("{\"kind\":\"spirenet_obs\",\"data\":"u8, obsJson);

    private void WriteLoop() {
        byte[]? previous = null;
        byte[]? lastSpireNetObsWire = null;
        long lastWrite = -2000;
        string target = Path.Combine(directory, "bridge-v1.json");
        string pending = target + "." + Environment.ProcessId + ".tmp";
        while (true) {
            Fields? frame;
            Fields? spirenetObs;
            lock (gate) {
                while (latest == null && latestSpireNetObs == null && !stopping) Monitor.Wait(gate);
                frame = latest;
                latest = null;
                spirenetObs = latestSpireNetObs;
                latestSpireNetObs = null;
                if (frame == null && spirenetObs == null && stopping) break;
            }
            long now = Environment.TickCount64;
            bool reconnected = EnsureIpc(now);
            if (reconnected) previous = null;
            if (ipcStream == null) Hud.Poll(directory);
            if (spirenetObs != null) {
                try {
                    byte[] obsWire = JsonSerializer.SerializeToUtf8Bytes(spirenetObs);
                    lastSpireNetObsWire = obsWire;
                    TryPushSpireNetObs(obsWire);
                } catch (Exception ex) {
                    Diagnostics.Warn("publisher.spirenet_obs", ex);
                }
            } else if (reconnected && lastSpireNetObsWire != null) {
                TryPushSpireNetObs(lastSpireNetObsWire);
            }
            if (frame == null) continue;
            try {
                byte[] payload = JsonSerializer.SerializeToUtf8Bytes(frame);
                if (previous != null && payload.AsSpan().SequenceEqual(previous)) {
                    if (now - lastWrite < 1000) continue;
                    if (File.Exists(target)) {
                        File.SetLastWriteTimeUtc(target, DateTime.UtcNow);
                        lastWrite = now;
                        continue;
                    }
                }
                frame["seq"] = ++sequence;
                byte[] wire = JsonSerializer.SerializeToUtf8Bytes(frame);
                TryPushFrame(wire);
                Directory.CreateDirectory(directory);
                File.WriteAllBytes(pending, wire);
                File.Move(pending, target, true);
                previous = payload;
                lastWrite = now;
            } catch (Exception ex) {
                Diagnostics.Warn("publisher.write", ex);
                Thread.Sleep(250);
            }
        }
        CloseIpc();
        try { File.Delete(pending); } catch (IOException) {} catch (UnauthorizedAccessException) {}
    }

    public void Dispose() {
        lock (gate) { stopping = true; Monitor.Pulse(gate); }
        CloseIpc();
        worker.Join(1000);
    }
}

[ModInitializer(nameof(Initialize))]
public static class Bridge {
    private static Publisher? publisher;
    private static SceneIndex? scene;
    private static SceneTree? attachedTree;
    private static string gameVersion = "unknown";
    private static readonly string session = Guid.NewGuid().ToString("N");
    private static ulong nextSample;
    private static readonly RunHud hud = new();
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
        attachedTree = tree;
        tree.ProcessFrame += OnFrame;
        if (tree.Root != null && GodotObject.IsInstanceValid(tree.Root))
            tree.Root.TreeExiting += Close;
        GD.Print("[SpireVisor] Run HUD and bridge ready (" + gameVersion + ")");
    }

    private static void Close() {
        if (publisher == null) return;
        if (attachedTree != null && GodotObject.IsInstanceValid(attachedTree)) {
            try { attachedTree.ProcessFrame -= OnFrame; } catch (Exception) { }
            try {
                if (attachedTree.Root != null && GodotObject.IsInstanceValid(attachedTree.Root))
                    attachedTree.Root.TreeExiting -= Close;
            } catch (Exception) { }
        }
        attachedTree = null;
        SpireNetObsHost.Dispose();
        hud.Shutdown();
        publisher.Offer(Base(false));
        publisher.Dispose();
        publisher = null;
        scene?.Dispose();
        scene = null;
    }

    private static Fields Base(bool connected) => new() {
        ["protocol"] = 1, ["gameVersion"] = gameVersion, ["session"] = session,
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
            if (!retryAt.ContainsKey(name)) {
                string? site = null;
                if (e.StackTrace != null) {
                    foreach (var line in e.StackTrace.Split('\n')) {
                        var trimmed = line.Trim();
                        if (trimmed.Length > 0) { site = trimmed; break; }
                    }
                }
                GD.PrintErr($"[SpireVisor] {name} reader: {e.GetType().Name}: {e.Message}" + (site != null ? $" ({site})" : ""));
            }
            retryAt[name] = now + 3000;
            return false;
        }
    }

    private static void OnFrame() {
        ulong now = Time.GetTicksMsec();
        if (publisher == null || scene == null) return;
        if (now < nextSample) { if (!Read("hudLayout", hud.RefreshGeometry, now)) hud.Close(); return; }
        HudBindings.BeginSample();
        scene.DecisionOwner = null;
        nextSample = now + 40;
        var frame = Base(true);
        var capabilities = new List<string>();
        Read("language", () => {
            if (MegaCrit.Sts2.Core.Localization.LocManager.Instance?.Language is { Length: > 0 } language)
                frame["language"] = language;
        }, now);
        Read("readers", () => FeatureRouter.Capture(frame, scene, (name, read) => Read(name, read, now), capabilities), now);
        Read("spirenetObs", () => SpireNetObsHost.OnSample(frame, session, gameVersion, publisher), now);
        Read("topBarWinRate", () => hud.SyncTopBar(frame, session, publisher.Hud), now);
        if (Read("runHud", () => {
            if (hud.Update(frame, scene, session, publisher.Hud)) capabilities.Add("runHud");
        }, now) == false) {
            hud.Close();
            frame.Remove("hudOwner"); frame.Remove("hudProtocol"); frame.Remove("hudRevision");
        }
        frame["capabilities"] = capabilities;
        if (Equals(frame["screen"], "idle")) nextSample = now + 350;
        publisher.Offer(frame);
    }
}
