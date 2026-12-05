using System;
using System.IO;
using Environment = System.Environment;

namespace SpirepilotBridge;

internal static class BridgePaths {
    public static string Directory { get; } =
        Environment.GetEnvironmentVariable("SPIREPILOT_BRIDGE_DIR")
        ?? Environment.GetEnvironmentVariable("SPIRESMITH_BRIDGE_DIR")
        ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".spirepilot");
}
