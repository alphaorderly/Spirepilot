using System;
using System.Collections.Generic;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.CommonUi;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

/// <summary>
/// Native-styled live win-rate readout mounted directly inside STS2's <see cref="NTopBar.RightContainer"/>
/// right beside the run timer. Uses the game's own top-bar font, outline, and shadow (no opaque box or border)
/// and keeps the latest solo-run win rate continuously visible across room transitions, animations, enemy turns,
/// rewards, and overlays without flickering off.
/// </summary>
internal sealed class TopBarWinRate : IDisposable {
    private MarginContainer? root;
    private HBoxContainer? row;
    private TextureRect? icon;
    private Label? mainLabel;
    private Label? subLabel;
    private HBoxContainer? attachedParent;
    private NativeLabelStyle? cachedStyle;

    private RunState? trackedRun;
    private double? stickyWinRate;
    private double? stickyDelta;
    private double? stickyExpectedHp;
    private bool stickyCloseCall;

    public void Sync(Fields frame, string session, HudChannel channel) {
        RunManager? rm = RunManager.Instance;
        RunState? run = rm?.DebugOnlyGetState();
        if (run == null || NRun.Instance == null || rm!.HasRunEnded || run.Players.Count != 1) {
            ResetState();
            Hide();
            return;
        }
        if (!ReferenceEquals(run, trackedRun)) {
            trackedRun = run;
            stickyWinRate = null;
            stickyDelta = null;
            stickyExpectedHp = null;
            stickyCloseCall = false;
        }

        HudReply? prefs = channel.Settings;
        HudReply? reply = channel.Reply;
        bool connected = prefs?.Recent == true;
        bool showEnabled = prefs?.ShowTopbarWinrate != false;
        bool inCombat = CombatManager.Instance?.IsInProgress == true
            || Equals(frame.GetValueOrDefault("inCombat"), true)
            || Equals(frame.GetValueOrDefault("screen"), "combat");

        if (reply != null && reply.Session == session && reply.RlWinRate is double wrVal && !double.IsNaN(wrVal)) {
            stickyWinRate = wrVal;
            stickyDelta = reply.RlWinRateDelta;
            if (inCombat) {
                if (reply.RlMetrics?.ExpectedHp is double expHp && expHp >= 0.0) {
                    stickyExpectedHp = expHp;
                }
                stickyCloseCall = reply.RlMetrics?.IsCloseCall == true;
            }
        }
        if (!inCombat) {
            stickyExpectedHp = null;
            stickyCloseCall = false;
        }

        if (!connected || !showEnabled || !stickyWinRate.HasValue) {
            Hide();
            return;
        }

        if (NRun.Instance.GlobalUi?.TopBar is not { } bar
            || !GodotObject.IsInstanceValid(bar)
            || bar.RightContainer is not HBoxContainer right
            || !GodotObject.IsInstanceValid(right)
            || !right.IsInsideTree()) {
            Hide();
            return;
        }

        EnsureMounted(bar, right);
        if (root == null || mainLabel == null || subLabel == null || !GodotObject.IsInstanceValid(root)) {
            return;
        }

        bool ko = prefs?.Language is string lang
            ? lang != "en"
            : (frame.GetValueOrDefault("language")?.ToString() is not "eng" and not "en");

        double wr = Math.Clamp(stickyWinRate.Value, 0.0, 100.0);
        mainLabel.Text = $"{wr:0.0}%";

        Color mainColor = wr >= 70.0
            ? new Color(0.55f, 0.92f, 0.65f)
            : wr >= 45.0
                ? new Color(0.97f, 0.85f, 0.48f)
                : new Color(0.96f, 0.50f, 0.47f);
        if (stickyDelta.HasValue && Math.Abs(stickyDelta.Value) >= 3.0) {
            mainColor = stickyDelta.Value > 0
                ? new Color(0.45f, 0.96f, 0.60f)
                : new Color(0.98f, 0.46f, 0.42f);
        }
        ApplyLabelColor(mainLabel, mainColor);

        if (icon != null && GodotObject.IsInstanceValid(icon)) {
            icon.Modulate = mainColor;
            icon.Visible = HudIcons.SetTexture(icon, HudIcons.PickStar);
        }

        string sub = "";
        if (stickyDelta.HasValue && Math.Abs(stickyDelta.Value) >= 0.05) {
            sub = $"({stickyDelta.Value:+0.0;-0.0}%)";
        }
        if (inCombat && stickyExpectedHp.HasValue && stickyExpectedHp.Value >= 0.0) {
            string hpPart = $"HP~{Math.Round(stickyExpectedHp.Value):0}";
            sub = sub.Length > 0 ? $"{sub} · {hpPart}" : hpPart;
        }
        if (inCombat && stickyCloseCall) {
            string closePart = ko ? "분기점" : "Close";
            sub = sub.Length > 0 ? $"{sub} · {closePart}" : closePart;
        }

        if (sub.Length > 0) {
            subLabel.Text = sub;
            if (cachedStyle is { } cs && subLabel.LabelSettings is { } subLs) {
                bool needsKoFallback = ko && sub.IndexOf('분') >= 0 && !cs.Font.HasChar('분');
                subLs.Font = needsKoFallback ? HudStyle.Bold : cs.Font;
            }
            Color subColor = stickyDelta.HasValue && Math.Abs(stickyDelta.Value) >= 0.05
                ? (stickyDelta.Value > 0 ? new Color(0.68f, 0.93f, 0.74f, 0.94f) : new Color(0.96f, 0.64f, 0.60f, 0.94f))
                : new Color(0.93f, 0.91f, 0.85f, 0.90f);
            ApplyLabelColor(subLabel, subColor);
            subLabel.Visible = true;
        } else {
            subLabel.Visible = false;
        }

        root.Visible = true;
    }

