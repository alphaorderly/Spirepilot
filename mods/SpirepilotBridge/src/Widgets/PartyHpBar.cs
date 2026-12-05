using System;
using Godot;

namespace SpirepilotBridge;

internal sealed class PartyHpBar : Control {
    private static readonly Color StsCream = HudStyle.StsCream;

    public int Hp { get; private set; }
    public int MaxHp { get; private set; } = 1;
    public int Block { get; private set; }
    public int Incoming { get; private set; }

    private readonly Label hpLabel = HudStyle.OutlinedLabel(true, 4);
    private readonly Control blockWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect blockIcon = HudIcons.MakeIcon(HudIcons.Block, 18);
    private readonly Label blockLabel = HudStyle.OutlinedLabel(true, 4);

    public PartyHpBar(float minWidth, float height, int labelSize) {
        CustomMinimumSize = new Vector2(minWidth, height);
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        MouseFilter = Control.MouseFilterEnum.Ignore;

        hpLabel.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        hpLabel.HorizontalAlignment = HorizontalAlignment.Center;
        hpLabel.VerticalAlignment = VerticalAlignment.Center;
        hpLabel.AddThemeFontSizeOverride("font_size", labelSize);
        hpLabel.AddThemeColorOverride("font_color", StsCream);
        hpLabel.AddThemeColorOverride("font_shadow_color", new Color(0f, 0f, 0f, 0.65f));
        hpLabel.AddThemeConstantOverride("shadow_offset_x", 1);
        hpLabel.AddThemeConstantOverride("shadow_offset_y", 2);
        AddChild(hpLabel);

        int iconPx = (int)Math.Clamp(height + 2f, 18f, 26f);
        blockWrap.CustomMinimumSize = new Vector2(iconPx + 4, iconPx);
        blockWrap.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.CenterLeft);
        blockWrap.Position = new Vector2(-4f, -iconPx * 0.5f);
        blockIcon.CustomMinimumSize = new Vector2(iconPx, iconPx);
        blockIcon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        blockWrap.AddChild(blockIcon);

        blockLabel.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        blockLabel.HorizontalAlignment = HorizontalAlignment.Center;
        blockLabel.VerticalAlignment = VerticalAlignment.Center;
        blockLabel.AddThemeFontSizeOverride("font_size", Math.Max(10, labelSize - 1));
        blockLabel.AddThemeColorOverride("font_color", Colors.White);
        blockWrap.AddChild(blockLabel);
        AddChild(blockWrap);

