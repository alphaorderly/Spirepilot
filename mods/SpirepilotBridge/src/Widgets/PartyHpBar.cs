using System;
using Godot;

namespace SpirepilotBridge;

// Exact Slay the Spire 2 native health bar replica (mirrors scenes/combat/health_bar.tscn):
// - Fixed 16px native bar height (matches 20x16 / 22x16 / 15x16 official textures with zero vertical blur)
// - NinePatchRect HpBackground (patch_margin_left/right = 9, top/bottom = 0)
// - NinePatchRect BlockOutline (visible ONLY when Block > 0, official frost-blue stroke)
// - Clipped Mask NinePatchRect (health_bar.png, ClipChildrenMode.Only) wrapping HpForeground (health_bar_fill.png)
//   so fill and incoming damage NEVER bleed past the slanted ends
internal sealed class PartyHpBar : Control {
    private static readonly Color StsCream = HudStyle.StsCream;
    private static readonly Color NativeBgTint = new(0.165f, 0.376f, 0.420f, 0.78f);
    private static readonly Color NativeBlockOutlineTint = new(0.706f, 0.886f, 1.0f, 1.0f);
    private static readonly Color NativeRedFill = new(0.82f, 0.14f, 0.14f, 1.0f);
    private static readonly Color NativeLowRedFill = new(0.92f, 0.18f, 0.18f, 1.0f);
    private static readonly Color NativeBlockFill = new(0.28f, 0.56f, 0.78f, 1.0f);

    public int Hp { get; private set; }
    public int MaxHp { get; private set; } = 1;
    public int Block { get; private set; }
    public int Incoming { get; private set; }

