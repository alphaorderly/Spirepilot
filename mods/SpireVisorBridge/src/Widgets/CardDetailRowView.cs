using System;
using System.Text.RegularExpressions;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Models;

namespace SpireVisorBridge;

// Information-dense single-column deck list row with energy orb, mini portrait,
// title + type badge, single-line effect description, right art vignette, and count pill.
internal sealed class CardDetailRowView {
    private static readonly Regex WhitespaceCollapse = new(@"\s+", RegexOptions.Compiled);

    public readonly Control Box;
    public readonly TextureRect ArtVignette;
    public readonly Control Overlay = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    public readonly TextureRect CostIcon = HudIcons.MakeIcon(null, 18);
    public readonly Label Cost = HudStyle.OutlinedLabel(true, 3);
    public readonly TextureRect StarIcon = HudIcons.MakeIcon(HudIcons.Star, 14);
    public readonly Label StarCost = HudStyle.OutlinedLabel(true, 2);
    public readonly TextureRect ThumbArt = new() {
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
        StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    public readonly Label Title = HudStyle.OutlinedLabel(true, 2);
    public readonly Label TypeBadge = HudStyle.OutlinedLabel(false, 2);
    public readonly Label Description = HudStyle.OutlinedLabel(false, 2);
    public readonly Label Count = HudStyle.OutlinedLabel(true, 2);

    private readonly StyleBox normalStyle = HudSkins.ListRow(false, 0, 0);
    private readonly StyleBox hoverStyle = HudSkins.ListRow(true, 0, 0);
    private readonly StyleBox countStyle = HudSkins.OctaChip(new Color("#3c2a12f2"), 7, 1);

    public Color Accent = HudStyle.Iron;
    public Color RarityEdge = Colors.Transparent;
    public bool Hovered;
    public CardModel? Card;
    public PileType Pile;
    public bool Ko;

    public CardDetailRowView(
        CardHoverPreview preview,
        PileType initialPile,
        CardHoverPreview.Placement placement,
        Control edgeAnchor) {
        Pile = initialPile;
        Box = new Control {
            CustomMinimumSize = new Vector2(0, 40f),
            SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            ClipContents = true,
            MouseFilter = Control.MouseFilterEnum.Stop,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };

        ArtVignette = new TextureRect {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, 0.34f)
        };
        ArtVignette.AnchorLeft = 0.78f;
        ArtVignette.AnchorRight = 1f;
        ArtVignette.AnchorTop = 0f;
        ArtVignette.AnchorBottom = 1f;
        ArtVignette.OffsetLeft = 0;
        ArtVignette.OffsetRight = -3;
        ArtVignette.OffsetTop = 3;
        ArtVignette.OffsetBottom = -3;
        Box.AddChild(ArtVignette);

        Box.Draw += () => {
            var s = Box.Size;
            if (s.X < 16 || s.Y < 10) return;
            Box.DrawStyleBox(Hovered ? hoverStyle : normalStyle, new Rect2(Vector2.Zero, s));
        };

        Overlay.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        Overlay.Draw += () => {
            var s = Overlay.Size;
            if (s.X < 16 || s.Y < 10) return;
            var bg = Hovered ? new Color("#272e30") : new Color("#132028");
            float fadeStart = s.X * 0.77f;
            float fadeEnd = s.X * 0.92f;
            var pts = new Vector2[] {
                new(fadeStart, 3f),
                new(fadeEnd, 3f),
                new(fadeEnd, s.Y - 3f),
                new(fadeStart, s.Y - 3f)
            };
            var solid = new Color(bg.R, bg.G, bg.B, 0.96f);
            var clear = new Color(bg.R, bg.G, bg.B, 0.08f);
            Overlay.DrawPolygon(pts, new[] { solid, clear, clear, solid });

            // Left type accent bar
            Overlay.DrawRect(new Rect2(3f, 5f, 3.5f, s.Y - 10f), Accent);

            // Subtle right rarity edge highlight
            if (RarityEdge.A > 0.05f)
                Overlay.DrawRect(new Rect2(s.X - 5.5f, 5f, 2f, s.Y - 10f), RarityEdge);
        };
        Box.AddChild(Overlay);

        var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        row.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        row.OffsetLeft = 12;
        row.OffsetRight = -12;
        row.OffsetTop = 3;
        row.OffsetBottom = -3;
        row.AddThemeConstantOverride("separation", 9);
        Box.AddChild(row);

        // Column 1: Fixed-width energy/star cost cluster
        var costWrap = new HBoxContainer {
            CustomMinimumSize = new Vector2(36, 0),
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        costWrap.AddThemeConstantOverride("separation", 3);
        costWrap.AddChild(CostIcon);
        Cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Cost.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        costWrap.AddChild(Cost);
        StarIcon.Visible = false;
        StarCost.Visible = false;
        StarCost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        StarCost.AddThemeColorOverride("font_color", HudStyle.Star);
        costWrap.AddChild(StarIcon);
        costWrap.AddChild(StarCost);
        row.AddChild(costWrap);

        // Column 2: Crisp 30x30 mini portrait inside carved frame
        var thumbFrame = new PanelContainer {
            CustomMinimumSize = new Vector2(32, 32),
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        thumbFrame.AddThemeStyleboxOverride("panel", HudStyle.Chip(new Color("#0a1217"), HudStyle.StsRim.Darkened(.18f), 1, 1, 3, 1));
        ThumbArt.CustomMinimumSize = new Vector2(28, 28);
        thumbFrame.AddChild(ThumbArt);
        row.AddChild(thumbFrame);

        // Column 3: Aligned Title + Type badge cluster
        var titleWrap = new HBoxContainer {
            CustomMinimumSize = new Vector2(182, 0),
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        titleWrap.AddThemeConstantOverride("separation", 6);
        Title.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Title.SizeFlagsHorizontal = Control.SizeFlags.ShrinkBegin;
        Title.ClipText = true;
        Title.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        Title.CustomMinimumSize = new Vector2(0, 0);
        titleWrap.AddChild(Title);

        TypeBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        TypeBadge.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#1a2b35d8"), HudStyle.StsRim.Darkened(.15f), 5, 1, 3, 1));
        TypeBadge.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.18f));
        titleWrap.AddChild(TypeBadge);
        row.AddChild(titleWrap);

        // Column 4: Clean single-line card effect description
        Description.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        Description.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Description.ClipText = true;
        Description.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        Description.AddThemeColorOverride("font_color", new Color("#d7e0e6"));
        row.AddChild(Description);

        // Column 5: Right-side warm gold count pill
        Count.Visible = false;
        Count.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        Count.HorizontalAlignment = HorizontalAlignment.Center;
        Count.AddThemeStyleboxOverride("normal", countStyle);
        Count.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.22f));
        row.AddChild(Count);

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

