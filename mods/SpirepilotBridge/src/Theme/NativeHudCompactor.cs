using System;
using System.Collections.Generic;
using Godot;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.CommonUi;

namespace SpirepilotBridge;

// Non-destructively compacts Slay the Spire 2's native NTopBar (and aligns non-combat NRelicInventory)
// to reclaim wasted vertical stone-banner space and improve top-screen readability for both solo & co-op HUDs.
// Every touched property (including Anchor Offsets) is saved and 100% restored when hiding (Alt+Shift+G) or closing.
internal sealed class NativeHudCompactor : IDisposable {
    private sealed record SavedControl(
        float OffLeft, float OffTop, float OffRight, float OffBottom,
        Vector2 Scale, Vector2 PivotOffset, Color Modulate, bool Visible, int? Separation);

    private readonly Dictionary<Control, SavedControl> saved = new();
    private bool active;

    // Effective compact bar height scale (reduces bulky 100px stone banner to ~64px sleek top bar)
    public const float TopBarScale = 0.78f;
    public const float BgScaleY = 0.66f;

    public bool Active => active;

    public void Sync(bool compact, bool isCombat) {
        if (!compact) {
            Restore();
            return;
        }
        if (NRun.Instance?.GlobalUi is not { } global || !GodotObject.IsInstanceValid(global)) return;

        active = true;
        if (global.TopBar is { } bar && GodotObject.IsInstanceValid(bar) && bar.IsInsideTree()) {
            CompactTopBar(bar);
        }
        if (!isCombat && global.RelicInventory is { } relics && GodotObject.IsInstanceValid(relics) && relics.IsInsideTree()) {
            AlignRelicInventory(relics);
        } else if (isCombat && global.RelicInventory is { } combatRelics && saved.ContainsKey(combatRelics)) {
            RestoreOne(combatRelics);
        }
        PruneDead();
    }

    private void CompactTopBar(NTopBar bar) {
        // 1. Slim the bulky 100px full-width stone background strip down to ~66px while preserving its painterly stone texture
        if (bar.GetNodeOrNull<Control>("BgImage") is { } bg && GodotObject.IsInstanceValid(bg)) {
            SaveIfNeeded(bg);
            var orig = saved[bg];
            bg.PivotOffset = new Vector2(bg.Size.X * 0.5f, 0f);
            bg.Scale = new Vector2(orig.Scale.X, orig.Scale.Y * BgScaleY);
            bg.Modulate = new Color(orig.Modulate.R, orig.Modulate.G, orig.Modulate.B, orig.Modulate.A * 0.88f);
        }

        // 2. Compact LeftAlignedStuff (Portrait, HP, Gold, Potions, Room/Floor/Boss icons)
        if (bar.LeftContainer is { } left && GodotObject.IsInstanceValid(left)) {
            SaveIfNeeded(left);
            var orig = saved[left];
            left.PivotOffset = Vector2.Zero;
            left.Scale = new Vector2(orig.Scale.X * TopBarScale, orig.Scale.Y * TopBarScale);
            left.OffsetTop = orig.OffTop - 2f;
            if (left is BoxContainer box)
                box.AddThemeConstantOverride("separation", 12);

            // Remove the wide 30px empty spacer inside TopBarGold so HP & Gold read tightly together
            if (bar.Gold is { } gold && GodotObject.IsInstanceValid(gold)
                && gold.GetNodeOrNull<Control>("Spacer") is { } spacer && GodotObject.IsInstanceValid(spacer)) {
                SaveIfNeeded(spacer);
                spacer.Visible = false;
            }
        }

        // 3. Compact RightAlignedStuff (SaveIndicator, Timer, Map, Deck, Pause) pinned cleanly inside top-right viewport
        if (bar.RightContainer is { } right && GodotObject.IsInstanceValid(right)) {
            SaveIfNeeded(right);
            var orig = saved[right];
            right.PivotOffset = Vector2.Zero;
            right.Scale = new Vector2(orig.Scale.X * TopBarScale, orig.Scale.Y * TopBarScale);
            right.OffsetTop = orig.OffTop - 2f;

            if (right.GetNodeOrNull<Control>("Padding") is { } pad && GodotObject.IsInstanceValid(pad)) {
                SaveIfNeeded(pad);
                pad.Visible = false;
            }

            // Measure rightmost visible child (usually Pause gear) and align its right edge cleanly inside viewport
            float maxChildEndX = 0f;
            for (int i = 0; i < right.GetChildCount(); i++) {
                if (right.GetChild(i) is Control child && GodotObject.IsInstanceValid(child) && child.IsVisibleInTree()) {
                    var cr = child.GetGlobalRect();
                    if (cr.Size.X > 4f) maxChildEndX = Math.Max(maxChildEndX, cr.End.X);
                }
            }
            float vpWidth = bar.GetViewportRect().Size.X;
            if (maxChildEndX > 10f && vpWidth > 200f) {
                float desiredEndX = vpWidth - 10f;
                float dx = desiredEndX - maxChildEndX;
                if (MathF.Abs(dx) > 0.5f)
                    right.GlobalPosition = new Vector2(right.GlobalPosition.X + dx, right.GlobalPosition.Y);
            }
        }
    }

