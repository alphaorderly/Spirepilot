using System;
using Godot;
using MegaCrit.Sts2.Core.Nodes;

namespace SpireVisorBridge;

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
                // When NativeHudCompactor slims BgImage / LeftContainer, measure the actual visible bar bottom.
                float measured = 0f;
                if (bar.GetNodeOrNull<Control>("BgImage") is { } bg && GodotObject.IsInstanceValid(bg) && bg.IsVisibleInTree()) {
                    var br = bg.GetGlobalRect();
                    if (br.Size.Y > 16f && br.End.Y < viewport.Y * 0.25f) measured = Math.Max(measured, br.End.Y);
                }
                if (bar.LeftContainer is { } left && GodotObject.IsInstanceValid(left) && left.IsVisibleInTree()) {
                    var lr = left.GetGlobalRect();
                    if (lr.Size.Y > 16f && lr.End.Y < viewport.Y * 0.25f) measured = Math.Max(measured, lr.End.Y);
                }
                if (measured > 16f) return measured;
                var rect = bar.GetGlobalRect();
                if (rect.Size.Y > 16f && rect.End.Y < viewport.Y * 0.25f) return rect.End.Y;
            }
        } catch (Exception ex) {
            Diagnostics.Warn("layout.topBar", ex);
        }
        return viewport.Y * 0.058f;
    }
}
