using System;
using System.IO;
using Environment = System.Environment;

namespace SpireVisorBridge;

internal static class BridgePaths {
    public static string Directory { get; } =
        Environment.GetEnvironmentVariable("SPIRE_VISOR_BRIDGE_DIR")
        ?? Environment.GetEnvironmentVariable("SPIREPILOT_BRIDGE_DIR")
        ?? Environment.GetEnvironmentVariable("SPIRESMITH_BRIDGE_DIR")
        ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".spire-visor");
}
