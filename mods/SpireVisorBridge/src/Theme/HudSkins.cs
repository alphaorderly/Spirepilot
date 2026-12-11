using System;
using System.Collections.Generic;
using System.IO;
using Godot;

namespace SpireVisorBridge;

// Unified STS2 game-native 9-patch texture & visual skin system.
// Combines:
// 1) Official STS2 res:// textures loaded with CacheMode.Ignore (hover_tip, reward_item_button, reward_skip_button,
//    tiny_nine_patch, color_tab_bar, back_button, top_bar_char_backdrop, health_bar_*)
// 2) Embedded high-res hand-painted 9-patch textures matched directly to STS2's slate/stone/antique-bronze palette
internal static class HudSkins {
    private static readonly Dictionary<string, Texture2D?> UiCache = new(StringComparer.Ordinal);

    // Embedded high-res STS2-matched UI textures (assets/ui/*.png)
    public static Texture2D? ModalFrameTex => LoadUi("modal_frame");
    public static Texture2D? PanelFrameTex => LoadUi("panel_frame");
    public static Texture2D? PanelGoldTex => LoadUi("panel_frame_gold");
    public static Texture2D? PanelDangerTex => LoadUi("panel_frame_danger");
    public static Texture2D? ButtonSlateTex => LoadUi("button_slate");
    public static Texture2D? ButtonGoldTex => LoadUi("button_gold");
    public static Texture2D? ButtonCrimsonTex => LoadUi("button_crimson");
    public static Texture2D? SlotSocketTex => LoadUi("slot_socket");
    public static Texture2D? OrnateDividerTex => LoadUi("ornate_divider");
    public static Texture2D? ToolbarBarTex => LoadUi("toolbar_bar");
    public static Texture2D? ListRowTex => LoadUi("list_row");
    public static Texture2D? ListRowHoverTex => LoadUi("list_row_hover");
    public static Texture2D? CombatEnergyBarTex => LoadUi("combat_energy_bar");
    public static Texture2D? CombatEndTurnSlateTex => LoadUi("combat_endturn_slate");
    public static Texture2D? CombatEndTurnGoldTex => LoadUi("combat_endturn_gold");
    public static Texture2D? CombatStarTex => LoadUi("orb_star") ?? HudIcons.Star;

    public static Texture2D? CombatOrbTex(string? characterId) {
        if (!string.IsNullOrWhiteSpace(characterId)) {
            string lo = characterId.Trim().ToLowerInvariant();
            int dot = lo.LastIndexOf('.');
            if (dot >= 0) lo = lo[(dot + 1)..];
            string? key = lo switch {
                "ironclad" or "the_ironclad" or "warrior" => "orb_ironclad",
                "silent" or "the_silent" => "orb_silent",
                "defect" or "the_defect" or "robot" => "orb_defect",
                "necrobinder" or "the_necrobinder" or "necro" => "orb_necrobinder",
                "regent" or "the_regent" => "orb_regent",
                _ => null
            };
            if (key != null && LoadUi(key) is { } orb) return orb;
        }
        return HudIcons.Energy(characterId);
    }

