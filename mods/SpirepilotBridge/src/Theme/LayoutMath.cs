using System;
using Godot;
using MegaCrit.Sts2.Core.Nodes;

namespace SpirepilotBridge;

internal static class LayoutMath {
    public static bool TryAffineInverse(Transform2D xform, out Transform2D inverse) {
        float det = xform.Determinant();
        if (!float.IsFinite(det) || MathF.Abs(det) <= 1e-6f) {
            inverse = Transform2D.Identity;
            return false;
        }
        inverse = xform.AffineInverse();
        return float.IsFinite(inverse.Origin.X) && float.IsFinite(inverse.Origin.Y);
    }

    public static Vector2 ClampToViewport(Vector2 pos, Vector2 size, Vector2 viewport, float margin = 12f) {
        float maxX = Math.Max(margin, viewport.X - size.X - margin);
        float maxY = Math.Max(margin, viewport.Y - size.Y - margin);
        return new Vector2(Math.Clamp(pos.X, margin, maxX), Math.Clamp(pos.Y, margin, maxY));
    }

    public static float MeasureTopBarBottom(Vector2 viewport) {
        try {
            if (NRun.Instance?.GlobalUi?.TopBar is { } bar && GodotObject.IsInstanceValid(bar) && bar.IsVisibleInTree()) {
                var rect = bar.GetGlobalRect();
                if (rect.Size.Y > 16f && rect.End.Y < viewport.Y * 0.25f) return rect.End.Y;
            }
        } catch (Exception ex) {
            Diagnostics.Warn("layout.topBar", ex);
        }
        return viewport.Y * 0.068f;
    }
}