        Draw += Paint;
    }

    public void SetFontSize(int size) {
        hpLabel.AddThemeFontSizeOverride("font_size", size);
        blockLabel.AddThemeFontSizeOverride("font_size", Math.Max(10, size - 1));
    }

    public void SetValues(int hp, int maxHp, int block, int incoming = 0) {
        int safeMax = Math.Max(1, maxHp);
        int safeHp = Math.Clamp(hp, 0, safeMax);
        int safeBlock = Math.Max(0, block);
        int safeInc = Math.Max(0, incoming);
        bool changed = Hp != safeHp || MaxHp != safeMax || Block != safeBlock || Incoming != safeInc;
        Hp = safeHp;
        MaxHp = safeMax;
        Block = safeBlock;
        Incoming = safeInc;

        HudStyle.SetText(hpLabel, $"{Hp} / {MaxHp}");
        bool lowHp = Hp > 0 && Hp * 100 < MaxHp * 35;
        hpLabel.AddThemeColorOverride("font_color", Hp == 0 ? HudStyle.Muted : lowHp ? new Color("#ffd4d4") : StsCream);

        blockWrap.Visible = Block > 0;
        if (Block > 0) HudStyle.SetText(blockLabel, Block.ToString());
        if (changed) QueueRedraw();
    }

    private void Paint() {
        var s = Size;
        if (s.X < 20f || s.Y < 8f) return;

        float padLeft = Block > 0 ? 10f : 0f;
        var barRect = new Rect2(padLeft, 0f, Math.Max(10f, s.X - padLeft), s.Y);
        float ratio = Math.Clamp(Hp / (float)Math.Max(1, MaxHp), 0f, 1f);
        bool lowHp = Hp > 0 && ratio < 0.35f;
        bool midHp = Hp > 0 && ratio >= 0.35f && ratio < 0.60f;
        bool hasBlock = Block > 0;

        if (HudIcons.Safe(HudIcons.HealthBarBg) is { } bgTex) {
            try { DrawTextureRect(bgTex, barRect, false, new Color(0.12f, 0.22f, 0.27f, 0.92f)); }
            catch (ObjectDisposedException) { DrawRect(barRect, new Color("#0b1319f0")); }
        } else {
            DrawRect(barRect, new Color("#0b1319f0"));
        }

        var inner = barRect.Grow(-1.5f);
        if (ratio > 0f && inner.Size.X > 1f) {
            float fillW = Math.Max(3f, inner.Size.X * ratio);
            var fillRect = new Rect2(inner.Position.X, inner.Position.Y, fillW, inner.Size.Y);
            Color baseFill = hasBlock
                ? new Color("#387aa3")
                : lowHp ? new Color("#df3636")
                : midHp ? new Color("#cc7c27")
                : new Color("#bf3535");
            Color topFill = baseFill.Lightened(0.24f);
            Color botFill = baseFill.Darkened(0.22f);

            DrawPolygon(
                new Vector2[] {
                    fillRect.Position,
                    new(fillRect.End.X, fillRect.Position.Y),
                    fillRect.End,
                    new(fillRect.Position.X, fillRect.End.Y)
                },
                new[] { topFill, topFill, botFill, botFill }
            );
            DrawRect(new Rect2(fillRect.Position.X, fillRect.Position.Y, fillW, Math.Max(2f, fillRect.Size.Y * 0.30f)),
                new Color(1f, 1f, 1f, 0.16f));

            int unblocked = Math.Max(0, Incoming - Block);
            if (unblocked > 0 && Hp > 0) {
                float dmgRatio = Math.Clamp(unblocked / (float)Math.Max(1, MaxHp), 0f, ratio);
                float dmgW = Math.Max(3f, inner.Size.X * dmgRatio);
                float dmgX = Math.Max(inner.Position.X, fillRect.End.X - dmgW);
                var dmgRect = new Rect2(dmgX, inner.Position.Y, fillRect.End.X - dmgX, inner.Size.Y);
                DrawRect(dmgRect, new Color(0.08f, 0.01f, 0.02f, 0.58f));
                for (float hx = dmgRect.Position.X - dmgRect.Size.Y; hx < dmgRect.End.X; hx += 6f) {
                    float x1 = Math.Clamp(hx, dmgRect.Position.X, dmgRect.End.X);
                    float x2 = Math.Clamp(hx + dmgRect.Size.Y, dmgRect.Position.X, dmgRect.End.X);
                    if (x2 > x1 + 0.5f) {
                        float y1 = dmgRect.End.Y - (x1 - hx);
                        float y2 = dmgRect.End.Y - (x2 - hx);
                        DrawLine(new Vector2(x1, y1), new Vector2(x2, y2), new Color("#ff7070aa"), 1.2f, true);
                    }
                }
            }
        }

        if (hasBlock) {
            float shieldW = Math.Clamp(Block / (float)Math.Max(1, MaxHp), 0.14f, 1f) * inner.Size.X;
            DrawRect(new Rect2(inner.Position.X, inner.End.Y - 3f, shieldW, 3f), HudStyle.Block.Lightened(.25f));
        }

        Color rim = hasBlock ? HudStyle.Block.Lightened(.12f)
            : lowHp ? new Color("#ff6666")
            : HudStyle.StsRim.Lightened(.08f);
        if (lowHp || hasBlock)
            DrawRect(barRect.Grow(1f), new Color(rim.R, rim.G, rim.B, 0.32f), false, 2f);
        DrawRect(new Rect2(barRect.Position.X + 0.5f, barRect.Position.Y + 0.5f, barRect.Size.X - 1f, barRect.Size.Y - 1f),
            rim, false, hasBlock || lowHp ? 1.8f : 1.2f);
    }
}
