using System;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Models;

namespace SpireVisorBridge;

// Shared compact card list row used by CombatDockView pile trackers and DeckInspectorModal compact list.
internal sealed class CardRowView {
    public readonly Control Box;
    public readonly TextureRect Art;
    public readonly TextureRect CostIcon;
    public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
    public readonly TextureRect StarIcon = HudIcons.MakeIcon(HudIcons.Star, 13);
    public readonly Label StarCost = HudStyle.OutlinedLabel(true, 2);
    public readonly Label Title = HudStyle.OutlinedLabel(false, 2);
    public readonly Label Count = HudStyle.OutlinedLabel(true, 2);
    public readonly Control Overlay = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    public Color Accent = HudStyle.Iron;
    public Color RarityDot = Colors.Transparent;
    public bool Hovered;
    public CardModel? Card;
    public PileType Pile;
    public bool Ko;

    public CardRowView(
        CardHoverPreview preview,
        PileType initialPile,
        CardHoverPreview.Placement placement,
        Control edgeAnchor,
        float minHeight = 25f,
        int costIconSize = 14,
        float artAlpha = 0.26f,
        int padLeft = 6,
        int padRight = 5,
        int separation = 3) {
        Pile = initialPile;
        Box = new Control {
            CustomMinimumSize = new Vector2(0, minHeight),
            SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            ClipContents = true,
            MouseFilter = Control.MouseFilterEnum.Stop
        };
        Art = new TextureRect {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, artAlpha)
        };
        CostIcon = HudIcons.MakeIcon(null, costIconSize);

        Box.Draw += () => {
            var s = Box.Size;
            if (s.X < 10 || s.Y < 8) return;
            var r = new Rect2(Vector2.Zero, s);
            if (HudIcons.Safe(HudSkins.OfficialTinyNinePatch) is { } oct) {
                try { Box.DrawTextureRect(oct, r, false, Hovered ? new Color("#253a46f0") : new Color("#14222ce0")); }
                catch (ObjectDisposedException) { Box.DrawRect(r, Hovered ? new Color("#253a46eb") : new Color("#14222bd8")); }
            } else {
                Box.DrawRect(r, Hovered ? new Color("#253a46eb") : new Color("#14222bd8"));
            }
        };

        Art.AnchorLeft = 0.45f; Art.AnchorRight = 1f; Art.AnchorTop = 0f; Art.AnchorBottom = 1f;
        Art.OffsetLeft = Art.OffsetRight = Art.OffsetTop = Art.OffsetBottom = 0;
        Box.AddChild(Art);

        Overlay.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        Overlay.Draw += () => {
            var s = Overlay.Size;
            if (s.X < 10 || s.Y < 8) return;
            var bg = Hovered ? new Color("#213542") : new Color("#14222b");
            float fadeStart = s.X * 0.48f, fadeEnd = s.X * 0.85f;
            var fadePts = new Vector2[] { new(fadeStart, 0), new(fadeEnd, 0), new(fadeEnd, s.Y), new(fadeStart, s.Y) };
            var solid = new Color(bg.R, bg.G, bg.B, 0.96f);
            var clear = new Color(bg.R, bg.G, bg.B, 0.06f);
            Overlay.DrawPolygon(fadePts, new[] { solid, clear, clear, solid });
            Overlay.DrawRect(new Rect2(1f, 2f, 3f, s.Y - 4f), Accent);
            if (RarityDot.A > 0.05f)
                Overlay.DrawRect(new Rect2(s.X - 3.5f, 3f, 2f, s.Y - 6f), RarityDot);
            Overlay.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f),
                Hovered ? HudStyle.Gold : new Color(HudStyle.StsRim.R, HudStyle.StsRim.G, HudStyle.StsRim.B, 0.26f),
                false, Hovered ? 1.5f : 1f);
        };
        Box.AddChild(Overlay);

        var content = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        content.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        content.OffsetLeft = padLeft; content.OffsetRight = -padRight;
        content.OffsetTop = 1; content.OffsetBottom = -1;
        content.AddThemeConstantOverride("separation", separation);
        Box.AddChild(content);

        content.AddChild(CostIcon);
        Cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Cost.AddThemeColorOverride("font_color", HudStyle.Gold);
        content.AddChild(Cost);

        StarIcon.Visible = false;
        StarCost.Visible = false;
        StarCost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        StarCost.AddThemeColorOverride("font_color", HudStyle.Star);
        content.AddChild(StarIcon);
        content.AddChild(StarCost);

        Title.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        Title.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Title.VerticalAlignment = VerticalAlignment.Center;
        Title.ClipText = true;
        Title.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        content.AddChild(Title);

        Count.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Count.HorizontalAlignment = HorizontalAlignment.Right;
        Count.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.15f));
        content.AddChild(Count);

        Box.MouseEntered += () => {
            Hovered = true;
            Box.QueueRedraw();
            Overlay.QueueRedraw();
            if (Card != null) preview.Show(Card, Pile, Box, placement, Ko, edgeAnchor);
        };
        Box.MouseExited += () => {
            Hovered = false;
            Box.QueueRedraw();
            Overlay.QueueRedraw();
            if (Card != null) preview.Hide(Card);
        };
    }

    public void Bind(
        CardModel sample,
        PileType pileType,
        string title,
        int upgrade,
        string energyCost,
        string starCost,
        int count,
        Color accent,
        Color normalTitleColor,
        Texture2D? energyIconTex,
        bool ko) {
        Card = sample;
        Pile = pileType;
        Ko = ko;
        Color rarityAccent = sample.Rarity switch {
            CardRarity.Rare or CardRarity.Ancient => HudStyle.Gold,
            CardRarity.Uncommon => HudStyle.Skill.Lightened(.15f),
            _ => Colors.Transparent
        };
        if (Accent != accent || RarityDot != rarityAccent) {
            Accent = accent;
            RarityDot = rarityAccent;
            Overlay.QueueRedraw();
        }
        Texture2D? art = null;
        try { art = sample.Portrait; } catch (Exception) { }
        HudIcons.SetTexture(Art, art);

        bool hasEnergy = energyCost.Length > 0;
        CostIcon.Visible = hasEnergy;
        if (hasEnergy) HudIcons.SetTexture(CostIcon, energyIconTex);
        Cost.Visible = hasEnergy;
        if (hasEnergy) HudStyle.SetText(Cost, energyCost);

        bool hasStar = starCost.Length > 0;
        StarIcon.Visible = hasStar;
        StarCost.Visible = hasStar;
        if (hasStar) HudStyle.SetText(StarCost, starCost);

        HudStyle.SetText(Title, title);
        Title.AddThemeColorOverride("font_color", upgrade > 0 ? HudStyle.Positive : normalTitleColor);
        Count.Visible = count > 1;
        if (Count.Visible) HudStyle.SetText(Count, $"×{count}");
    }
}
