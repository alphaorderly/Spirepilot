using System;
using System.Collections.Generic;
using Godot;

namespace SpirepilotBridge;

// Instant, readable, STS2-styled floating tooltip for relics and powers.
// Anchored cleanly outside the hovered dock/strip so the mouse cursor never obscures the text.
internal sealed class InfoHoverTooltip : IDisposable {
    private readonly Control root;
    private readonly PanelContainer box = new() { MouseFilter = Control.MouseFilterEnum.Ignore, ZIndex = 130, Visible = false };
    private readonly TextureRect iconRect = new() {
        CustomMinimumSize = new Vector2(34, 34),
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
        StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    private readonly Label titleLabel = HudStyle.OutlinedLabel(true, 3);
    private readonly Label badgeLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly RichTextLabel bodyLabel = HudStyle.RichLabel();

    private Control? anchor;
    private object? ownerKey;
    private float rightEdgeHint;
    private bool placeRight = true;
    private bool placeLeft;
    private int fontSize = 14;
    private readonly List<Rect2> avoid = new();

    public InfoHoverTooltip(Control hudRoot) {
        root = hudRoot;
        box.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTealDeep, HudStyle.Gold.Darkened(.12f), 12, 10, 8, 2));

        var col = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        col.AddThemeConstantOverride("separation", 6);
        box.AddChild(col);

        var header = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        header.AddThemeConstantOverride("separation", 8);
        header.AddChild(iconRect);

        titleLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        titleLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        titleLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        titleLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        titleLabel.CustomMinimumSize = new Vector2(180, 0);
        header.AddChild(titleLabel);

        badgeLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        badgeLabel.AddThemeColorOverride("font_color", HudStyle.Ink);
        header.AddChild(badgeLabel);
        col.AddChild(header);

        bodyLabel.CustomMinimumSize = new Vector2(240, 0);
        bodyLabel.AddThemeColorOverride("default_color", HudStyle.Ink);
        bodyLabel.AddThemeConstantOverride("line_separation", 3);
        col.AddChild(bodyLabel);