    /// <summary>Draws a horizontal 3-slice texture preserving exact 1:1 cap aspect ratios at dst.Size.Y.</summary>
    public static void DrawHorizontal3Slice(CanvasItem canvas, Texture2D? tex, Rect2 dst, float leftSrcPx, float rightSrcPx, Color modulate) {
        var safe = HudIcons.Safe(tex);
        if (safe == null || dst.Size.X < 4f || dst.Size.Y < 4f) return;
        float tw = safe.GetWidth();
        float th = safe.GetHeight();
        if (tw < 4f || th < 4f) return;
        float scale = dst.Size.Y / th;
        float leftW = Math.Min(leftSrcPx * scale, dst.Size.X * 0.45f);
        float rightW = Math.Min(rightSrcPx * scale, dst.Size.X * 0.45f);
        float midW = Math.Max(0f, dst.Size.X - leftW - rightW);
        float midSrcW = Math.Max(1f, tw - leftSrcPx - rightSrcPx);

        if (leftW > 0.5f) {
            canvas.DrawTextureRectRegion(safe,
                new Rect2(dst.Position.X, dst.Position.Y, leftW, dst.Size.Y),
                new Rect2(0f, 0f, leftSrcPx, th), modulate);
        }
        if (midW > 0.5f) {
            canvas.DrawTextureRectRegion(safe,
                new Rect2(dst.Position.X + leftW, dst.Position.Y, midW, dst.Size.Y),
                new Rect2(leftSrcPx, 0f, midSrcW, th), modulate);
        }
        if (rightW > 0.5f) {
            canvas.DrawTextureRectRegion(safe,
                new Rect2(dst.Position.X + leftW + midW, dst.Position.Y, rightW, dst.Size.Y),
                new Rect2(tw - rightSrcPx, 0f, rightSrcPx, th), modulate);
        }
    }

    // Official STS2 res:// UI textures
    public static Texture2D? OfficialHoverTip => HudIcons.LoadGame("res://images/ui/hover_tip.png");
    public static Texture2D? OfficialTinyNinePatch => HudIcons.LoadGame("res://images/ui/tiny_nine_patch.png");
    public static Texture2D? OfficialRewardBanner => HudIcons.LoadGame("res://images/ui/reward_screen/reward_banner.png");
    public static Texture2D? OfficialRewardButton => HudIcons.LoadGame("res://images/ui/reward_screen/reward_item_button.png");
    public static Texture2D? OfficialSkipButton => HudIcons.LoadGame("res://images/ui/reward_screen/reward_skip_button.png");
    public static Texture2D? OfficialColorTabBar => HudIcons.LoadGame("res://images/ui/color_tab_bar.png");
    public static Texture2D? OfficialBackBanner => HudIcons.LoadGame("res://images/atlases/ui_atlas.sprites/back_button.tres");
    public static Texture2D? OfficialBackArrow => HudIcons.LoadGame("res://images/atlases/compressed_atlas.sprites/back_button_arrow.tres");
    public static Texture2D? OfficialTopBackdrop => HudIcons.LoadGame("res://images/atlases/ui_atlas.sprites/top_bar/top_bar_char_backdrop.tres");
    public static Texture2D? OfficialHealthMask => HudIcons.LoadGame("res://images/ui/combat/health_bar.png");
    public static Texture2D? OfficialHealthFill => HudIcons.LoadGame("res://images/ui/combat/health_bar_fill.png");
    public static Texture2D? OfficialHealthStroke => HudIcons.LoadGame("res://images/ui/combat/health_bar_stroke.png");

    public static Texture2D? LoadUi(string name) {
        string key = $"ui/{name}.png";
        if (UiCache.TryGetValue(key, out var cached)) {
            if (cached == null) return null;
            var valid = HudIcons.Safe(cached);
            if (valid != null) return valid;
            UiCache.Remove(key);
        }
        Texture2D? tex = null;
        try {
            using var stream = typeof(HudSkins).Assembly.GetManifestResourceStream(key);
            if (stream != null) {
                using var ms = new MemoryStream();
                stream.CopyTo(ms);
                var img = new Image();
                if (img.LoadPngFromBuffer(ms.ToArray()) == Error.Ok) {
                    // Never generate mipmaps on 9-patch UI frames: anisotropic horizontal/vertical
                    // strip compression on narrow buttons picks high mip levels and blurs the rim!
                    tex = ImageTexture.CreateFromImage(img);
                }
            }
        } catch (Exception) { }
        UiCache[key] = tex;
        return tex;
    }