    private void EnsureMounted(NTopBar bar, HBoxContainer right) {
        if (root != null && GodotObject.IsInstanceValid(root) && attachedParent == right && root.GetParent() == right) {
            PositionBesideTimer(right);
            return;
        }
        DisposeVisuals();
        attachedParent = right;

        var style = SampleNativeLabelStyle(bar, right);
        cachedStyle = style;

        root = new MarginContainer {
            Name = "SpirepilotTopBarWinRate",
            MouseFilter = Control.MouseFilterEnum.Ignore,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        };
        root.AddThemeConstantOverride("margin_left", 6);
        root.AddThemeConstantOverride("margin_right", 16);
        root.AddThemeConstantOverride("margin_top", 0);
        root.AddThemeConstantOverride("margin_bottom", 0);

        row = new HBoxContainer {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        };
        row.AddThemeConstantOverride("separation", 6);
        root.AddChild(row);

        int iconSize = Math.Clamp((int)Math.Round(style.FontSize * 0.78f), 18, 28);
        icon = HudIcons.MakeIcon(HudIcons.PickStar, iconSize);
        row.AddChild(icon);

        mainLabel = new Label {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            VerticalAlignment = VerticalAlignment.Center,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        };
        ApplyNativeStyle(mainLabel, style, scale: 1.0f);
        row.AddChild(mainLabel);

        subLabel = new Label {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            VerticalAlignment = VerticalAlignment.Center,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        };
        ApplyNativeStyle(subLabel, style, scale: 0.76f);
        row.AddChild(subLabel);

        right.AddChild(root);
        PositionBesideTimer(right);
    }

    private void PositionBesideTimer(HBoxContainer right) {
        if (root == null || !GodotObject.IsInstanceValid(root) || root.GetParent() != right) {
            return;
        }
        // Insert immediately before the run timer (or first visible right-side button)
        // so the win rate sits naturally beside 03:29 instead of floating across a leading spacer.
        int targetIndex = -1;
        for (int i = 0; i < right.GetChildCount(); i++) {
            Node child = right.GetChild(i);
            if (child == root) continue;
            string typeName = child.GetType().Name;
            string nodeName = child.Name.ToString();
            if (child is Control tc && tc.Visible
                && (typeName.Contains("Timer", StringComparison.OrdinalIgnoreCase)
                    || nodeName.Contains("Timer", StringComparison.OrdinalIgnoreCase))) {
                targetIndex = i;
                break;
            }
        }
        if (targetIndex < 0) {
            for (int i = 0; i < right.GetChildCount(); i++) {
                Node child = right.GetChild(i);
                if (child == root) continue;
                if (child is Control ctrl && ctrl.Visible && ctrl.Size.X > 4f
                    && (ctrl.SizeFlagsHorizontal & Control.SizeFlags.Expand) == 0) {
                    targetIndex = i;
                    break;
                }
            }
        }
        if (targetIndex < 0) targetIndex = 0;
        int cur = root.GetIndex();
        if (cur < targetIndex) targetIndex--;
        if (cur != targetIndex && targetIndex >= 0 && targetIndex < right.GetChildCount()) {
            right.MoveChild(root, targetIndex);
        }
    }

    private readonly record struct NativeLabelStyle(
        Font Font,
        int FontSize,
        int OutlineSize,
        Color OutlineColor,
        Color ShadowColor,
        int ShadowOffsetX,
        int ShadowOffsetY,
        int ShadowOutlineSize);