    private void AlignRelicInventory(Control relics) {
        SaveIfNeeded(relics);
        var orig = saved[relics];
        float liftY = 26f;
        relics.OffsetTop = Math.Max(58f, orig.OffTop - liftY);
        relics.Scale = new Vector2(orig.Scale.X * 0.90f, orig.Scale.Y * 0.90f);
    }

    private void SaveIfNeeded(Control ctrl) {
        if (saved.ContainsKey(ctrl)) return;
        int? sep = ctrl is BoxContainer box && box.HasThemeConstantOverride("separation")
            ? box.GetThemeConstant("separation")
            : ctrl is BoxContainer ? 24 : null;
        saved[ctrl] = new SavedControl(
            ctrl.OffsetLeft, ctrl.OffsetTop, ctrl.OffsetRight, ctrl.OffsetBottom,
            ctrl.Scale, ctrl.PivotOffset, ctrl.Modulate, ctrl.Visible, sep);
    }

    private void RestoreOne(Control ctrl) {
        if (!saved.Remove(ctrl, out var orig)) return;
        if (!GodotObject.IsInstanceValid(ctrl)) return;
        ctrl.Scale = orig.Scale;
        ctrl.PivotOffset = orig.PivotOffset;
        ctrl.OffsetLeft = orig.OffLeft;
        ctrl.OffsetTop = orig.OffTop;
        ctrl.OffsetRight = orig.OffRight;
        ctrl.OffsetBottom = orig.OffBottom;
        ctrl.Modulate = orig.Modulate;
        ctrl.Visible = orig.Visible;
        if (ctrl is BoxContainer box && orig.Separation is int sep)
            box.AddThemeConstantOverride("separation", sep);
    }

    public void Restore() {
        active = false;
        foreach (var (ctrl, orig) in saved) {
            if (!GodotObject.IsInstanceValid(ctrl)) continue;
            ctrl.Scale = orig.Scale;
            ctrl.PivotOffset = orig.PivotOffset;
            ctrl.OffsetLeft = orig.OffLeft;
            ctrl.OffsetTop = orig.OffTop;
            ctrl.OffsetRight = orig.OffRight;
            ctrl.OffsetBottom = orig.OffBottom;
            ctrl.Modulate = orig.Modulate;
            ctrl.Visible = orig.Visible;
            if (ctrl is BoxContainer box && orig.Separation is int sep)
                box.AddThemeConstantOverride("separation", sep);
        }
        saved.Clear();
    }

    private void PruneDead() {
        var dead = new List<Control>();
        foreach (var c in saved.Keys)
            if (!GodotObject.IsInstanceValid(c)) dead.Add(c);
        foreach (var c in dead) saved.Remove(c);
    }

    public void Dispose() => Restore();
}
