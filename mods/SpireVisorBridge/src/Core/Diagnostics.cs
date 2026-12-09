using System;
using System.Collections.Concurrent;
using Godot;

namespace SpireVisorBridge;

// Throttled diagnostic logging and safe callback boundaries so unexpected game updates
// surface once per error site instead of either crashing Godot or failing completely silently.
internal static class Diagnostics {
    private static readonly ConcurrentDictionary<string, long> LastLogged = new(StringComparer.Ordinal);
    private const long ThrottleMs = 30_000;

    public static void Warn(string key, Exception ex) =>
        Warn(key, $"{ex.GetType().Name}: {ex.Message}");

    public static void Warn(string key, string message) {
        long now = System.Environment.TickCount64;
        if (LastLogged.TryGetValue(key, out long prev) && now - prev < ThrottleMs) return;
        LastLogged[key] = now;
        GD.Print($"[SpireVisor][WARN] {key}: {message}");
        GD.PrintErr($"[SpireVisor] {key}: {message}");
    }

    public static void Guard(string key, Action action) {
        try {
            action();
        } catch (Exception ex) {
            Warn(key, ex);
        }
    }
}