    private static NativeLabelStyle SampleNativeLabelStyle(NTopBar bar, HBoxContainer right) {
        Label? sample = FindNativeLabel(right) ?? FindNativeLabel(bar.Gold) ?? FindNativeLabel(bar.Hp) ?? FindNativeLabel(bar);
        Font font = HudStyle.Bold;
        int fontSize = 28;
        int outlineSize = 6;
        Color outlineColor = new(0.06f, 0.08f, 0.10f, 0.94f);
        Color shadowColor = new(0f, 0f, 0f, 0.45f);
        int shadowX = 0;
        int shadowY = 2;
        int shadowOutline = 6;

        if (sample != null && GodotObject.IsInstanceValid(sample)) {
            if (sample.LabelSettings is { } ls) {
                if (ls.Font != null) font = ls.Font;
                if (ls.FontSize > 0) fontSize = ls.FontSize;
                if (ls.OutlineSize > 0) outlineSize = ls.OutlineSize;
                if (ls.OutlineColor.A > 0.01f) outlineColor = ls.OutlineColor;
                if (ls.ShadowColor.A > 0.01f) shadowColor = ls.ShadowColor;
                if (ls.ShadowSize > 0) shadowOutline = ls.ShadowSize;
                shadowX = (int)Math.Round(ls.ShadowOffset.X);
                shadowY = (int)Math.Round(ls.ShadowOffset.Y);
            } else {
                try {
                    if (sample.GetThemeFont("font") is { } tf) font = tf;
                } catch (Exception) { }
                try {
                    int ts = sample.GetThemeFontSize("font_size");
                    if (ts > 0) fontSize = ts;
                } catch (Exception) { }
                try {
                    int os = sample.GetThemeConstant("outline_size");
                    if (os > 0) outlineSize = os;
                } catch (Exception) { }
                try {
                    Color oc = sample.GetThemeColor("font_outline_color");
                    if (oc.A > 0.01f) outlineColor = oc;
                } catch (Exception) { }
                try {
                    Color sc = sample.GetThemeColor("font_shadow_color");
                    if (sc.A > 0.01f) shadowColor = sc;
                } catch (Exception) { }
                try {
                    shadowX = sample.GetThemeConstant("shadow_offset_x");
                    shadowY = sample.GetThemeConstant("shadow_offset_y");
                    int so = sample.GetThemeConstant("shadow_outline_size");
                    if (so > 0) shadowOutline = so;
                } catch (Exception) { }
            }
        }

        fontSize = Math.Clamp(fontSize, 20, 34);
        outlineSize = Math.Clamp(outlineSize, 4, 10);
        return new NativeLabelStyle(font, fontSize, outlineSize, outlineColor, shadowColor, shadowX, shadowY, shadowOutline);
    }

    private static Label? FindNativeLabel(Node? node) {
        if (node == null || !GodotObject.IsInstanceValid(node)) return null;
        if (node.Name == "SpirepilotTopBarWinRate") return null;
        if (node is Label lbl && !string.IsNullOrWhiteSpace(lbl.Text)) {
            return lbl;
        }
        int count = node.GetChildCount();
        for (int i = 0; i < count; i++) {
            Label? found = FindNativeLabel(node.GetChild(i));
            if (found != null) return found;
        }
        return null;
    }

    private static void ApplyNativeStyle(Label lbl, NativeLabelStyle s, float scale) {
        int size = Math.Max(14, (int)Math.Round(s.FontSize * scale));
        int outline = Math.Max(3, (int)Math.Round(s.OutlineSize * scale));
        lbl.LabelSettings = new LabelSettings {
            Font = s.Font,
            FontSize = size,
            OutlineSize = outline,
            OutlineColor = s.OutlineColor,
            ShadowSize = Math.Max(outline, (int)Math.Round(s.ShadowOutlineSize * scale)),
            ShadowColor = s.ShadowColor,
            ShadowOffset = new Vector2(s.ShadowOffsetX, s.ShadowOffsetY),
        };
    }

    private static void ApplyLabelColor(Label lbl, Color color) {
        if (lbl.LabelSettings is { } ls) {
            ls.FontColor = color;
        } else {
            lbl.AddThemeColorOverride("font_color", color);
        }
    }

    private void ResetState() {
        trackedRun = null;
        stickyWinRate = null;
        stickyDelta = null;
        stickyExpectedHp = null;
        stickyCloseCall = false;
    }

    public void Hide() {
        if (root != null && GodotObject.IsInstanceValid(root)) {
            root.Visible = false;
        }
    }

    private void DisposeVisuals() {
        if (root != null && GodotObject.IsInstanceValid(root)) {
            try { root.GetParent()?.RemoveChild(root); } catch (Exception) { }
            try { root.QueueFree(); } catch (Exception) { }
        }
        root = null;
        row = null;
        icon = null;
        mainLabel = null;
        subLabel = null;
        attachedParent = null;
    }

    public void Dispose() {
        DisposeVisuals();
        ResetState();
    }
}