    public static StyleBox NinePatch(
        Texture2D? tex,
        float marginL, float marginT, float marginR, float marginB,
        float padH, float padV,
        Color? modulate = null,
        Color? fallbackBg = null,
        Color? fallbackBorder = null) {
        var safe = HudIcons.Safe(tex);
        if (safe != null) {
            return new StyleBoxTexture {
                Texture = safe,
                TextureMarginLeft = marginL,
                TextureMarginTop = marginT,
                TextureMarginRight = marginR,
                TextureMarginBottom = marginB,
                ContentMarginLeft = padH,
                ContentMarginRight = padH,
                ContentMarginTop = padV,
                ContentMarginBottom = padV,
                AxisStretchHorizontal = StyleBoxTexture.AxisStretchMode.Stretch,
                AxisStretchVertical = StyleBoxTexture.AxisStretchMode.Stretch,
                ModulateColor = modulate ?? Colors.White
            };
        }
        return HudStyle.StsCard(
            fallbackBg ?? HudStyle.StsTeal,
            fallbackBorder ?? HudStyle.StsRim,
            (int)MathF.Round(padH),
            (int)MathF.Round(padV));
    }

    // Grand modal frame (DeckInspectorModal) with sleek 5.5px STS2 matte slate-teal stone border
    public static StyleBox ModalFrame(float padH = 18, float padV = 14) =>
        NinePatch(ModalFrameTex, 14, 14, 14, 14, padH, padV,
            new Color(1f, 1f, 1f, 0.98f), HudStyle.StsTealDeep, HudStyle.StsRim);

    // Primary tactical panel (CombatDock advice, RunHud panel, drawers, pile bars: 4px rim -> 10px margin)
    public static StyleBox Panel(float padH = 12, float padV = 9, float alpha = 0.96f) =>
        NinePatch(PanelFrameTex, 10, 10, 10, 10, padH, padV,
            new Color(1f, 1f, 1f, alpha), HudStyle.StsTeal, HudStyle.StsRim);

    // Highlighted / Lethal / Active panel with refined 4.5px matte antique-gold rim (6px chamfer -> 12px margin)
    public static StyleBox PanelGold(float padH = 12, float padV = 9, float alpha = 0.98f) =>
        NinePatch(PanelGoldTex, 12, 12, 12, 12, padH, padV,
            new Color(1f, 1f, 1f, alpha), HudStyle.Warm, HudStyle.Gold);

    // Danger / High-threat warning panel with refined 4.5px matte oxblood-crimson rim (6px chamfer -> 12px margin)
    public static StyleBox PanelDanger(float padH = 10, float padV = 7, float alpha = 0.97f) =>
        NinePatch(PanelDangerTex, 12, 12, 12, 12, padH, padV,
            new Color(1f, 1f, 1f, alpha), new Color("#1c171cee"), HudStyle.Danger);