    public void SetFontSize(int size) {
        int sub = Math.Max(11, size - 1);
        int micro = Math.Max(10, size - 2);
        Cost.AddThemeFontSizeOverride("font_size", sub);
        StarCost.AddThemeFontSizeOverride("font_size", micro);
        Title.AddThemeFontSizeOverride("font_size", size);
        TypeBadge.AddThemeFontSizeOverride("font_size", Math.Max(9, size - 3));
        Description.AddThemeFontSizeOverride("font_size", sub);
        Count.AddThemeFontSizeOverride("font_size", sub);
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
        if (Accent != accent || RarityEdge != rarityAccent) {
            Accent = accent;
            RarityEdge = rarityAccent;
            Overlay.QueueRedraw();
        }

        Texture2D? art = null;
        try { art = sample.Portrait; } catch (Exception) { }
        HudIcons.SetTexture(ThumbArt, art);
        HudIcons.SetTexture(ArtVignette, art);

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
        Title.AddThemeColorOverride("font_color", upgrade > 0 ? HudStyle.Positive : HudStyle.StsCream);

        HudStyle.SetText(TypeBadge, HudStyle.CardTypeLabel(sample.Type, ko));
        TypeBadge.AddThemeColorOverride("font_color", accent.Lightened(.20f));

        string rawDesc = RunReader.Text(() => sample.GetDescriptionForPile(pileType, null), "");
        string cleanDesc = WhitespaceCollapse.Replace(HudStyle.GameText(rawDesc), " ").Trim();
        HudStyle.SetText(Description, cleanDesc);

        Count.Visible = count > 1;
        if (Count.Visible) HudStyle.SetText(Count, $"×{count}");
    }
}
