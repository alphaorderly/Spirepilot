using System;
using Godot;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.CommonUi;

namespace SpirepilotBridge;

/// <summary>
/// Compact native top-bar live win-rate pill mounted inside STS2's `NTopBar.RightContainer`
/// (right beside the run timer). Stays visible even when AI recommendations are toggled off,
/// as long as `showTopbarWinrate` is enabled and a solo run has a win-rate estimate.
/// </summary>
internal sealed class TopBarWinRate : IDisposable {
    private PanelContainer? pill;
    private Label? label;
    private HBoxContainer? attachedParent;

    public void Sync(bool show, bool ko, double? winRate, double? delta, double? expectedHp, bool isCloseCall) {
        if (!show || !winRate.HasValue) {
            Hide();
            return;
        }
        if (NRun.Instance?.GlobalUi?.TopBar is not { } bar
            || !GodotObject.IsInstanceValid(bar)
            || bar.RightContainer is not HBoxContainer right
            || !GodotObject.IsInstanceValid(right)
            || !right.IsInsideTree()) {
            Hide();
            return;
        }

        EnsureMounted(right);
        if (pill == null || label == null || !GodotObject.IsInstanceValid(pill)) return;

        double wr = Math.Clamp(winRate.Value, 0.0, 100.0);
        string text = (ko ? "승률 " : "WR ") + $"{wr:0.0}%";
        if (delta.HasValue && Math.Abs(delta.Value) >= 0.05) {
            text += $" ({delta.Value:+0.0;-0.0}%)";
        }
        if (expectedHp.HasValue && expectedHp.Value >= 0.0) {
            text += $" · HP~{Math.Round(expectedHp.Value):0}";
        }
        if (isCloseCall) {
            text += ko ? " · 분기점" : " · Close";
        }

        Color fg = wr >= 70.0
            ? new Color(0.58f, 0.90f, 0.66f)
            : wr >= 45.0
                ? new Color(0.95f, 0.84f, 0.50f)
                : new Color(0.95f, 0.54f, 0.50f);
        if (delta.HasValue && Math.Abs(delta.Value) >= 3.0) {
            fg = delta.Value > 0 ? new Color(0.45f, 0.96f, 0.60f) : new Color(0.98f, 0.48f, 0.44f);
        }

        label.Text = text;
        label.AddThemeColorOverride("font_color", fg);
        pill.Visible = true;
    }

    private void EnsureMounted(HBoxContainer right) {
        if (pill != null && GodotObject.IsInstanceValid(pill) && attachedParent == right) {
            return;
        }
        Dispose();
        attachedParent = right;

        var box = new StyleBoxFlat {
            BgColor = new Color(0.06f, 0.09f, 0.11f, 0.82f),
            BorderColor = new Color(0.76f, 0.62f, 0.34f, 0.55f),
            BorderWidthLeft = 1,
            BorderWidthRight = 1,
            BorderWidthTop = 1,
            BorderWidthBottom = 1,
            CornerRadiusTopLeft = 6,
            CornerRadiusTopRight = 6,
            CornerRadiusBottomLeft = 6,
            CornerRadiusBottomRight = 6,
            ContentMarginLeft = 9,
            ContentMarginRight = 9,
            ContentMarginTop = 3,
            ContentMarginBottom = 3,
        };
        pill = new PanelContainer {
            Name = "SpirepilotTopBarWinRate",
            MouseFilter = Control.MouseFilterEnum.Ignore,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        };
        pill.AddThemeStyleboxOverride("panel", box);

        label = new Label {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            VerticalAlignment = VerticalAlignment.Center,
        };
        label.AddThemeFontSizeOverride("font_size", 16);
        pill.AddChild(label);

        right.AddChild(pill);
        right.MoveChild(pill, 0);
    }

    public void Hide() {
        if (pill != null && GodotObject.IsInstanceValid(pill)) {
            pill.Visible = false;
        }
    }

    public void Dispose() {
        if (pill != null && GodotObject.IsInstanceValid(pill)) {
            try { pill.GetParent()?.RemoveChild(pill); } catch (Exception) { }
            try { pill.QueueFree(); } catch (Exception) { }
        }
        pill = null;
        label = null;
        attachedParent = null;
    }
}
