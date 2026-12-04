using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens;

namespace SpirepilotBridge;

// Native-feeling combat overlay:
// - Left edge: soft vignette scrim, top cluster (frameless relics + compact STS2 teal recommendation card),
//   bottom cluster (1-row deck-tracker draw pile strips above relocated Energy / Star / Fool UI).
// - Top center: compact multiplayer ally strip (1-row pills + on-demand detail popover for hand, relics & deck).
// - Right edge: 1-row deck-tracker discard pile strips cleanly anchored above the native End Turn / Exhaust controls
//   (replacing the hidden native discard pile icon).
internal sealed class CombatDockView : IDisposable {
    private sealed class RelicCell {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(34, 34), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Counter = HudStyle.OutlinedLabel(true, 3);
        public Color HaloColor = Colors.Transparent;
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Gold;

        public RelicCell(InfoHoverTooltip tooltip, Func<float> getDockRightX) {
            Box.Draw += () => {
                if (HaloColor.A <= 0.01f) return;
                var center = Box.Size * 0.5f;
                float r = Math.Min(Box.Size.X, Box.Size.Y) * 0.46f;
                Box.DrawCircle(center, r, new Color(HaloColor.R, HaloColor.G, HaloColor.B, HaloColor.A * 0.28f));
                Box.DrawArc(center, r, 0, Mathf.Tau, 24, HaloColor, 2f, true);
            };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Icon.OffsetLeft = Icon.OffsetTop = 2;
            Icon.OffsetRight = Icon.OffsetBottom = -2;
            Box.AddChild(Icon);

            Counter.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            Counter.GrowHorizontal = Control.GrowDirection.Begin;
            Counter.GrowVertical = Control.GrowDirection.Begin;
            Counter.HorizontalAlignment = HorizontalAlignment.Right;
            Counter.AddThemeFontSizeOverride("font_size", 12);
            Counter.AddThemeColorOverride("font_color", HudStyle.Ink);
            Box.AddChild(Counter);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: true, dockRightX: getDockRightX());
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    // Compact 2-column Slay-the-Spire deck-tracker card cell with colored left accent, subtle right-side portrait art,
    // official energy/star cost icons, crisp card title, rarity indicator, and right-aligned count.
    private sealed class PileRow {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(0, 25), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, ClipContents = true, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, 0.26f)
        };
        public readonly TextureRect CostIcon = HudIcons.MakeIcon(null, 14);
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
        public bool Ko;