    private readonly Control barContainer = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly NinePatchRect bgPatch = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly NinePatchRect blockOutline = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly Control fgContainer = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly NinePatchRect maskPatch = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly NinePatchRect fgFill = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ColorRect incomingRect = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false, Color = new Color(0.08f, 0.01f, 0.02f, 0.62f) };

    private readonly Label hpLabel = HudStyle.OutlinedLabel(true, 5);
    private readonly Control blockWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect blockIcon = HudIcons.MakeIcon(HudIcons.Block, 22);
    private readonly Label blockLabel = HudStyle.OutlinedLabel(true, 4);

    public PartyHpBar(float minWidth, float height, int labelSize) {
        float barHeight = Math.Clamp(height, 15f, 18f);
        CustomMinimumSize = new Vector2(minWidth, Math.Max(barHeight + 4f, 20f));
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        MouseFilter = Control.MouseFilterEnum.Ignore;

        // Centered 16px bar container (matches native STS2 health_bar.tscn 1:1)
        barContainer.AnchorLeft = 0f;
        barContainer.AnchorRight = 1f;
        barContainer.AnchorTop = 0.5f;
        barContainer.AnchorBottom = 0.5f;
        barContainer.OffsetLeft = 0f;
        barContainer.OffsetRight = 0f;
        barContainer.OffsetTop = -barHeight * 0.5f;
        barContainer.OffsetBottom = barHeight * 0.5f;
        AddChild(barContainer);

        // 1. Official HpBackground NinePatchRect (patch_margin_left/right = 9, top/bottom = 0)
        bgPatch.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        bgPatch.OffsetLeft = 1f;
        bgPatch.OffsetRight = -1f;
        bgPatch.Texture = HudIcons.Safe(HudIcons.HealthBarBg);
        bgPatch.PatchMarginLeft = 9;
        bgPatch.PatchMarginRight = 9;
        bgPatch.Modulate = NativeBgTint;
        barContainer.AddChild(bgPatch);

        // 2. Official BlockOutline NinePatchRect (ONLY shown when Block > 0, exactly like STS2!)
        blockOutline.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        blockOutline.OffsetLeft = 1f;
        blockOutline.OffsetRight = -1f;
        blockOutline.Texture = HudIcons.Safe(HudSkins.OfficialHealthStroke);
        blockOutline.PatchMarginLeft = 9;
        blockOutline.PatchMarginRight = 9;
        blockOutline.Modulate = NativeBlockOutlineTint;
        barContainer.AddChild(blockOutline);

        // 3. Official HpForegroundContainer + Mask (ClipChildrenMode.Only) so fill NEVER bleeds outside slanted corners
        fgContainer.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        fgContainer.OffsetLeft = 5f;
        fgContainer.OffsetTop = 3f;
        fgContainer.OffsetRight = -5f;
        fgContainer.OffsetBottom = -3f;
        barContainer.AddChild(fgContainer);

        var maskTex = HudIcons.Safe(HudSkins.OfficialHealthMask);
        maskPatch.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        maskPatch.Texture = maskTex;
        maskPatch.PatchMarginLeft = 6;
        maskPatch.PatchMarginRight = 6;
        maskPatch.ClipChildren = maskTex != null ? CanvasItem.ClipChildrenMode.Only : CanvasItem.ClipChildrenMode.Disabled;
        fgContainer.AddChild(maskPatch);

        fgFill.AnchorLeft = 0f;
        fgFill.AnchorRight = 1f;
        fgFill.AnchorTop = 0f;
        fgFill.AnchorBottom = 1f;
        fgFill.OffsetTop = -3f;
        fgFill.OffsetBottom = 3f;
        fgFill.Texture = HudIcons.Safe(HudSkins.OfficialHealthFill);
        fgFill.PatchMarginLeft = 6;
        fgFill.PatchMarginRight = 6;
        fgFill.SelfModulate = NativeRedFill;
        maskPatch.AddChild(fgFill);

        incomingRect.AnchorTop = 0f;
        incomingRect.AnchorBottom = 1f;
        maskPatch.AddChild(incomingRect);

        // 4. Crisp centered HP text (matches STS2 multiplayer_player_state.tscn)
        hpLabel.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        hpLabel.OffsetTop = -3f;
        hpLabel.OffsetBottom = 3f;
        hpLabel.HorizontalAlignment = HorizontalAlignment.Center;
        hpLabel.VerticalAlignment = VerticalAlignment.Center;
        hpLabel.AddThemeFontSizeOverride("font_size", labelSize);
        hpLabel.AddThemeColorOverride("font_color", StsCream);
        hpLabel.AddThemeColorOverride("font_outline_color", new Color("#0c1419"));
        hpLabel.AddThemeColorOverride("font_shadow_color", new Color(0f, 0f, 0f, 0.55f));
        hpLabel.AddThemeConstantOverride("shadow_offset_x", 1);
        hpLabel.AddThemeConstantOverride("shadow_offset_y", 1);
        barContainer.AddChild(hpLabel);

        // 5. Official STS2 Block shield icon sitting cleanly on the left tip when Block > 0
        int iconPx = 22;
        blockWrap.CustomMinimumSize = new Vector2(iconPx, iconPx);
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
        Hp = safeHp;
        MaxHp = safeMax;
        Block = safeBlock;
        Incoming = safeInc;

        float ratio = Math.Clamp(Hp / (float)safeMax, 0f, 1f);
        bool hasBlock = Block > 0;
        bool lowHp = Hp > 0 && ratio < 0.35f;

        barContainer.OffsetLeft = hasBlock ? 10f : 0f;
        blockWrap.Visible = hasBlock;
        blockOutline.Visible = hasBlock;
        if (hasBlock) HudStyle.SetText(blockLabel, Block.ToString());

        fgFill.Visible = ratio > 0f;
        fgFill.AnchorRight = ratio;
        fgFill.SelfModulate = hasBlock ? NativeBlockFill : lowHp ? NativeLowRedFill : NativeRedFill;

        int unblocked = Math.Max(0, Incoming - Block);
        if (unblocked > 0 && Hp > 0) {
            float dmgRatio = Math.Clamp(unblocked / (float)safeMax, 0f, ratio);
            incomingRect.Visible = true;
            incomingRect.AnchorLeft = Math.Max(0f, ratio - dmgRatio);
            incomingRect.AnchorRight = ratio;
        } else {
            incomingRect.Visible = false;
        }

        HudStyle.SetText(hpLabel, $"{Hp} / {MaxHp}");
        hpLabel.AddThemeColorOverride("font_color", Hp == 0 ? HudStyle.Muted : lowHp ? new Color("#ffd4d4") : StsCream);
    }
}