    // Compact chamfered overlay pills for card/reward/enemy marks (4.5px chamfer -> 8px margin fits 22px+ cleanly)
    public static StyleBox PillSlate(float padH = 0, float padV = 0, float alpha = 0.96f) =>
        NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
            new Color(1f, 1f, 1f, alpha), HudStyle.StsTeal, HudStyle.StsRim);

    public static StyleBox PillGold(float padH = 0, float padV = 0, float alpha = 0.98f) =>
        NinePatch(ButtonGoldTex, 8, 8, 8, 8, padH, padV,
            new Color(1f, 1f, 1f, alpha), HudStyle.Warm, HudStyle.Gold);

    public static StyleBox PillDanger(float padH = 0, float padV = 0, float alpha = 0.96f) =>
        NinePatch(ButtonCrimsonTex, 8, 8, 8, 8, padH, padV,
            new Color(0.92f, 0.88f, 0.88f, alpha), new Color("#261517ee"), HudStyle.Danger);

    // Official STS2 hover_tip.png tooltip frame (exact game tooltip material!)
    public static StyleBox Tooltip(float padH = 14, float padV = 11, Color? tint = null) {
        var official = OfficialHoverTip;
        if (HudIcons.Safe(official) != null) {
            return NinePatch(official, 18, 16, 18, 16, padH, padV,
                tint ?? new Color(1f, 1f, 1f, 0.98f), HudStyle.StsTealDeep, HudStyle.Gold);
        }
        return Panel(padH, padV, 0.98f);
    }

    // Authentic STS2 chiseled dark-slate stone panel for RunHudView & details drawer (replaces boxy yellow-rim panel)
    public static StyleBox CoachPanel(float padH = 18, float padV = 14, float alpha = 0.97f) {
        var official = OfficialHoverTip;
        if (HudIcons.Safe(official) != null) {
            return NinePatch(official, 20, 18, 20, 18, padH, padV,
                new Color(1f, 1f, 1f, alpha), HudStyle.StsTealDeep, HudStyle.StsRim);
        }
        return Panel(padH, padV, alpha);
    }

    // Sculpted 3-slice hexagonal bronze-gold / slate header bar (preserves crisp 1:1 beveled hex caps at any height)
    internal sealed class HexPlaqueBar : MarginContainer {
        private bool gold;
        private bool visibleFrame = true;

        public HexPlaqueBar(int padH = 16, int padV = 5) {
            MouseFilter = MouseFilterEnum.Ignore;
            AddThemeConstantOverride("margin_left", padH);
            AddThemeConstantOverride("margin_right", padH);
            AddThemeConstantOverride("margin_top", padV);
            AddThemeConstantOverride("margin_bottom", padV);
            Draw += OnDraw;
        }

        public void SetMode(bool isGold, bool showFrame) {
            if (gold == isGold && visibleFrame == showFrame) return;
            gold = isGold;
            visibleFrame = showFrame;
            QueueRedraw();
        }

        private void OnDraw() {
            if (!visibleFrame || Size.X < 12f || Size.Y < 8f) return;
            var rect = new Rect2(Vector2.Zero, Size);
            var tex = gold ? CombatEndTurnGoldTex : CombatEndTurnSlateTex;
            if (HudIcons.Safe(tex) != null) {
                DrawHorizontal3Slice(this, tex, new Rect2(rect.Position + new Vector2(0f, 1.5f), rect.Size), 34f, 34f,
                    new Color(0f, 0f, 0f, 0.42f));
                DrawHorizontal3Slice(this, tex, rect, 34f, 34f,
                    gold ? new Color(1.03f, 1.0f, 0.95f, 0.98f) : new Color(0.95f, 0.98f, 1.0f, 0.92f));
            } else {
                DrawStyleBox(gold ? PillGold() : PillSlate(), rect);
            }
        }
    }

    // Crisp chamfered co-op party card frame (uses small-chamfer 9-patch — zero diagonal stretch artifacts!)
    public static StyleBox PartyPlaque(bool selected, bool highlighted, bool ready, float padH = 11, float padV = 6) {
        if (selected)
            return NinePatch(ButtonGoldTex, 8, 8, 8, 8, padH, padV,
                new Color(1f, 1f, 1f, 0.99f), HudStyle.Warm, HudStyle.Gold);
        if (highlighted)
            return NinePatch(ButtonGoldTex, 8, 8, 8, 8, padH, padV,
                new Color(0.94f, 0.92f, 0.88f, 0.97f), HudStyle.Warm, HudStyle.Gold);
        if (ready)
            return NinePatch(PanelFrameTex, 10, 10, 10, 10, padH, padV,
                new Color(0.86f, 1.08f, 0.96f, 0.97f), new Color("#132828ea"), HudStyle.Positive);
        return NinePatch(PanelFrameTex, 10, 10, 10, 10, padH, padV,
            new Color(1f, 1f, 1f, 0.96f), HudStyle.StsTeal, HudStyle.StsRim);
    }

    // Crisp chamfered player switcher tab (216x48 button_slate/button_gold: 4.5px chamfer -> 8px margins)
    public static StyleBox SwitcherTab(bool active, bool hovered, float padH = 12, float padV = 5) {
        if (active)
            return NinePatch(ButtonGoldTex, 8, 8, 8, 8, padH, padV,
                new Color(1f, 1f, 1f, 0.99f), HudStyle.Warm, HudStyle.Gold);
        if (hovered)
            return NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
                new Color(1.20f, 1.18f, 1.08f, 1f), new Color("#223a48ee"), HudStyle.Gold);
        return NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
            new Color(0.95f, 0.98f, 1f, 0.96f), HudStyle.StsTealDeep, HudStyle.StsRim);
    }

    // Tactile chamfered slate/gold buttons (216x48 with 8x8 margins: 16px total fits 22-44px buttons with zero overlap)
    public static StyleBox ButtonNormal(float padH = 10, float padV = 4) =>
        NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
            new Color(0.96f, 0.98f, 1f, 0.96f), HudStyle.StsTealDeep, HudStyle.StsRim);

    public static StyleBox ButtonHover(float padH = 10, float padV = 4) =>
        NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
            new Color(1.22f, 1.18f, 1.06f, 1f), new Color("#223a48ee"), HudStyle.Gold);

    public static StyleBox ButtonActive(float padH = 10, float padV = 4) =>
        NinePatch(ButtonGoldTex, 8, 8, 8, 8, padH, padV,
            new Color(1f, 1f, 1f, 0.99f), HudStyle.Warm, HudStyle.Gold);

    public static StyleBox ButtonDisabled(float padH = 10, float padV = 4) =>
        NinePatch(ButtonSlateTex, 8, 8, 8, 8, padH, padV,
            new Color(0.60f, 0.65f, 0.69f, 0.65f), HudStyle.StsTealDeep, HudStyle.StsBorder);

    // Subtle borderless tab button (for sitting cleanly ON TOP of dark slate-bronze toolbar without clashing boxes!)
    public static StyleBox TabOnBarNormal(float padH = 10, float padV = 4) =>
        new StyleBoxEmpty { ContentMarginLeft = padH, ContentMarginRight = padH, ContentMarginTop = padV, ContentMarginBottom = padV };

    public static StyleBox TabOnBarHover(float padH = 10, float padV = 4) =>
        NinePatch(OfficialTinyNinePatch, 14, 14, 14, 14, padH, padV,
            new Color(1f, 0.96f, 0.85f, 0.16f), new Color("#ffffff22"), Colors.Transparent);

    public static StyleBox TabOnBarActive(float padH = 10, float padV = 4) =>
        NinePatch(OfficialTinyNinePatch, 14, 14, 14, 14, padH, padV,
            new Color(0.08f, 0.13f, 0.16f, 0.56f), new Color("#0c151a99"), HudStyle.Gold);

    // High-contrast dark slate-bronze unified toolbar frame (256x48 with 10x10 margins)
    public static StyleBox ToolbarBar(float padH = 12, float padV = 4) =>
        NinePatch(ToolbarBarTex, 10, 10, 10, 10, padH, padV,
            new Color(1f, 1f, 1f, 0.98f), new Color("#101b22f2"), new Color("#6b5636"));

    // Sleek detailed list row frame (256x48 with 8x8 margins)
    public static StyleBox ListRow(bool hovered, float padH = 10, float padV = 4) =>
        hovered
            ? NinePatch(ListRowHoverTex, 8, 8, 8, 8, padH, padV,
                new Color(1f, 1f, 1f, 0.99f), new Color("#262f33f2"), HudStyle.Gold)
            : NinePatch(ListRowTex, 8, 8, 8, 8, padH, padV,
                new Color(1f, 1f, 1f, 0.96f), new Color("#132028ea"), HudStyle.StsRim.Darkened(.25f));

    // Hand-inked octagonal chip using official STS2 tiny_nine_patch.png (48x48; 8px margins fit 18px+ badges cleanly)
    public static StyleBox OctaChip(Color tint, float padH = 7, float padV = 2) =>
        NinePatch(OfficialTinyNinePatch, 8, 8, 8, 8, padH, padV,
            tint, tint, HudStyle.StsBorder);

    // Recessed carved stone socket for relics, potions, and compact item cells
    public static StyleBox Socket(float padH = 4, float padV = 4, Color? tint = null) =>
        NinePatch(SlotSocketTex, 14, 14, 14, 14, padH, padV,
            tint ?? Colors.White, new Color("#0d171de0"), HudStyle.StsRim);

    // Subtle dark recessed tray for sidebars or grouped sub-sections
    public static StyleBox RecessedTray(float padH = 10, float padV = 8) =>
        NinePatch(OfficialTopBackdrop, 18, 18, 18, 18, padH, padV,
            new Color(0.76f, 0.84f, 0.88f, 0.72f), new Color("#0c161cc8"), HudStyle.StsBorder);

    // Hand-painted bronze/slate horizontal divider (replaces sterile 1px HSeparator)
    public static Control MakeDivider(float height = 10f, float alpha = 0.82f) {
        var safe = HudIcons.Safe(OrnateDividerTex);
        if (safe != null) {
            return new TextureRect {
                Texture = safe,
                CustomMinimumSize = new Vector2(0, height),
                SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
                SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
                ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
                StretchMode = TextureRect.StretchModeEnum.Scale,
                Modulate = new Color(1f, 1f, 1f, alpha),
                MouseFilter = Control.MouseFilterEnum.Ignore
            };
        }
        return new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore };
    }

    // Apply unified STS2 button theme overrides cleanly
    public static void StyleButton(Button btn, float padH = 10, float padV = 4, bool active = false) {
        btn.AddThemeStyleboxOverride("normal", active ? ButtonActive(padH, padV) : ButtonNormal(padH, padV));
        btn.AddThemeStyleboxOverride("hover", ButtonHover(padH, padV));
        btn.AddThemeStyleboxOverride("pressed", ButtonActive(padH, padV));
        btn.AddThemeStyleboxOverride("disabled", ButtonDisabled(padH, padV));
        btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.36f) : HudStyle.StsCream);
        btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.34f));
        btn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold.Lightened(.38f));
        btn.AddThemeColorOverride("font_disabled_color", HudStyle.Muted.Darkened(.15f));
        btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        btn.AddThemeConstantOverride("outline_size", 2);
    }

    // Bespoke hand-painted STS2 crimson & antique-bronze Back button (216x48, 10x10 margins, zero mipmap blur)
    public static void StyleOfficialBackButton(Button btn, float padH = 16, float padV = 6) {
        var crimson = HudIcons.Safe(ButtonCrimsonTex);
        if (crimson != null) {
            btn.AddThemeStyleboxOverride("normal", NinePatch(crimson, 8, 8, 8, 8, padH, padV, new Color(0.98f, 0.96f, 0.95f, 0.98f)));
            btn.AddThemeStyleboxOverride("hover", NinePatch(crimson, 8, 8, 8, 8, padH, padV, new Color(1.18f, 1.13f, 1.06f, 1f)));
            btn.AddThemeStyleboxOverride("pressed", NinePatch(crimson, 8, 8, 8, 8, padH, padV, new Color(0.84f, 0.80f, 0.78f, 1f)));
        } else {
            StyleButton(btn, padH, padV);
        }
        btn.AddThemeColorOverride("font_color", HudStyle.StsCream);
        btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.32f));
        btn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold.Lightened(.20f));
        btn.AddThemeColorOverride("font_outline_color", new Color("#240807"));
        btn.AddThemeConstantOverride("outline_size", 3);
        var arrow = HudIcons.Safe(OfficialBackArrow);
        if (arrow != null) HudIcons.SetButtonIcon(btn, arrow, 16);
        btn.Alignment = HorizontalAlignment.Center;
        btn.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        btn.CustomMinimumSize = new Vector2(180, 38);
    }
}