        root.AddChild(box);
        SetFontSize(14);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        titleLabel.AddThemeFontSizeOverride("font_size", fontSize + 4);
        badgeLabel.AddThemeFontSizeOverride("font_size", fontSize + 2);
        bodyLabel.AddThemeFontSizeOverride("normal_font_size", fontSize + 1);
        bodyLabel.AddThemeFontSizeOverride("bold_font_size", fontSize + 1);
    }

    public bool IsOwnedByOther(object key) =>
        GodotObject.IsInstanceValid(box) && box.Visible && ownerKey != null && !Equals(ownerKey, key);

    public void Show(object key, Texture2D? icon, string title, string badge, string body, Color accent, Control anchorControl, bool rightOfDock, float dockRightX = 0f, bool preferLeft = false, IReadOnlyList<Rect2>? avoidRects = null) {
        if (!GodotObject.IsInstanceValid(box) || !GodotObject.IsInstanceValid(root)) return;
        ownerKey = key;
        anchor = anchorControl;
        placeRight = rightOfDock;
        placeLeft = preferLeft;
        rightEdgeHint = dockRightX;
        avoid.Clear();
        if (avoidRects != null) {
            for (int i = 0; i < avoidRects.Count; i++) avoid.Add(avoidRects[i]);
        }

        box.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTealDeep, accent, 12, 10, 8, 2));
        iconRect.Visible = icon != null;
        if (iconRect.Texture != icon) iconRect.Texture = icon;
        HudStyle.SetText(titleLabel, title);
        titleLabel.AddThemeColorOverride("font_color", accent.Lightened(.2f));
        badgeLabel.Visible = badge.Length > 0;
        if (badgeLabel.Visible) HudStyle.SetText(badgeLabel, badge);
        bodyLabel.Visible = body.Length > 0;
        if (bodyLabel.Visible) HudStyle.SetRichText(bodyLabel, HudStyle.GameRichText(body, fontSize + 1));

        box.Visible = true;
        Reposition();
    }

    public void Hide(object? onlyIfKey = null) {
        if (onlyIfKey != null && !Equals(ownerKey, onlyIfKey)) return;
        ownerKey = null;
        anchor = null;
        avoid.Clear();
        if (GodotObject.IsInstanceValid(box)) box.Visible = false;
    }

    public void RefreshPosition() {
        if (!GodotObject.IsInstanceValid(box) || !box.Visible) return;
        if (anchor == null || !GodotObject.IsInstanceValid(anchor) || !anchor.IsVisibleInTree()) {
            Hide();
            return;
        }
        Reposition();
    }

    private void Reposition() {
        if (anchor == null || !GodotObject.IsInstanceValid(anchor)) return;
        var viewport = root.GetViewportRect().Size;
        float width = Math.Clamp(viewport.X * 0.22f, 270f, 340f);
        titleLabel.CustomMinimumSize = new Vector2(width - 78f, 0);
        bodyLabel.CustomMinimumSize = new Vector2(width - 26f, 0);
        box.Size = new Vector2(width, 0);
        var min = box.GetCombinedMinimumSize();
        var size = new Vector2(Math.Max(width, min.X), min.Y);
        box.Size = size;

        var rect = anchor.GetGlobalRect();
        const float margin = 12f;
        float x, y;
        if (placeRight) {
            // Place clearly outside the entire left dock so the mouse cursor on the relic never covers it.
            x = Math.Max(rightEdgeHint, rect.End.X) + 14f;
            if (x + size.X > viewport.X - margin) x = rect.Position.X - size.X - 14f;
            y = rect.Position.Y - 4f;
        } else if (placeLeft) {
            // Place cleanly to the left of an enemy hitbox (open middle battlefield), avoiding native right-side tips and discard pile.
            x = rect.Position.X - size.X - 16f;
            y = rect.GetCenter().Y - size.Y * 0.5f;
            if (x < viewport.X * 0.22f) {
                x = rect.GetCenter().X - size.X * 0.5f;
                y = rect.Position.Y - size.Y - 16f;
                if (y < margin) y = rect.End.Y + 14f;
            }
        } else if (avoid.Count > 0) {
            // Avoid covering shop prices or the HUD panel when showing an item hover tooltip.
            float ownPriceEndY = rect.End.Y;
            for (int i = 0; i < avoid.Count; i++) {
                var a = avoid[i];
                if (a.Position.X < rect.End.X && a.End.X > rect.Position.X && a.Position.Y >= rect.GetCenter().Y && a.Position.Y <= rect.End.Y + 56f)
                    ownPriceEndY = Math.Max(ownPriceEndY, a.End.Y);
            }
            var candidates = new[] {
                new Vector2(rect.Position.X - size.X - 16f, rect.GetCenter().Y - size.Y * 0.5f),
                new Vector2(rect.End.X + 16f, rect.GetCenter().Y - size.Y * 0.5f),
                new Vector2(rect.GetCenter().X - size.X * 0.5f, rect.Position.Y - size.Y - 34f),
                new Vector2(rect.GetCenter().X - size.X * 0.5f, ownPriceEndY + 12f),
            };
            float bestLoss = float.MaxValue;
            x = rect.GetCenter().X - size.X * 0.5f;
            y = ownPriceEndY + 12f;
            foreach (var cand in candidates) {
                float cx = Math.Clamp(cand.X, margin, Math.Max(margin, viewport.X - size.X - margin));
                float cy = Math.Clamp(cand.Y, margin, Math.Max(margin, viewport.Y - size.Y - margin));
                var candidateRect = new Rect2(cx, cy, size.X, size.Y);
                float loss = candidateRect.Intersection(rect).Area;
                for (int i = 0; i < avoid.Count; i++) loss += candidateRect.Intersection(avoid[i]).Area * 4f;
                if (loss < bestLoss) {
                    bestLoss = loss;
                    x = cx;
                    y = cy;
                    if (loss <= 0f) break;
                }
            }
        } else {
            // Place cleanly below the hovered element (clear of card stat pill when hovering large cards).
            float gapY = rect.Size.Y > 140f ? 42f : 14f;
            x = rect.GetCenter().X - size.X * 0.5f;
            y = rect.End.Y + gapY;
            if (y + size.Y > viewport.Y - margin) y = rect.Position.Y - size.Y - 14f;
        }
        x = Math.Clamp(x, margin, Math.Max(margin, viewport.X - size.X - margin));
        y = Math.Clamp(y, margin, Math.Max(margin, viewport.Y - size.Y - margin));
        box.Position = new Vector2(x, y);
    }

    public void Dispose() {
        Hide();
        if (GodotObject.IsInstanceValid(box)) box.QueueFree();
    }
}