        public PileRow(CardHoverPreview preview, PileType pileType, CardHoverPreview.Placement previewPlacement, Control edgeAnchor) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 10 || s.Y < 8) return;
                Box.DrawRect(new Rect2(Vector2.Zero, s), Hovered ? new Color("#213542eb") : new Color("#14222bd8"));
            };

            // Layer 1: right-half portrait background
            Art.AnchorLeft = 0.45f; Art.AnchorRight = 1f; Art.AnchorTop = 0f; Art.AnchorBottom = 1f;
            Art.OffsetLeft = Art.OffsetRight = Art.OffsetTop = Art.OffsetBottom = 0;
            Box.AddChild(Art);

            // Layer 2: smooth fade over portrait left edge + 3px type color bar + rarity accent + crisp border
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
                Overlay.DrawRect(new Rect2(0, 0, 3f, s.Y), Accent);
                if (RarityDot.A > 0.05f)
                    Overlay.DrawRect(new Rect2(s.X - 2.5f, 2f, 2f, s.Y - 4f), RarityDot);
                Overlay.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), Hovered ? HudStyle.Gold : HudStyle.StsBorder, false, Hovered ? 1.5f : 1f);
            };
            Box.AddChild(Overlay);

            var content = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            content.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            content.OffsetLeft = 6; content.OffsetRight = -5;
            content.OffsetTop = 1; content.OffsetBottom = -1;
            content.AddThemeConstantOverride("separation", 3);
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

            // Full-width expanding title inside a 1-row HBoxContainer (ClipText without collapsing min-width!)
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
                if (Card != null) preview.Show(Card, pileType, Box, previewPlacement, Ko, edgeAnchor);
            };
            Box.MouseExited += () => {
                Hovered = false;
                Box.QueueRedraw();
                Overlay.QueueRedraw();
                if (Card != null) preview.Hide(Card);
            };
        }
    }

    private sealed class PileGroup {
        public readonly VBoxContainer Root = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly Label Header = HudStyle.OutlinedLabel(true, 2);
        public readonly GridContainer List = new() { Columns = 2, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<PileRow> Rows = new();
        public PileGroup() {
            Root.AddThemeConstantOverride("separation", 2);
            List.AddThemeConstantOverride("h_separation", 3);
            List.AddThemeConstantOverride("v_separation", 2);
            Root.AddChild(Header);
            Root.AddChild(List);
        }
    }

    private readonly record struct PileEntry(
        string Id, string Title, int Upgrade, string EnergyCost, string StarCost, int EnergySort, int StarSort,
        int Count, CardModel Sample);

    private sealed class PileTracker {
        private static readonly StyleBoxFlat ToggleNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 5, 1, 4, 1);
        private static readonly StyleBoxFlat ToggleHover = HudStyle.Chip(new Color("#213844ee"), HudStyle.Gold, 5, 1, 4, 1);
        private static readonly StyleBoxFlat TogglePressed = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 5, 1, 4, 1);

        public readonly HBoxContainer HeaderRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Button ToggleBtn = new() {
            CustomMinimumSize = new Vector2(24, 22),
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            FocusMode = Control.FocusModeEnum.None
        };
        public readonly Button TitleBtn = new() { Flat = true, Alignment = HorizontalAlignment.Left };
        public readonly Label Breakdown = HudStyle.OutlinedLabel(false, 2);
        public readonly ScrollContainer Scroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
        public readonly VBoxContainer List = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label Empty = HudStyle.OutlinedLabel(false, 2);
        public readonly PileGroup[] Groups = new PileGroup[5];

        private readonly CardHoverPreview hoverPreview;
        private readonly PileType pileType;
        private readonly CardHoverPreview.Placement previewPlacement;
        private readonly Action<bool> onCollapseChanged;
        private CardPile? latestPile;
        private int fontSize = 14;
        private bool lastKo;

        public bool Collapsed { get; private set; }

        public PileTracker(CardHoverPreview preview, PileType type, CardHoverPreview.Placement placement, bool initiallyCollapsed, Action<bool> onToggle) {
            hoverPreview = preview;
            pileType = type;
            previewPlacement = placement;
            Collapsed = initiallyCollapsed;
            onCollapseChanged = onToggle;

            HeaderRow.AddThemeConstantOverride("separation", 4);

            ToggleBtn.AddThemeStyleboxOverride("normal", ToggleNormal);
            ToggleBtn.AddThemeStyleboxOverride("hover", ToggleHover);
            ToggleBtn.AddThemeStyleboxOverride("pressed", TogglePressed);
            ToggleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            ToggleBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            ToggleBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
            ToggleBtn.Pressed += ToggleCollapse;

            TitleBtn.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            TitleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            TitleBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            TitleBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
            TitleBtn.AddThemeConstantOverride("outline_size", 3);
            TitleBtn.Pressed += OpenNativePile;

            Breakdown.AddThemeColorOverride("font_color", HudStyle.Muted);
            Breakdown.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            HeaderRow.AddChild(ToggleBtn);
            HeaderRow.AddChild(TitleBtn);
            HeaderRow.AddChild(Breakdown);

            List.AddThemeConstantOverride("separation", 5);
            Scroll.AddChild(List);
            Scroll.Visible = !Collapsed;
            for (int i = 0; i < Groups.Length; i++) {
                Groups[i] = new PileGroup();
                List.AddChild(Groups[i].Root);
            }
            Empty.HorizontalAlignment = HorizontalAlignment.Left;
            Empty.AddThemeColorOverride("font_color", HudStyle.Muted);
            Empty.Visible = false;
            List.AddChild(Empty);
            UpdateToggleVisual(false);
        }

        private void ToggleCollapse() {
            Collapsed = !Collapsed;
            Scroll.Visible = !Collapsed;
            if (Collapsed) hoverPreview.Hide();
            UpdateToggleVisual(lastKo);
            onCollapseChanged(Collapsed);
        }

        private void UpdateToggleVisual(bool ko) {
            bool isDiscard = pileType == PileType.Discard;
            ToggleBtn.Text = "";
            HudIcons.SetButtonIcon(ToggleBtn, Collapsed ? HudIcons.ChevronRight : HudIcons.ChevronDown, 12);
            ToggleBtn.TooltipText = isDiscard
                ? (Collapsed ? (ko ? "버린 카드 펼치기" : "Expand discard pile") : (ko ? "버린 카드 접기" : "Collapse discard pile"))
                : (Collapsed ? (ko ? "뽑을 카드 펼치기" : "Expand draw pile") : (ko ? "뽑을 카드 접기" : "Collapse draw pile"));
        }

        public void AttachTo(VBoxContainer parent) {
            parent.AddChild(HeaderRow);
            parent.AddChild(Scroll);
        }

        public void SetFontSize(int size) {
            fontSize = size;
            ToggleBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
            TitleBtn.AddThemeFontSizeOverride("font_size", size + 1);
            Breakdown.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
            Empty.AddThemeFontSizeOverride("font_size", size);
            foreach (var g in Groups) {
                g.Header.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
                foreach (var r in g.Rows) StyleRow(r);
            }
        }

        private void StyleRow(PileRow row) {
            int text = Math.Max(11, fontSize - 2);
            row.Cost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            row.StarCost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            row.Title.AddThemeFontSizeOverride("font_size", text);
            row.Count.AddThemeFontSizeOverride("font_size", text);
        }

        public void Sync(CardPile pile, bool ko, string? characterId = null) {
            latestPile = pile;
            lastKo = ko;
            UpdateToggleVisual(ko);
            var cards = pile.Cards;
            bool isDiscard = pileType == PileType.Discard;
            TitleBtn.Text = isDiscard
                ? (ko ? $"버린 카드  {cards.Count}" : $"Discard Pile  {cards.Count}")
                : (ko ? $"뽑을 카드  {cards.Count}" : $"Draw Pile  {cards.Count}");
            TitleBtn.TooltipText = isDiscard
                ? (ko ? "클릭하여 버린 카드 전체 보기 (단축키 S)" : "Click to open discard pile (Hotkey S)")
                : (ko ? "클릭하여 뽑을 카드 전체 보기 (단축키 A)" : "Click to open draw pile (Hotkey A)");

            var buckets = new List<CardModel>[5];
            for (int i = 0; i < buckets.Length; i++) buckets[i] = new List<CardModel>();
            foreach (var card in cards) buckets[GroupIndex(card.Type)].Add(card);

            var counts = new List<string>();
            if (buckets[0].Count > 0) counts.Add((ko ? "파" : "P") + buckets[0].Count);
            if (buckets[1].Count > 0) counts.Add((ko ? "공" : "A") + buckets[1].Count);
            if (buckets[2].Count > 0) counts.Add((ko ? "스" : "S") + buckets[2].Count);
            if (buckets[3].Count > 0) counts.Add((ko ? "저" : "C") + buckets[3].Count);
            if (buckets[4].Count > 0) counts.Add((ko ? "기" : "Q") + buckets[4].Count);
            HudStyle.SetText(Breakdown, string.Join(" ", counts));

            Empty.Visible = cards.Count == 0;
            if (Empty.Visible) {
                HudStyle.SetText(Empty, isDiscard
                    ? (ko ? "버린 카드 없음" : "Discard pile empty")
                    : (ko ? "남은 카드 없음" : "Draw pile empty"));
            }

            var energyTex = HudIcons.Energy(characterId);
            for (int gIdx = 0; gIdx < Groups.Length; gIdx++) {
                var group = Groups[gIdx];
                var list = buckets[gIdx];
                group.Root.Visible = list.Count > 0;
                if (list.Count == 0) continue;

                Color groupColor = GroupColor(gIdx);
                HudStyle.SetText(group.Header, $"{GroupLabel(gIdx, ko)}  {list.Count}");
                group.Header.AddThemeColorOverride("font_color", groupColor);

                var entries = list
                    .GroupBy(c => {
                        var (ec, sc) = CardHoverPreview.FormatCardCostParts(c);
                        return (c.Id.Entry, c.Title, c.CurrentUpgradeLevel, ec, sc);
                    })
                    .Select(g => {
                        var sample = g.First();
                        int eSort = sample.EnergyCost.CostsX ? 98 : sample.EnergyCost.GetWithModifiers(CostModifiers.All) is >= 0 and var v ? v : 99;
                        int sSort = sample.HasStarCostX ? 98 : Math.Max(0, sample.GetStarCostWithModifiers());
                        return new PileEntry(g.Key.Entry, g.Key.Title, g.Key.CurrentUpgradeLevel, g.Key.ec, g.Key.sc, eSort, sSort, g.Count(), sample);
                    })
                    .OrderBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.Title, StringComparer.CurrentCulture)
                    .ToArray();

                while (group.Rows.Count < entries.Length) {
                    var row = new PileRow(hoverPreview, pileType, previewPlacement, Scroll);
                    StyleRow(row);
                    group.List.AddChild(row.Box);
                    group.Rows.Add(row);
                }
                for (int i = 0; i < group.Rows.Count; i++) {
                    var row = group.Rows[i];
                    row.Box.Visible = i < entries.Length;
                    if (!row.Box.Visible) { row.Card = null; continue; }
                    var entry = entries[i];
                    row.Card = entry.Sample;
                    row.Ko = ko;
                    Color rarityAccent = entry.Sample.Rarity switch {
                        CardRarity.Rare or CardRarity.Ancient => HudStyle.Gold,
                        CardRarity.Uncommon => HudStyle.Skill.Lightened(.15f),
                        _ => Colors.Transparent
                    };
                    if (row.Accent != groupColor || row.RarityDot != rarityAccent) {
                        row.Accent = groupColor;
                        row.RarityDot = rarityAccent;
                        row.Overlay.QueueRedraw();
                    }
                    Texture2D? art = null;
                    try { art = entry.Sample.Portrait; } catch (Exception) { }
                    if (row.Art.Texture != art) row.Art.Texture = art;

                    bool hasEnergy = entry.EnergyCost.Length > 0;
                    row.CostIcon.Visible = hasEnergy;
                    if (hasEnergy && row.CostIcon.Texture != energyTex) row.CostIcon.Texture = energyTex;
                    row.Cost.Visible = hasEnergy;
                    if (hasEnergy) HudStyle.SetText(row.Cost, entry.EnergyCost);

                    bool hasStar = entry.StarCost.Length > 0;
                    row.StarIcon.Visible = hasStar;
                    row.StarCost.Visible = hasStar;
                    if (hasStar) HudStyle.SetText(row.StarCost, entry.StarCost);

                    HudStyle.SetText(row.Title, entry.Title);
                    row.Title.AddThemeColorOverride("font_color", entry.Upgrade > 0 ? HudStyle.Positive : HudStyle.Ink);
                    row.Count.Visible = entry.Count > 1;
                    if (row.Count.Visible) HudStyle.SetText(row.Count, $"×{entry.Count}");
                }
            }
        }

        public void LayoutScroll(float width, float maxScrollHeight) {
            Scroll.Visible = !Collapsed;
            if (Collapsed) {
                Scroll.CustomMinimumSize = Vector2.Zero;
                Scroll.MouseFilter = Control.MouseFilterEnum.Ignore;
                return;
            }
            List.CustomMinimumSize = new Vector2(width - 6f, 0);
            float natural = List.GetCombinedMinimumSize().Y + 4f;
            Scroll.CustomMinimumSize = new Vector2(width, Math.Min(natural, maxScrollHeight));
            Scroll.MouseFilter = natural > maxScrollHeight ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;
        }

        private void OpenNativePile() {
            if (latestPile == null) return;
            try {
                NCardPileScreen.ShowScreen(latestPile, Array.Empty<string>());
            } catch (Exception) { }
        }
    }

    private static bool savedDrawCollapsed;
    private static bool savedDiscardCollapsed;

    public readonly Control Root = new() { Name = "SpirepilotCombatHud", TopLevel = true, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Theme theme = HudStyle.Theme();

    // Soft left-edge and right-edge dark vignette scrims (fade transparently into the game world — no hard wall!)
    private readonly Control scrim = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Control rightScrim = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    // Top-anchored cluster: Relics + compact Action Recommendation card
    private readonly VBoxContainer topCluster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ScrollContainer relicScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly HFlowContainer relicGrid = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<RelicCell> relicPool = new();
    private readonly Dictionary<RelicModel, (int Amount, ulong FlashUntil)> relicState = new();

    private sealed class StepRow {
        private static readonly StyleBoxFlat NormalStyle = new() { BgColor = Colors.Transparent, ContentMarginLeft = 3, ContentMarginRight = 3, ContentMarginTop = 1, ContentMarginBottom = 1 };
        private static readonly StyleBoxFlat HoverStyle = HudStyle.Chip(new Color("#213844b8"), HudStyle.Gold.Darkened(.25f), 3, 1, 4, 1);

        public readonly PanelContainer Box = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Marker = HudIcons.MakeIcon(null, 13);
        public readonly Label Text = HudStyle.OutlinedLabel(false, 2);
        public int Index;
        public string CardKey = "", TargetId = "";
        public string TipTitle = "", TipBody = "";

        public StepRow(InfoHoverTooltip tooltip, Func<float> getDockRightX, Action<int?, string?, string?> onHoverChanged) {
            Box.AddThemeStyleboxOverride("panel", NormalStyle);
            var row = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 4);
            Box.AddChild(row);

            Marker.Visible = false;
            row.AddChild(Marker);

            Text.AutowrapMode = TextServer.AutowrapMode.WordSmart;
            Text.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Text.MouseFilter = Control.MouseFilterEnum.Ignore;
            row.AddChild(Text);

            Box.MouseEntered += () => {
                Box.AddThemeStyleboxOverride("panel", HoverStyle);
                onHoverChanged(Index, CardKey, TargetId);
                if (TipBody.Length > 0)
                    tooltip.Show(this, null, TipTitle, "", TipBody, HudStyle.Gold, Box, rightOfDock: true, dockRightX: getDockRightX());
            };
            Box.MouseExited += () => {
                Box.AddThemeStyleboxOverride("panel", NormalStyle);
                onHoverChanged(null, null, null);
                tooltip.Hide(this);
            };
        }
    }

    private static readonly StyleBoxFlat FocusNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsBorder, 6, 2, 5, 1);
    private static readonly StyleBoxFlat FocusHover = HudStyle.Chip(new Color("#213844ee"), HudStyle.Gold.Darkened(.15f), 6, 2, 5, 1);
    private static readonly StyleBoxFlat FocusActive = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 6, 2, 5, 1);

    private readonly PanelContainer adviceCard = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly VBoxContainer adviceCol = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer adviceHeader = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect adviceTitleIcon = HudIcons.MakeIcon(HudIcons.LethalEmblem, 18);
    private readonly Label adviceTitle = HudStyle.OutlinedLabel(true, 3);
    private readonly Label stepBadge = HudStyle.OutlinedLabel(true, 2);
    private readonly HFlowContainer vitalsRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer incomingWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect incomingIcon = HudIcons.MakeIcon(HudIcons.Intent(MegaCrit.Sts2.Core.MonsterMoves.Intents.IntentType.Attack, 15), 16);
    private readonly Label incomingLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly HBoxContainer blockWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect blockIcon = HudIcons.MakeIcon(HudIcons.Block, 15);
    private readonly Label blockLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly Label minTakenLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly HBoxContainer allyStatusRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect allyStatusIcon = HudIcons.MakeIcon(HudIcons.CheckMark, 14);
    private readonly Label allyStatusLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly HBoxContainer lethalRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect lethalIcon = HudIcons.MakeIcon(HudIcons.LethalEmblem, 16);
    private readonly Label lethalBanner = HudStyle.OutlinedLabel(true, 2);
    private readonly HBoxContainer targetRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect targetIcon = HudIcons.MakeIcon(HudIcons.FocusTarget, 15);
    private readonly Label targetBanner = HudStyle.OutlinedLabel(true, 2);
    private readonly HFlowContainer outcomeRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly Label outcomeBlockLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly Label outcomeTakenLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly Label outcomeKillsLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly VBoxContainer planSteps = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<StepRow> stepPool = new();
    private static readonly StyleBoxFlat AdviceCardLethal = HudStyle.StsCard(new Color("#2b2416ec"), HudStyle.Gold.Lightened(.18f), 10, 6, 7, 2);
    private static readonly StyleBoxFlat AdviceCardActive = HudStyle.StsCard(new Color("#1d2b2ae8"), HudStyle.Gold, 10, 6, 7, 2);
    private static readonly StyleBoxFlat AdviceCardIdle = HudStyle.StsCard(HudStyle.StsTeal, HudStyle.StsBorder, 10, 6, 7, 2);
    private int appliedAdviceCardStyle = -1;
    private readonly HBoxContainer strategyRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect strategyIcon = HudIcons.MakeIcon(HudIcons.AiStrategist, 15);
    private readonly Label strategyLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly Button autoModeBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand, Visible = false };
    private readonly HBoxContainer coopRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect coopIcon = HudIcons.MakeIcon(HudIcons.CoopCrest, 15);
    private readonly Label coopBanner = HudStyle.OutlinedLabel(false, 2);
    private readonly HBoxContainer safetyRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect safetyIcon = HudIcons.MakeIcon(HudIcons.SafetyWarning, 16);
    private readonly Label safetyBanner = HudStyle.OutlinedLabel(false, 2);
    private readonly Label adviceSummary = HudStyle.Label();
    private readonly HBoxContainer staleRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect staleIcon = HudIcons.MakeIcon(HudIcons.StatusDiamond, 13);
    private readonly Label staleBanner = HudStyle.OutlinedLabel(false, 2);
    private readonly HBoxContainer hoverWhatIfRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect hoverWhatIfIcon = HudIcons.MakeIcon(HudIcons.ChevronRight, 13);
    private readonly Label hoverWhatIfBanner = HudStyle.OutlinedLabel(false, 2);
    private readonly Button altToggle = new() { Visible = false };
    // Secondary notes (co-op advice, cards the simulation skipped) fold into one line so the card keeps its height.
    private static bool savedExtrasOpen;
    private readonly Button extrasToggle = new() { Flat = true, FocusMode = Control.FocusModeEnum.None, Visible = false,
        Alignment = HorizontalAlignment.Left, MouseDefaultCursorShape = Control.CursorShape.PointingHand };
    private readonly VBoxContainer extrasBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly Label excludedLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly HBoxContainer focusRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly (string Code, Button Btn)[] focusButtons;
    private readonly HBoxContainer actionRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    public readonly Button Guide = new();
    public readonly Button DetailsBtn = new();

    // Bottom-left cluster: Draw pile 1-row tracker + transparent slot for relocated native Energy/Star/Fool UI
    private readonly VBoxContainer bottomCluster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly PileTracker drawTracker;

    // Right cluster: Discard pile 1-row tracker anchored cleanly above End Turn / Exhaust controls
    private readonly VBoxContainer discardCluster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly PileTracker discardTracker;

    // Transparent bottom spacer reserving clean room for the relocated native Energy/Star/Fool UI
    private readonly Control energySlot = new() {
        CustomMinimumSize = new Vector2(0, 76),
        MouseFilter = Control.MouseFilterEnum.Ignore
    };

    // Right-side details drawer
    private readonly PanelContainer drawer = new();
    private readonly Label drawerHeading = HudStyle.OutlinedLabel(true, 3);
    private readonly Button drawerClose = new();
    private readonly ScrollContainer drawerScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly Label drawerText = HudStyle.Label();
    private readonly HudEvidence drawerEvidence = new();

    private int fontSize;
    private string? drawerPage;
    private Rect2 dockBounds;
    private float cachedViewportY;
    private float cachedEndTurnTop;

    public HudMarks Marks { get; }
    public CardHoverPreview HoverPreview { get; }
    public InfoHoverTooltip InfoTooltip { get; }
    public CombatPartyBar PartyBar { get; }
    public EnemyIntelPanel EnemyIntel { get; }
    /// <summary>Screen rect reserved for the relocated native Energy / Star / Fool UI.</summary>
    public Rect2 EnergySlotRect { get; private set; }

    /// <summary>Grow or shrink the reserved slot to the measured resource group so nothing above overlaps it.</summary>
    public void ReserveEnergyHeight(float measured) {
        float height = Math.Max(76f, MathF.Ceiling(measured) + 10f);
        if (Math.Abs(energySlot.CustomMinimumSize.Y - height) < 1f) return;
        energySlot.CustomMinimumSize = new Vector2(0, height);
        Place();
    }
    public float EnergyAnchorScale => 0.70f;
    public int? HoveredStepIndex { get; private set; }
    public string? HoveredCardKey { get; private set; }
    public string? HoveredTargetId { get; private set; }
    public Rect2 PanelRect => dockBounds;
    public Rect2 DrawerRect => drawer.Visible ? drawer.GetRect() : default;
    public bool DrawerOpen => drawer.Visible;
    public bool Alive => GodotObject.IsInstanceValid(Root) && Root.IsInsideTree() && !Root.IsQueuedForDeletion();

    public CombatDockView(
        Control owner,
        Action primaryClick,
        Action detailsClick,
        Action closeClick,
        Action altClick,
        Action<string> focusClick,
        Action autoModeClick) {
        // STS2 teal button theme for the combat dock
        foreach (var (state, fill, edge) in new[] {
            ("normal", HudStyle.StsTealDeep, HudStyle.StsRim),
            ("disabled", HudStyle.StsTealDeep, HudStyle.StsBorder),
            ("hover", new Color("#213844ee"), HudStyle.Gold),
            ("pressed", HudStyle.Warm, HudStyle.Gold)
        })
            theme.SetStylebox(state, "Button", HudStyle.StsCard(fill, edge, 10, 5, 5, 1));

        Root.Theme = theme;
        owner.AddChild(Root);
        Marks = new HudMarks(Root);
        HoverPreview = new CardHoverPreview(Root);
        InfoTooltip = new InfoHoverTooltip(Root);
        PartyBar = new CombatPartyBar(Root, HoverPreview, InfoTooltip);
        EnemyIntel = new EnemyIntelPanel(Root, InfoTooltip, Place);

        // Soft horizontal edge fades so the dungeon remains visible in empty space
        scrim.Draw += () => {
            var s = scrim.Size;
            if (s.X < 10 || s.Y < 10) return;
            float mid = s.X * 0.72f;
            var left = new Color(0.04f, 0.08f, 0.11f, 0.48f);
            var midC = new Color(0.04f, 0.08f, 0.11f, 0.22f);
            var clear = new Color(0.04f, 0.08f, 0.11f, 0f);
            scrim.DrawPolygon(new Vector2[] { new(0, 0), new(mid, 0), new(mid, s.Y), new(0, s.Y) }, new[] { left, midC, midC, left });
            scrim.DrawPolygon(new Vector2[] { new(mid, 0), new(s.X, 0), new(s.X, s.Y), new(mid, s.Y) }, new[] { midC, clear, clear, midC });
        };
        Root.AddChild(scrim);
        Root.MoveChild(scrim, 0);

        rightScrim.Draw += () => {
            var s = rightScrim.Size;
            if (s.X < 10 || s.Y < 10) return;
            float mid = s.X * 0.28f;
            var clear = new Color(0.04f, 0.08f, 0.11f, 0f);
            var midC = new Color(0.04f, 0.08f, 0.11f, 0.22f);
            var right = new Color(0.04f, 0.08f, 0.11f, 0.48f);
            rightScrim.DrawPolygon(new Vector2[] { new(0, 0), new(mid, 0), new(mid, s.Y), new(0, s.Y) }, new[] { clear, midC, midC, clear });
            rightScrim.DrawPolygon(new Vector2[] { new(mid, 0), new(s.X, 0), new(s.X, s.Y), new(mid, s.Y) }, new[] { midC, right, right, midC });
        };
        Root.AddChild(rightScrim);
        Root.MoveChild(rightScrim, 1);

        // Top Cluster: Relics + Compact Advice Card
        topCluster.AddThemeConstantOverride("separation", 7);
        Root.AddChild(topCluster);

        relicGrid.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        relicGrid.AddThemeConstantOverride("h_separation", 4);
        relicGrid.AddThemeConstantOverride("v_separation", 4);
        relicScroll.AddChild(relicGrid);
        topCluster.AddChild(relicScroll);

        adviceCard.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTeal, HudStyle.StsBorder, 10, 7, 7, 2));
        adviceCol.AddThemeConstantOverride("separation", 4);
        adviceCard.AddChild(adviceCol);
        topCluster.AddChild(adviceCard);

        adviceHeader.AddThemeConstantOverride("separation", 5);
        adviceTitleIcon.Visible = false;
        adviceHeader.AddChild(adviceTitleIcon);
        adviceTitle.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        adviceTitle.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        adviceTitle.MaxLinesVisible = 2;
        adviceTitle.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        adviceTitle.AddThemeColorOverride("font_color", HudStyle.Ink);
        stepBadge.AddThemeColorOverride("font_color", HudStyle.Gold);
        stepBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkBegin;
        stepBadge.Visible = false;
        adviceHeader.AddChild(adviceTitle);
        adviceHeader.AddChild(stepBadge);
        adviceCol.AddChild(adviceHeader);

        strategyRow.AddThemeConstantOverride("separation", 5);
        strategyRow.AddChild(strategyIcon);
        strategyLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        strategyLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        strategyLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
        strategyRow.AddChild(strategyLabel);
        adviceCol.AddChild(strategyRow);

        // Compact 1-row icon telemetry bar (Official Attack Intent + Official Block Shield + Min Taken)
        vitalsRow.AddThemeConstantOverride("h_separation", 10);
        vitalsRow.AddThemeConstantOverride("v_separation", 2);
        incomingWrap.AddThemeConstantOverride("separation", 3);
        incomingWrap.AddChild(incomingIcon);
        incomingWrap.AddChild(incomingLabel);
        vitalsRow.AddChild(incomingWrap);
        blockWrap.AddThemeConstantOverride("separation", 3);
        blockWrap.AddChild(blockIcon);
        blockWrap.AddChild(blockLabel);
        vitalsRow.AddChild(blockWrap);
        vitalsRow.AddChild(minTakenLabel);
        minTakenLabel.Visible = false;
        adviceCol.AddChild(vitalsRow);

        allyStatusRow.AddThemeConstantOverride("separation", 5);
        allyStatusRow.AddChild(allyStatusIcon);
        allyStatusLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        allyStatusRow.AddChild(allyStatusLabel);
        adviceCol.AddChild(allyStatusRow);

        lethalRow.AddThemeConstantOverride("separation", 5);
        lethalRow.AddChild(lethalIcon);
        lethalBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        lethalBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        lethalBanner.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.18f));
        lethalRow.AddChild(lethalBanner);
        adviceCol.AddChild(lethalRow);

        targetRow.AddThemeConstantOverride("separation", 5);
        targetRow.AddChild(targetIcon);
        targetBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        targetBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        targetBanner.AddThemeColorOverride("font_color", HudStyle.Danger.Lightened(.25f));
        targetRow.AddChild(targetBanner);
        adviceCol.AddChild(targetRow);

        outcomeRow.AddThemeConstantOverride("h_separation", 8);
        outcomeRow.AddThemeConstantOverride("v_separation", 2);
        outcomeRow.AddChild(outcomeBlockLabel);
        outcomeRow.AddChild(outcomeTakenLabel);
        outcomeRow.AddChild(outcomeKillsLabel);
        adviceCol.AddChild(outcomeRow);

        planSteps.AddThemeConstantOverride("separation", 2);
        adviceCol.AddChild(planSteps);

        coopRow.AddThemeConstantOverride("separation", 5);
        coopRow.AddChild(coopIcon);
        coopBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        coopBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        coopBanner.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.2f));
        coopRow.AddChild(coopBanner);
        extrasBox.AddChild(coopRow);

        excludedLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        excludedLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
        excludedLabel.Visible = false;
        extrasBox.AddChild(excludedLabel);

        safetyRow.AddThemeConstantOverride("separation", 5);
        safetyRow.AddChild(safetyIcon);
        safetyBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        safetyBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        safetyBanner.AddThemeColorOverride("font_color", new Color("#f0b858"));
        safetyRow.AddChild(safetyBanner);
        adviceCol.AddChild(safetyRow);

        adviceSummary.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        adviceSummary.MaxLinesVisible = 2;
        adviceSummary.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        adviceSummary.AddThemeColorOverride("font_color", HudStyle.Muted);
        adviceCol.AddChild(adviceSummary);

        staleRow.AddThemeConstantOverride("separation", 5);
        staleRow.AddChild(staleIcon);
        staleBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        staleBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        staleBanner.AddThemeColorOverride("font_color", new Color("#d8a657"));
        staleRow.AddChild(staleBanner);
        adviceCol.AddChild(staleRow);

        extrasToggle.AddThemeColorOverride("font_color", HudStyle.Muted);
        extrasToggle.Pressed += () => {
            savedExtrasOpen = !savedExtrasOpen;
            extrasBox.Visible = savedExtrasOpen;
            UpdateExtrasToggle(extrasCount, ko: extrasKo);
            Place();
        };
        adviceCol.AddChild(extrasToggle);
        extrasBox.AddThemeConstantOverride("separation", 2);
        adviceCol.AddChild(extrasBox);

        hoverWhatIfRow.AddThemeConstantOverride("separation", 4);
        hoverWhatIfRow.AddChild(hoverWhatIfIcon);
        hoverWhatIfBanner.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        hoverWhatIfBanner.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        hoverWhatIfBanner.AddThemeColorOverride("font_color", HudStyle.Positive.Lightened(.14f));
        hoverWhatIfRow.AddChild(hoverWhatIfBanner);
        adviceCol.AddChild(hoverWhatIfRow);

        altToggle.Pressed += altClick;
        adviceCol.AddChild(altToggle);

        // Intent focus selector chips (Balanced / Defensive / Aggressive / Co-op)
        focusRow.AddThemeConstantOverride("separation", 4);
        var focusDefs = new[] { "balanced", "defensive", "aggressive", "coop" };
        focusButtons = new (string, Button)[focusDefs.Length];
        for (int i = 0; i < focusDefs.Length; i++) {
            string code = focusDefs[i];
            var btn = new Button {
                FocusMode = Control.FocusModeEnum.None,
                SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
                MouseDefaultCursorShape = Control.CursorShape.PointingHand
            };
            btn.AddThemeStyleboxOverride("normal", FocusNormal);
            btn.AddThemeStyleboxOverride("hover", FocusHover);
            btn.AddThemeStyleboxOverride("pressed", FocusActive);
            btn.Pressed += () => focusClick(code);
            focusRow.AddChild(btn);
            focusButtons[i] = (code, btn);
        }
        adviceCol.AddChild(focusRow);

        // Decoupled bottom action bar: [Auto/Manual] + [AI Action (Briefing / Re-analyze / Cancel)] + [ⓘ Details]
        actionRow.AddThemeConstantOverride("separation", 5);
        autoModeBtn.AddThemeStyleboxOverride("normal", FocusNormal);
        autoModeBtn.AddThemeStyleboxOverride("hover", FocusHover);
        autoModeBtn.AddThemeStyleboxOverride("pressed", FocusActive);
        autoModeBtn.Pressed += autoModeClick;
        Guide.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        Guide.FocusMode = Control.FocusModeEnum.None;
        Guide.Pressed += primaryClick;
        DetailsBtn.FocusMode = Control.FocusModeEnum.None;
        DetailsBtn.CustomMinimumSize = new Vector2(64, 0);
        DetailsBtn.Pressed += detailsClick;
        actionRow.AddChild(autoModeBtn);
        actionRow.AddChild(Guide);
        actionRow.AddChild(DetailsBtn);
        adviceCol.AddChild(actionRow);

        // Bottom-left Cluster: Draw Pile Tracker + transparent slot for relocated native Energy/Star/Fool UI
        bottomCluster.AddThemeConstantOverride("separation", 7);
        Root.AddChild(bottomCluster);
        drawTracker = new PileTracker(HoverPreview, PileType.Draw, CardHoverPreview.Placement.Right, savedDrawCollapsed, collapsed => {
            savedDrawCollapsed = collapsed;
            Place();
        });
        drawTracker.AttachTo(bottomCluster);
        bottomCluster.AddChild(energySlot);

        // Right Cluster: Discard Pile Tracker anchored cleanly above End Turn / Exhaust controls
        discardCluster.AddThemeConstantOverride("separation", 7);
        Root.AddChild(discardCluster);
        discardTracker = new PileTracker(HoverPreview, PileType.Discard, CardHoverPreview.Placement.Left, savedDiscardCollapsed, collapsed => {
            savedDiscardCollapsed = collapsed;
            Place();
        });
        discardTracker.AttachTo(discardCluster);

        // Right-side details drawer
        Root.AddChild(drawer);
        drawer.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTealDeep, HudStyle.Gold.Darkened(.15f), 12, 10, 8, 2));
        var dCol = new VBoxContainer();
        drawer.AddChild(dCol);
        var dHead = new HBoxContainer();
        dCol.AddChild(dHead);
        drawerHeading.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        drawerHeading.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        drawerHeading.AddThemeColorOverride("font_color", HudStyle.Gold);
        dHead.AddChild(drawerHeading);
        dHead.AddChild(drawerClose);
        drawerClose.Pressed += closeClick;
        dCol.AddChild(drawerScroll);
        drawerScroll.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        var dInset = new MarginContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        dInset.AddThemeConstantOverride("margin_right", 7);
        drawerScroll.AddChild(dInset);
        var dContent = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        dInset.AddChild(dContent);
        drawerText.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        drawerText.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        dContent.AddChild(drawerText);
        dContent.AddChild(drawerEvidence.List);
        drawer.Hide();
    }

    public void SetStyle(int size) {
        int desired = Math.Clamp(size, 12, 24);
        if (fontSize == desired) return;
        fontSize = desired;
        theme.DefaultFontSize = desired + 1;
        foreach (var type in new[] { "Button", "Label" }) theme.SetFontSize("font_size", type, desired + 1);
        adviceTitle.AddThemeFontSizeOverride("font_size", desired + 1);
        stepBadge.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        strategyLabel.AddThemeFontSizeOverride("font_size", Math.Max(10, desired - 2));
        autoModeBtn.AddThemeFontSizeOverride("font_size", Math.Max(10, desired - 2));
        incomingLabel.AddThemeFontSizeOverride("font_size", desired);
        blockLabel.AddThemeFontSizeOverride("font_size", desired);
        int sub = Math.Max(11, desired - 1);
        int micro = Math.Max(10, desired - 2);
        minTakenLabel.AddThemeFontSizeOverride("font_size", sub);
        allyStatusLabel.AddThemeFontSizeOverride("font_size", sub);
        lethalBanner.AddThemeFontSizeOverride("font_size", sub);
        targetBanner.AddThemeFontSizeOverride("font_size", sub);
        outcomeBlockLabel.AddThemeFontSizeOverride("font_size", sub);
        outcomeTakenLabel.AddThemeFontSizeOverride("font_size", sub);
        outcomeKillsLabel.AddThemeFontSizeOverride("font_size", sub);
        coopBanner.AddThemeFontSizeOverride("font_size", sub);
        excludedLabel.AddThemeFontSizeOverride("font_size", micro);
        extrasToggle.AddThemeFontSizeOverride("font_size", micro);
        safetyBanner.AddThemeFontSizeOverride("font_size", sub);
        adviceSummary.AddThemeFontSizeOverride("font_size", sub);
        staleBanner.AddThemeFontSizeOverride("font_size", micro);
        hoverWhatIfBanner.AddThemeFontSizeOverride("font_size", sub);
        altToggle.AddThemeFontSizeOverride("font_size", sub);
        DetailsBtn.AddThemeFontSizeOverride("font_size", sub);
        foreach (var (_, btn) in focusButtons) btn.AddThemeFontSizeOverride("font_size", micro);
        drawerHeading.AddThemeFontSizeOverride("font_size", desired + 3);
        drawTracker.SetFontSize(desired);
        discardTracker.SetFontSize(desired);
        foreach (var step in stepPool) step.Text.AddThemeFontSizeOverride("font_size", sub);
        HoverPreview.SetFontSize(desired);
        InfoTooltip.SetFontSize(desired);
        PartyBar.SetFontSize(desired);
        EnemyIntel.SetFontSize(desired);
    }

    public void SyncRelics(IReadOnlyList<RelicModel> relics) {
        relicScroll.Visible = relics.Count > 0;
        if (relics.Count == 0) return;

        ulong now = Time.GetTicksMsec();
        while (relicPool.Count < relics.Count) {
            var cell = new RelicCell(InfoTooltip, () => dockBounds.End.X);
            relicGrid.AddChild(cell.Box);
            relicPool.Add(cell);
        }
        for (int i = 0; i < relicPool.Count; i++) {
            var cell = relicPool[i];
            cell.Box.Visible = i < relics.Count;
            if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
            var relic = relics[i];
            Texture2D? icon = null;
            try { icon = relic.Icon; } catch (Exception) { }
            if (cell.Icon.Texture != icon) cell.Icon.Texture = icon;

            bool showCounter = false;
            int amount = 0;
            try { showCounter = relic.ShowCounter; amount = relic.DisplayAmount; } catch (Exception) { }
            cell.Counter.Visible = showCounter;
            if (showCounter) HudStyle.SetText(cell.Counter, amount.ToString());

            ulong flashUntil = 0;
            if (relicState.TryGetValue(relic, out var prev)) {
                flashUntil = prev.FlashUntil;
                if (prev.Amount != amount) flashUntil = now + 500;
            }
            relicState[relic] = (amount, flashUntil);
            bool flashing = now < flashUntil;

            var status = RelicStatus.Normal;
            bool used = false;
            try { status = relic.Status; used = relic.IsUsedUp || relic.IsMelted; } catch (Exception) { }

            Color nextHalo;
            if (flashing) {
                cell.Box.Modulate = Colors.White;
                nextHalo = HudStyle.Gold.Lightened(.3f);
            } else if (status == RelicStatus.Active) {
                cell.Box.Modulate = Colors.White;
                nextHalo = HudStyle.Gold;
            } else if (status == RelicStatus.Disabled || used) {
                cell.Box.Modulate = new Color(1f, 1f, 1f, 0.38f);
                nextHalo = Colors.Transparent;
            } else {
                cell.Box.Modulate = Colors.White;
                nextHalo = Colors.Transparent;
            }
            if (cell.HaloColor != nextHalo) {
                cell.HaloColor = nextHalo;
                cell.Box.QueueRedraw();
            }

            cell.TipIcon = icon;
            cell.TipTitle = RunReader.Text(() => relic.Title.GetFormattedText(), relic.Id.Entry);
            cell.TipBadge = showCounter ? amount.ToString() : "";
            cell.TipBody = RunReader.Text(() => relic.DynamicDescription.GetFormattedText(), "");
            cell.TipAccent = status == RelicStatus.Active ? HudStyle.Gold : HudStyle.StsRim.Lightened(.2f);
        }
    }

    private static string RoleTag(string role, bool ko) => role switch {
        "opener" => ko ? "선행" : "OPEN",
        "core" => ko ? "핵심" : "CORE",
        "finisher" => ko ? "마무리" : "KILL",
        "defend" => ko ? "방어" : "BLOCK",
        "hold" => ko ? "보류" : "HOLD",
        _ => ko ? "선택" : "OPT"
    };

    private static Color RoleColor(string role, bool playable) {
        if (!playable) return HudStyle.Muted;
        return role switch {
            "opener" => HudStyle.Skill.Lightened(.22f),
            "core" => HudStyle.Gold.Lightened(.12f),
            "finisher" => HudStyle.Gold.Lightened(.24f),
            "defend" => HudStyle.Block.Lightened(.18f),
            "hold" => HudStyle.Muted,
            _ => HudStyle.Ink
        };
    }

    public void SyncAdvice(
        string hero, string badgeText, string note,
        HudBriefing? briefing, HudLiveTactics? tactics,
        HudStep[] steps, int nextIdx, HudCombatOutcome? outcome,
        bool isLocalLethal, string? altButtonText, string? safetyWarning,
        long incoming, bool hasAttacks, long block, string? choice, bool strategyPending, bool ko) {
        bool hasBriefing = briefing != null;
        bool hasLiveLethal = tactics?.LethalFound == true || isLocalLethal;
        int nextCardStyle = hasLiveLethal ? 2 : (hasBriefing || choice != null) ? 1 : 0;
        if (appliedAdviceCardStyle != nextCardStyle) {
            appliedAdviceCardStyle = nextCardStyle;
            adviceCard.AddThemeStyleboxOverride("panel",
                nextCardStyle == 2 ? AdviceCardLethal : nextCardStyle == 1 ? AdviceCardActive : AdviceCardIdle);
        }

        adviceTitleIcon.Visible = hasLiveLethal;
        HudStyle.SetText(adviceTitle, hero);
        adviceTitle.AddThemeColorOverride("font_color", hasLiveLethal ? HudStyle.Gold.Lightened(.2f) : hasBriefing ? HudStyle.Gold.Lightened(.12f) : HudStyle.Ink);
        stepBadge.Visible = badgeText.Length > 0;
        if (stepBadge.Visible) HudStyle.SetText(stepBadge, badgeText);
        strategyRow.Visible = strategyPending;
        if (strategyPending) HudStyle.SetText(strategyLabel, ko ? "전투 전략 수립 중…" : "Planning strategy…");

        incomingWrap.Visible = hasAttacks || briefing?.NeedsReassessment == true;
        if (incomingWrap.Visible) {
            var atkTex = HudIcons.Intent(MegaCrit.Sts2.Core.MonsterMoves.Intents.IntentType.Attack, (int)Math.Clamp(incoming, 0, 999));
            if (incomingIcon.Texture != atkTex) incomingIcon.Texture = atkTex;
            HudStyle.SetText(incomingLabel, (ko ? "예고 " : "In ") + incoming);
            incomingLabel.AddThemeColorOverride("font_color", incoming > block ? HudStyle.Danger : HudStyle.Positive);
        }
        blockWrap.Visible = block > 0 || incomingWrap.Visible;
        HudStyle.SetText(blockLabel, (ko ? "방어 " : "Blk ") + block);
        blockLabel.AddThemeColorOverride("font_color", block > 0 ? HudStyle.Block : HudStyle.Muted);
        bool showMinTaken = hasAttacks && tactics != null && tactics.UnblockedIncoming > 0 && tactics.MinDamageTaken < tactics.UnblockedIncoming;
        minTakenLabel.Visible = showMinTaken;
        if (showMinTaken) {
            string approx = tactics!.Estimated ? "≈" : "";
            HudStyle.SetText(minTakenLabel, (ko ? "최소피격 " : "Min ") + approx + tactics.MinDamageTaken);
            minTakenLabel.AddThemeColorOverride("font_color", tactics.MinDamageTaken == 0 ? HudStyle.Positive : HudStyle.Gold);
        }
        vitalsRow.Visible = incomingWrap.Visible || block > 0;

        // Layer 1 Multiplayer Ally Status
        bool showAllies = tactics != null && tactics.AlliesTotal > 0;
        allyStatusRow.Visible = showAllies;
        if (showAllies) {
            if (tactics!.AlliesActing > 0) {
                allyStatusIcon.Texture = HudIcons.CoopCrest;
                HudStyle.SetText(allyStatusLabel, ko
                    ? $"아군 {tactics.AlliesActing}/{tactics.AlliesTotal} 행동 중"
                    : $"Allies acting: {tactics.AlliesActing}/{tactics.AlliesTotal}");
                allyStatusLabel.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.18f));
            } else {
                allyStatusIcon.Texture = HudIcons.CheckMark;
                HudStyle.SetText(allyStatusLabel, ko ? "아군 전원 턴 완료" : "All allies ready");
                allyStatusLabel.AddThemeColorOverride("font_color", HudStyle.Positive);
            }
        }

        // Layer 1 0ms Lethal Banner (coexists with AI briefing without blocking it)
        var lethalSteps = tactics?.LethalSteps ?? Array.Empty<HudStep>();
        lethalRow.Visible = tactics?.LethalFound == true && lethalSteps.Length > 0 && !isLocalLethal;
        if (lethalRow.Visible) {
            string chain = string.Join(" → ", lethalSteps.Select(s => s.Label));
            HudStyle.SetText(lethalBanner, (ko ? "킬각: " : "Lethal: ") + chain);
        }

        // Layer 2 Priority Target Banner
        bool hasTarget = hasBriefing && !string.IsNullOrWhiteSpace(briefing!.PriorityTargetName);
        targetRow.Visible = hasTarget;
        if (hasTarget) {
            string tLine = string.IsNullOrWhiteSpace(briefing!.TargetReason)
                ? $"{(ko ? "우선 목표: " : "Focus: ")}{briefing.PriorityTargetName}"
                : $"{briefing.PriorityTargetName} — {briefing.TargetReason}";
            HudStyle.SetText(targetBanner, tLine);
        }

        // Populate interactive list: Layer 2 CardGuides (resilient) OR sequential steps.
        // Only show outcomeRow when the sequential steps it projects are actually what is shown.
        var guides = briefing?.CardGuides ?? Array.Empty<HudCardGuide>();
        if (choice != null && guides.Length > 5)
            guides = guides.OrderByDescending(g => g.Key == choice).ToArray();
        bool showGuides = hasBriefing && guides.Length > 0 && (choice == null || guides.Any(g => g.Key == choice));

        outcomeRow.Visible = outcome != null && steps.Length > 0 && !showGuides;
        if (outcomeRow.Visible && outcome != null) {
            string approx = outcome.Estimated ? "≈" : "";
            HudStyle.SetText(outcomeBlockLabel, approx + (ko ? "예상 방어 " : "Est. Block ") + outcome.ExpectedBlock);
            outcomeBlockLabel.AddThemeColorOverride("font_color", outcome.ExpectedBlock > 0 ? HudStyle.Block : HudStyle.Muted);

            HudStyle.SetText(outcomeTakenLabel, approx + (ko ? "HP 손실 " : "HP loss ") + outcome.ExpectedDamageTaken);
            outcomeTakenLabel.AddThemeColorOverride("font_color", outcome.ExpectedDamageTaken == 0 ? HudStyle.Positive : HudStyle.Danger);

            outcomeKillsLabel.Visible = outcome.ExpectedKills > 0;
            if (outcomeKillsLabel.Visible) {
                HudStyle.SetText(outcomeKillsLabel, approx + (ko ? "처치 " : "Kills ") + outcome.ExpectedKills);
                outcomeKillsLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
            }
        }

        int rowCount = showGuides ? Math.Min(guides.Length, 5) : steps.Length;
        planSteps.Visible = rowCount > 0;
        if (HoveredStepIndex is int hi && hi >= rowCount) {
            HoveredStepIndex = null;
            HoveredCardKey = null;
            HoveredTargetId = null;
        }
        while (stepPool.Count < rowCount) {
            var row = new StepRow(InfoTooltip, () => dockBounds.End.X, (idx, key, target) => {
                HoveredStepIndex = idx;
                HoveredCardKey = key;
                HoveredTargetId = target;
            });
            row.Text.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 1));
            planSteps.AddChild(row.Box);
            stepPool.Add(row);
        }
        for (int i = 0; i < stepPool.Count; i++) {
            var row = stepPool[i];
            row.Box.Visible = i < rowCount;
            if (!row.Box.Visible) {
                row.CardKey = ""; row.TargetId = ""; row.TipTitle = ""; row.TipBody = "";
                continue;
            }
            row.Index = i;
            if (showGuides) {
                var g = guides[i];
                row.CardKey = g.Key;
                row.TargetId = g.Target;
                string tag = RoleTag(g.Role, ko);
                string targetPart = string.IsNullOrEmpty(g.TargetLabel) ? "" : $" → {g.TargetLabel}";
                row.TipTitle = $"[{tag}] {g.Label}{targetPart}";
                row.TipBody = g.Note ?? "";
                bool topPick = g.Key == choice && g.Playable;
                row.Marker.Visible = topPick;
                if (topPick) row.Marker.Texture = HudIcons.ChevronRight;
                HudStyle.SetText(row.Text, $"[{tag}] {g.Label}{targetPart}");
                row.Text.AddThemeFontOverride("font", topPick ? HudStyle.Bold : HudStyle.Regular);
                row.Text.AddThemeColorOverride("font_color", RoleColor(g.Role, g.Playable));
            } else {
                var step = steps[i];
                row.CardKey = step.Key;
                row.TargetId = step.Target;
                row.TipTitle = $"{i + 1}. {step.Label}";
                row.TipBody = step.Why ?? "";
                row.Marker.Visible = i <= nextIdx;
                if (i < nextIdx) row.Marker.Texture = HudIcons.CheckMark;
                else if (i == nextIdx) row.Marker.Texture = HudIcons.ChevronRight;
                // A verified kill line shows why each step is there (e.g. "applies Vulnerable", "12 to Jaw").
                string reason = isLocalLethal && !string.IsNullOrWhiteSpace(step.Why) ? $"  · {step.Why}" : "";
                HudStyle.SetText(row.Text, $"{i + 1}. {step.Label}{reason}");
                row.Text.AddThemeFontOverride("font", i == nextIdx ? HudStyle.Bold : HudStyle.Regular);
                row.Text.AddThemeColorOverride("font_color", i < nextIdx ? HudStyle.Muted : i == nextIdx ? HudStyle.Gold : HudStyle.Ink);
            }
        }

        // Layer 2 Co-op Note (multiplayer only) and the cards the simulation left out, folded under one toggle.
        coopRow.Visible = hasBriefing && !string.IsNullOrWhiteSpace(briefing!.CoopNote);
        if (coopRow.Visible) HudStyle.SetText(coopBanner, (ko ? "협동 · " : "Co-op · ") + briefing!.CoopNote);
        var excluded = tactics?.ExcludedCards ?? Array.Empty<string>();
        excludedLabel.Visible = excluded.Length > 0;
        if (excludedLabel.Visible)
            HudStyle.SetText(excludedLabel, (ko ? "계산 제외: " : "Not simulated: ") + string.Join(", ", excluded));
        extrasCount = (coopRow.Visible ? 1 : 0) + (excludedLabel.Visible ? 1 : 0);
        extrasKo = ko;
        extrasToggle.Visible = extrasCount > 0;
        extrasBox.Visible = extrasCount > 0 && savedExtrasOpen;
        UpdateExtrasToggle(extrasCount, ko);

        // Layer 1 Safety Warning (always visible when risky & no lethal!)
        safetyRow.Visible = !string.IsNullOrWhiteSpace(safetyWarning) && !lethalRow.Visible;
        if (safetyRow.Visible) HudStyle.SetText(safetyBanner, safetyWarning!);

        adviceSummary.Visible = note.Length > 0;
        HudStyle.SetText(adviceSummary, note);

        // Layer 2 Stale / Draw Hint (never wipes the briefing)
        staleRow.Visible = hasBriefing && !string.IsNullOrWhiteSpace(briefing!.StaleHint);
        if (staleRow.Visible) HudStyle.SetText(staleBanner, briefing!.StaleHint!);

        altToggle.Visible = !hasBriefing && !string.IsNullOrWhiteSpace(altButtonText);
        if (altToggle.Visible) altToggle.Text = altButtonText!;
    }

    private int extrasCount;
    private bool extrasKo;

    private void UpdateExtrasToggle(int count, bool ko) {
        HudIcons.SetButtonIcon(extrasToggle, savedExtrasOpen ? HudIcons.ChevronDown : HudIcons.ChevronRight, 11);
        extrasToggle.Text = (ko ? "참고" : "Notes") + (count > 0 ? $" ({count})" : "");
    }

    public void SyncHoverWhatIf(string? text) {
        bool show = !string.IsNullOrWhiteSpace(text);
        hoverWhatIfRow.Visible = show;
        if (show) HudStyle.SetText(hoverWhatIfBanner, text!);
    }

    public void SyncFocusRow(string activeFocus, bool showCoop, bool enabled, bool ko) {
        focusRow.Visible = enabled;
        if (!enabled) return;
        foreach (var (code, btn) in focusButtons) {
            btn.Visible = code != "coop" || showCoop;
            btn.Text = code switch {
                "defensive" => ko ? "방어" : "Safe",
                "aggressive" => ko ? "공세" : "Kill",
                "coop" => ko ? "협동" : "Co-op",
                _ => ko ? "균형" : "Bal"
            };
            bool active = string.Equals(activeFocus, code, StringComparison.OrdinalIgnoreCase);
            btn.AddThemeStyleboxOverride("normal", active ? FocusActive : FocusNormal);
            btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);
        }
    }

    public void SyncAutoModeButton(string mode, bool visible, bool ko) {
        autoModeBtn.Visible = visible;
        if (!visible) return;
        bool automatic = mode is "always" or "danger";
        autoModeBtn.Text = mode switch {
            "always" => ko ? "자동" : "Auto",
            "danger" => ko ? "위험" : "Danger",
            "off" => ko ? "AI 끔" : "AI off",
            _ => ko ? "수동" : "Manual"
        };
        Texture2D? modeIcon = mode switch {
            "always" or "danger" => HudIcons.AutoSync,
            "off" => null,
            _ => HudIcons.ManualHand
        };
        HudIcons.SetButtonIcon(autoModeBtn, modeIcon, 13);
        autoModeBtn.TooltipText = ko ? "클릭해서 자동/수동 전환" : "Click to toggle auto/manual briefings";
        autoModeBtn.AddThemeStyleboxOverride("normal", automatic ? FocusActive : FocusNormal);
        autoModeBtn.AddThemeColorOverride("font_color", automatic ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);
    }

    public void SyncDrawPile(CardPile pile, bool ko, string? characterId = null) => drawTracker.Sync(pile, ko, characterId);

    public void SyncDiscardPile(CardPile pile, bool ko, string? characterId = null) => discardTracker.Sync(pile, ko, characterId);

    public void SyncShortcutTooltip(bool ko, bool waiting, bool hasBriefing, bool hasAlt, string model) {
        string mods = OperatingSystem.IsMacOS() ? "⌥⇧ " : "Alt+Shift ";
        string primary = waiting
            ? (ko ? "R 취소" : "R Cancel")
            : hasBriefing ? (ko ? "R 재분석" : "R Re-analyze")
            : (ko ? "R 브리핑" : "R Briefing");
        string alt = hasAlt ? (ko ? " · T 대안" : " · T Alt") : "";
        string keys = mods + primary + alt + (ko ? " · 1-4 성향 · G 숨김" : " · 1-4 Focus · G Hide");
        Guide.TooltipText = model.Length > 0 ? model + "\n" + keys : keys;
        DetailsBtn.TooltipText = mods + (ko ? "D 상세 근거 열기/닫기" : "D Toggle details");
    }

    public void ShowDetails(string? id, string caption, string body, bool ko, List<HudStat> rows) {
        drawer.Visible = id != null;
        if (id != drawerPage) drawerScroll.ScrollVertical = 0;
        drawerPage = id;
        HudStyle.SetText(drawerHeading, caption);
        HudStyle.SetText(drawerText, body);
        drawerText.Visible = body.Length > 0;
        drawerEvidence.Set(rows);
        drawerClose.Text = ko ? "닫기" : "Close";
    }

    public bool NextPage() {
        var bar = drawerScroll.GetVScrollBar();
        if (!drawer.Visible || bar.Value + bar.Page >= bar.MaxValue - 1) return false;
        drawerScroll.ScrollVertical += Math.Max(1, (int)bar.Page - fontSize * 2);
        return true;
    }

    public void Place() {
        var size = Root.GetViewportRect().Size;
        Root.Size = size;
        float topY = MeasureTopBarBottom(size) + 6f;
        const float leftMargin = 10f, bottomMargin = 10f, rightMargin = 10f, gap = 10f;

        float width = Math.Min(Math.Clamp(size.X * 0.19f + (fontSize - 14) * 5f, 244f, 324f), size.X * 0.28f);

        // 1. Place top cluster (Relics + Advice card) anchored cleanly under NTopBar
        if (relicScroll.Visible) {
            relicGrid.CustomMinimumSize = new Vector2(width, 0);
            float relicContent = relicGrid.GetCombinedMinimumSize().Y;
            relicScroll.CustomMinimumSize = new Vector2(width, Math.Min(relicContent + 2f, 110f));
        }
        topCluster.Position = new Vector2(leftMargin, topY);
        topCluster.Size = new Vector2(width, 0);
        float topHeight = topCluster.GetCombinedMinimumSize().Y;
        topCluster.Size = new Vector2(width, topHeight);

        // Soft edge scrim stops cleanly above the relocated native Energy Orb (and shrinks when draw pile is collapsed)
        scrim.Position = new Vector2(0, topY - 4f);
        float fullScrimH = Math.Max(100f, size.Y - topY - bottomMargin - energySlot.CustomMinimumSize.Y - 4f);
        float scrimH = drawTracker.Collapsed ? Math.Min(fullScrimH, Math.Max(100f, topHeight + 18f)) : fullScrimH;
        scrim.Size = new Vector2(width + leftMargin + 36f, scrimH);

        // 2. Place bottom-left cluster (Draw Pile 1-row tracker + transparent slot for native Energy Orb)
        float availableMid = Math.Max(80f, (size.Y - bottomMargin) - (topY + topHeight) - 16f);
        float headerAndSlot = drawTracker.HeaderRow.GetCombinedMinimumSize().Y + energySlot.CustomMinimumSize.Y + 18f;
        float maxDrawScroll = Math.Max(56f, availableMid - headerAndSlot);
        drawTracker.LayoutScroll(width, maxDrawScroll);

        bottomCluster.Size = new Vector2(width, 0);
        float bottomHeight = bottomCluster.GetCombinedMinimumSize().Y;
        bottomCluster.Size = new Vector2(width, bottomHeight);
        bottomCluster.Position = new Vector2(leftMargin, Math.Max(topY + topHeight + 10f, size.Y - bottomMargin - bottomHeight));

        float slotHeight = energySlot.CustomMinimumSize.Y;
        EnergySlotRect = new Rect2(leftMargin, size.Y - bottomMargin - slotHeight, width, slotHeight);
        dockBounds = new Rect2(leftMargin, topY, width, size.Y - topY - bottomMargin);

        // 3. Top-center compact multiplayer strip (+ on-demand detail popover)
        float rightWidth = Math.Min(Math.Clamp(size.X * 0.195f + (fontSize - 14) * 5f, 256f, 336f), Math.Max(width + 18f, 260f));
        float rightX = size.X - rightMargin - rightWidth;
        float centerLeft = leftMargin + width + 14f;
        float centerRight = rightX - 14f;
        PartyBar.Place(topY, centerLeft, centerRight, size.Y - bottomMargin);

        // 4. Right column split:
        //    - Top-right: Enemy Intent & Buff/Debuff Intel Panel (fills previously empty top-right space!)
        //    - Bottom-right: Discard Pile tracker anchored cleanly above End Turn / Exhaust controls
        float rightTopY = topY;
        float rightBottomY = MeasureRightBottomLimit(size, rightX, size.X);
        float rightAvailable = Math.Max(120f, rightBottomY - rightTopY);
        float discardHeaderH = discardTracker.HeaderRow.GetCombinedMinimumSize().Y + 10f;

        float intelReserve = EnemyIntel.Visible
            ? (EnemyIntel.Collapsed ? 32f : Math.Clamp(rightAvailable * (discardTracker.Collapsed ? 0.90f : 0.56f), 110f, rightAvailable - discardHeaderH - 12f))
            : 0f;
        float intelH = EnemyIntel.Visible ? EnemyIntel.Layout(rightX, rightTopY, rightWidth, Math.Max(32f, intelReserve)) : 0f;

        float discardTopLimit = EnemyIntel.Visible ? rightTopY + intelH + 10f : rightTopY;
        float discardAvailable = Math.Max(48f, rightBottomY - discardTopLimit);
        float maxDiscardScroll = Math.Max(36f, discardAvailable - discardHeaderH);
        discardTracker.LayoutScroll(rightWidth, maxDiscardScroll);

        discardCluster.Size = new Vector2(rightWidth, 0);
        float discardHeight = discardCluster.GetCombinedMinimumSize().Y;
        discardCluster.Size = new Vector2(rightWidth, discardHeight);
        float discardY = Math.Max(discardTopLimit, rightBottomY - discardHeight);
        discardCluster.Position = new Vector2(rightX, discardY);

        float rightScrimW = rightWidth + rightMargin + 34f;
        float rightScrimTop = EnemyIntel.Visible ? Math.Max(topY - 4f, rightTopY - 4f) : Math.Max(topY - 4f, discardY - 8f);
        float rightScrimBottom = Math.Min(rightBottomY + 8f, discardY + discardHeight + 8f);
        rightScrim.Position = new Vector2(size.X - rightScrimW, rightScrimTop);
        rightScrim.Size = new Vector2(rightScrimW, Math.Max(32f, rightScrimBottom - rightScrimTop));

        // 5. Details drawer when opened (placed cleanly below top-center party bar when present)
        if (drawer.Visible) {
            float drawerTopY = PartyBar.Visible && PartyBar.Rect.Size.Y > 0f ? PartyBar.Rect.End.Y + 8f : topY;
            float dw = Math.Min(420f, Math.Max(220f, rightX - (leftMargin + width) - gap * 2f));
            float dh = Math.Min(420f, Math.Max(160f, (size.Y - drawerTopY - bottomMargin) * 0.68f));
            drawer.Size = new Vector2(dw, dh);
            drawer.Position = new Vector2(leftMargin + width + gap, drawerTopY);
        }
        HoverPreview.RefreshPosition();
        InfoTooltip.RefreshPosition();
    }

    private float MeasureTopBarBottom(Vector2 viewport) {
        try {
            if (NRun.Instance?.GlobalUi?.TopBar is { } bar && GodotObject.IsInstanceValid(bar) && bar.IsVisibleInTree()) {
                var rect = bar.GetGlobalRect();
                if (rect.Size.Y > 16f && rect.End.Y < viewport.Y * 0.25f) return rect.End.Y;
            }
        } catch (Exception) { }
        return viewport.Y * 0.068f;
    }

    private float MeasureRightBottomLimit(Vector2 viewport, float colLeft, float colRight) {
        if (Math.Abs(viewport.Y - cachedViewportY) > 2f) {
            cachedViewportY = viewport.Y;
            cachedEndTurnTop = 0f;
        }
        float defaultEndTurnTop = viewport.Y * 0.76f;
        float limit = viewport.Y - 10f;
        try {
            if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui)) {
                if (ui.EndTurnButton is { } end && GodotObject.IsInstanceValid(end) && end.IsInsideTree() && end.IsVisibleInTree()) {
                    var rect = end.GetGlobalRect();
                    // Track the highest resting onscreen position so enemy-turn fly-out tweens never cause vertical bounce.
                    if (rect.Size.Y > 16f && rect.Position.Y > viewport.Y * 0.45f && rect.End.Y <= viewport.Y + 4f && rect.End.X > colLeft) {
                        cachedEndTurnTop = cachedEndTurnTop <= 0f ? rect.Position.Y : Math.Min(cachedEndTurnTop, rect.Position.Y);
                    }
                }
                float endTurnTop = cachedEndTurnTop > 0f ? Math.Min(cachedEndTurnTop, defaultEndTurnTop) : defaultEndTurnTop;
                // Reserve room above EndTurnButton for its HudMarks halo + step circle.
                limit = Math.Min(limit, endTurnTop - 42f);

                if (ui.ExhaustPile is { } exhaust && GodotObject.IsInstanceValid(exhaust) && exhaust.IsInsideTree() && exhaust.IsVisibleInTree()
                    && exhaust.Modulate.A > 0.05f) {
                    var rect = exhaust.GetGlobalRect();
                    if (rect.Size.X > 8f && rect.Size.Y > 8f && rect.End.X > colLeft && rect.Position.X < colRight
                        && rect.Position.Y > viewport.Y * 0.35f && rect.Position.Y < viewport.Y) {
                        limit = Math.Min(limit, rect.Position.Y - 12f);
                    }
                }
            } else {
                limit = Math.Min(limit, defaultEndTurnTop - 42f);
            }
        } catch (Exception) {
            limit = Math.Min(limit, defaultEndTurnTop - 42f);
        }
        return limit;
    }

    private static int GroupIndex(CardType type) => type switch {
        CardType.Power => 0,
        CardType.Attack => 1,
        CardType.Skill => 2,
        CardType.Curse or CardType.Status => 3,
        _ => 4
    };

    private static Color GroupColor(int index) => index switch {
        0 => HudStyle.Power,
        1 => HudStyle.Attack,
        2 => HudStyle.Skill,
        3 => HudStyle.Curse,
        _ => HudStyle.Muted
    };

    private static string GroupLabel(int index, bool ko) => index switch {
        0 => ko ? "파워" : "Power",
        1 => ko ? "공격" : "Attack",
        2 => ko ? "스킬" : "Skill",
        3 => ko ? "저주·상태" : "Curse / Status",
        _ => ko ? "퀘스트·기타" : "Quest / Other"
    };

    public void Dispose() {
        HoverPreview.Dispose();
        InfoTooltip.Dispose();
        PartyBar.Dispose();
        EnemyIntel.Dispose();
        if (GodotObject.IsInstanceValid(Root)) { Root.Hide(); Root.QueueFree(); }
    }
}
