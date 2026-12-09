using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Nodes.Screens.Map;

namespace SpireVisorBridge;

/// <summary>
/// Draws the coach's map route with the game's own map pen (NMapDrawings), so the strokes look like the
/// player's, scroll with the map and reach co-op partners through the game's drawing sync. Clearing uses the
/// game's clear call, which removes every line the local player drew.
/// </summary>
internal static class MapRouteDrawer {
    private static readonly FieldInfo? DrawingToolsField =
        typeof(NMapScreen).GetField("_drawingTools", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? ClearButtonField =
        typeof(NMapScreen).GetField("_mapClearButton", BindingFlags.Instance | BindingFlags.NonPublic);

    private static NMapDrawings? Drawings() {
        var screen = NMapScreen.Instance;
        if (screen == null || !GodotObject.IsInstanceValid(screen) || !screen.IsVisibleInTree()) return null;
        var drawings = screen.Drawings;
        return drawings != null && GodotObject.IsInstanceValid(drawings) ? drawings : null;
    }

    /// <summary>The native pen / eraser / clear controls, so the coach panel can stay off them.</summary>
    public static IEnumerable<Control> ToolControls() {
        var screen = NMapScreen.Instance;
        if (screen == null || !GodotObject.IsInstanceValid(screen)) yield break;
        foreach (var field in new[] { DrawingToolsField, ClearButtonField }) {
            if (field?.GetValue(screen) is Control c && GodotObject.IsInstanceValid(c) && c.IsVisibleInTree()) yield return c;
        }
    }

    /// <summary>Draw one stroke per hop between consecutive route nodes; returns false when nothing was drawn.</summary>
    public static bool Draw(IReadOnlyList<Control> nodes) {
        var drawings = Drawings();
        if (drawings == null || nodes.Count < 2) return false;
        try {
            // Node centers in the drawing layer's local space; the layer scrolls with the map.
            if (!LayoutMath.TryAffineInverse(drawings.GetGlobalTransform(), out var toLocal)) return false;
            var points = nodes.Where(GodotObject.IsInstanceValid)
                .Select(n => {
                    var rect = n.GetGlobalRect();
                    return (Center: toLocal * rect.GetCenter(), Radius: Math.Min(rect.Size.X, rect.Size.Y) * .5f);
                })
                .ToList();
            bool drew = false;
            for (int i = 1; i < points.Count; i++) {
                var (a, ra) = points[i - 1];
                var (b, rb) = points[i];
                var span = b - a;
                // Stop short of the node icons so the stroke reads as a path between rooms.
                float gap = Math.Max(ra, rb) * .75f + 4f;
                if (span.Length() <= gap * 2f) continue;
                var dir = span.Normalized();
                drawings.BeginLineLocal(a + dir * gap, DrawingMode.Drawing);
                drawings.UpdateCurrentLinePositionLocal(b - dir * gap);
                drawings.StopLineLocal();
                drew = true;
            }
            return drew;
        } catch (Exception ex) {
            GD.PrintErr("[SpireVisor] map route drawing failed: " + ex.Message);
            return false;
        }
    }

    /// <summary>Erase every line the local player has drawn on the map (same as the game's clear button).</summary>
    public static void Clear() {
        try {
            Drawings()?.ClearDrawnLinesLocal();
        } catch (Exception ex) {
            GD.PrintErr("[SpireVisor] map drawing clear failed: " + ex.Message);
        }
    }
}
