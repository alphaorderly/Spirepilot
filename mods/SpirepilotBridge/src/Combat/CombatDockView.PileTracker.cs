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

internal sealed partial class CombatDockView {
    private sealed class PileGroup {
        public readonly VBoxContainer Root = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly Label Header = HudStyle.OutlinedLabel(true, 2);
        public readonly GridContainer List = new() { Columns = 2, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<CardRowView> Rows = new();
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
        private static readonly StyleBoxFlat BarStyle = HudStyle.Chip(new Color("#0f1b23e8"), HudStyle.StsRim, 5, 3, 6, 1);
        private static readonly StyleBoxFlat ToggleNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 5, 1, 4, 1);
        private static readonly StyleBoxFlat ToggleHover = HudStyle.Chip(new Color("#213844ee"), HudStyle.Gold, 5, 1, 4, 1);
        private static readonly StyleBoxFlat TogglePressed = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 5, 1, 4, 1);
        private static readonly StyleBoxFlat TabActive = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 7, 2, 5, 1);
        private static readonly StyleBoxFlat TabInactive = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsBorder, 7, 2, 5, 1);
        private static readonly StyleBoxFlat TabHover = HudStyle.Chip(new Color("#213844ee"), HudStyle.Gold.Darkened(.15f), 7, 2, 5, 1);

        public readonly PanelContainer HeaderBar = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly HBoxContainer HeaderRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Button ToggleBtn = new() {
            CustomMinimumSize = new Vector2(24, 22),
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            FocusMode = Control.FocusModeEnum.None,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public readonly Button TitleBtn = new() {
            Flat = true,
            Alignment = HorizontalAlignment.Left,
            FocusMode = Control.FocusModeEnum.None,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public readonly Button SecondaryTabBtn = new() {
            Visible = false,
            Alignment = HorizontalAlignment.Center,
            FocusMode = Control.FocusModeEnum.None,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public readonly Label Breakdown = HudStyle.OutlinedLabel(false, 2);
        public readonly Button? DeckBtn;
        public readonly ScrollContainer Scroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
        public readonly VBoxContainer List = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label Empty = HudStyle.OutlinedLabel(false, 2);
        public readonly PileGroup[] Groups = new PileGroup[5];

        private readonly CardHoverPreview hoverPreview;
        private readonly PileType primaryPileType;
        private readonly PileType? secondaryPileType;
        private readonly CardHoverPreview.Placement previewPlacement;
        private readonly Action<bool> onCollapseChanged;
        private readonly Action onLayoutChanged;
        private CardPile? latestPrimaryPile;
        private CardPile? latestSecondaryPile;
        private int fontSize = 14;
        private bool lastKo;
        private string? lastCharacterId;
        private bool showingSecondary;
        private bool appliedTabbedMode;

        public bool Collapsed { get; private set; }

        public PileTracker(
            CardHoverPreview preview,
            PileType primaryType,
            CardHoverPreview.Placement placement,
            bool initiallyCollapsed,
            Action<bool> onToggle,
            Action onLayout,
            PileType? secondaryType = null,
            Action? onDeckClick = null) {
            hoverPreview = preview;
            primaryPileType = primaryType;
            secondaryPileType = secondaryType;
            previewPlacement = placement;
            Collapsed = initiallyCollapsed;
            onCollapseChanged = onToggle;
            onLayoutChanged = onLayout;

            HeaderBar.AddThemeStyleboxOverride("panel", BarStyle);
            HeaderRow.AddThemeConstantOverride("separation", 4);
            HeaderBar.AddChild(HeaderRow);

            ToggleBtn.AddThemeStyleboxOverride("normal", ToggleNormal);
            ToggleBtn.AddThemeStyleboxOverride("hover", ToggleHover);
            ToggleBtn.AddThemeStyleboxOverride("pressed", TogglePressed);
            ToggleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            ToggleBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            ToggleBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
            ToggleBtn.Pressed += ToggleCollapse;

            TitleBtn.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            TitleBtn.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            TitleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            TitleBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            TitleBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
            TitleBtn.AddThemeConstantOverride("outline_size", 3);
            TitleBtn.Pressed += OnPrimaryClicked;

            SecondaryTabBtn.SizeFlagsHorizontal = Control.SizeFlags.ShrinkBegin;
            SecondaryTabBtn.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            SecondaryTabBtn.AddThemeStyleboxOverride("hover", TabHover);
            SecondaryTabBtn.AddThemeStyleboxOverride("pressed", TabActive);
            SecondaryTabBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.12f));
            SecondaryTabBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold.Lightened(.15f));
            SecondaryTabBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
            SecondaryTabBtn.AddThemeConstantOverride("outline_size", 2);
            SecondaryTabBtn.Pressed += OnSecondaryClicked;

            Breakdown.AddThemeColorOverride("font_color", HudStyle.Muted);
            Breakdown.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Breakdown.HorizontalAlignment = HorizontalAlignment.Right;
            Breakdown.ClipText = true;
            Breakdown.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;

            HeaderRow.AddChild(ToggleBtn);
            HeaderRow.AddChild(TitleBtn);
            HeaderRow.AddChild(SecondaryTabBtn);
            HeaderRow.AddChild(Breakdown);
            if (onDeckClick != null) {
                DeckBtn = new Button {
                    Visible = true,
                    SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
                    FocusMode = Control.FocusModeEnum.None,
                    MouseDefaultCursorShape = Control.CursorShape.PointingHand
                };
                DeckBtn.AddThemeStyleboxOverride("normal", ToggleNormal);
                DeckBtn.AddThemeStyleboxOverride("hover", ToggleHover);
                DeckBtn.AddThemeStyleboxOverride("pressed", TogglePressed);
                DeckBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
                DeckBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
                DeckBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
                HudIcons.SetButtonIcon(DeckBtn, HudIcons.DeckIcon, 14);
                DeckBtn.Pressed += onDeckClick;
                HeaderRow.AddChild(DeckBtn);
            }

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

        private void OnPrimaryClicked() {
            if (showingSecondary) {
                showingSecondary = false;
                if (Collapsed) {
                    Collapsed = false;
                    Scroll.Visible = true;
                    onCollapseChanged(Collapsed);
                }
                hoverPreview.Hide();
                RenderActivePile();
                onLayoutChanged();
                return;
            }
            OpenNativePile(latestPrimaryPile);
        }

        private void OnSecondaryClicked() {
            if (secondaryPileType == null || latestSecondaryPile == null || latestSecondaryPile.Cards.Count == 0) return;
            if (!showingSecondary) {
                showingSecondary = true;
                if (Collapsed) {
                    Collapsed = false;
                    Scroll.Visible = true;
                    onCollapseChanged(Collapsed);
                }
                hoverPreview.Hide();
                RenderActivePile();
                onLayoutChanged();
                return;
            }
            OpenNativePile(latestSecondaryPile);
        }

        private void ToggleCollapse() {
            Collapsed = !Collapsed;
            Scroll.Visible = !Collapsed;
            if (Collapsed) hoverPreview.Hide();
            UpdateToggleVisual(lastKo);
            onCollapseChanged(Collapsed);
        }

        private void UpdateToggleVisual(bool ko) {
            var activeType = showingSecondary && secondaryPileType is PileType st ? st : primaryPileType;
            ToggleBtn.Text = "";
            HudIcons.SetButtonIcon(ToggleBtn, Collapsed ? HudIcons.ChevronUp : HudIcons.ChevronDown, 12);
            ToggleBtn.TooltipText = activeType switch {
                PileType.Exhaust => Collapsed ? (ko ? "소멸 카드 펼치기" : "Expand exhaust pile") : (ko ? "소멸 카드 접기" : "Collapse exhaust pile"),
                PileType.Discard => Collapsed ? (ko ? "버린 카드 펼치기" : "Expand discard pile") : (ko ? "버린 카드 접기" : "Collapse discard pile"),
                _ => Collapsed ? (ko ? "뽑을 카드 펼치기" : "Expand draw pile") : (ko ? "뽑을 카드 접기" : "Collapse draw pile")
            };
        }

        public void AttachTo(VBoxContainer parent) {
            // Card list grows upward above the fixed-Y bottom header/tab bar so switching tabs or
            // adding/removing cards never shifts the buttons under the cursor.
            parent.AddChild(Scroll);
            parent.AddChild(HeaderBar);
        }

        public void SetFontSize(int size) {
            fontSize = size;
            ToggleBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
            int tabFont = appliedTabbedMode ? Math.Max(11, size - 1) : size;
            TitleBtn.AddThemeFontSizeOverride("font_size", tabFont);
            SecondaryTabBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
            Breakdown.AddThemeFontSizeOverride("font_size", Math.Max(10, size - 2));
            DeckBtn?.AddThemeFontSizeOverride("font_size", Math.Max(10, size - 2));
            Empty.AddThemeFontSizeOverride("font_size", size);
            foreach (var g in Groups) {
                g.Header.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 1));
                foreach (var r in g.Rows) StyleRow(r);
            }
        }

        private void StyleRow(CardRowView row) {
            int text = Math.Max(11, fontSize - 2);
            row.Cost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            row.StarCost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            row.Title.AddThemeFontSizeOverride("font_size", text);
            row.Count.AddThemeFontSizeOverride("font_size", text);
        }

        public void Sync(CardPile pile, bool ko, string? characterId = null) => Sync(pile, null, ko, characterId);

        public void Sync(CardPile primaryPile, CardPile? secondaryPile, bool ko, string? characterId = null) {
            latestPrimaryPile = primaryPile;
            latestSecondaryPile = secondaryPile;
            lastKo = ko;
            lastCharacterId = characterId;
            if (secondaryPileType == null || secondaryPile == null || secondaryPile.Cards.Count == 0)
                showingSecondary = false;
            RenderActivePile();
        }

        private void ApplyHeaderStyle(bool tabbed) {
            appliedTabbedMode = tabbed;
            TitleBtn.Flat = !tabbed;
            TitleBtn.Alignment = tabbed ? HorizontalAlignment.Center : HorizontalAlignment.Left;
            TitleBtn.SizeFlagsHorizontal = tabbed ? Control.SizeFlags.ShrinkBegin : Control.SizeFlags.ExpandFill;
            SecondaryTabBtn.Visible = tabbed;
            Breakdown.SizeFlagsHorizontal = tabbed ? Control.SizeFlags.ExpandFill : Control.SizeFlags.ShrinkEnd;
            TitleBtn.AddThemeFontSizeOverride("font_size", tabbed ? Math.Max(11, fontSize - 1) : fontSize);

            if (tabbed) {
                bool primaryActive = !showingSecondary;
                TitleBtn.AddThemeStyleboxOverride("normal", primaryActive ? TabActive : TabInactive);
                TitleBtn.AddThemeStyleboxOverride("hover", TabHover);
                TitleBtn.AddThemeStyleboxOverride("pressed", TabActive);
                TitleBtn.AddThemeColorOverride("font_color", primaryActive ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);

                bool secActive = showingSecondary;
                SecondaryTabBtn.AddThemeStyleboxOverride("normal", secActive ? TabActive : TabInactive);
                SecondaryTabBtn.AddThemeColorOverride("font_color", secActive ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);
            } else {
                TitleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            }
        }

        private void RenderActivePile() {
            if (latestPrimaryPile == null) return;
            bool ko = lastKo;
            int primaryCount = latestPrimaryPile.Cards.Count;
            int secondaryCount = latestSecondaryPile?.Cards.Count ?? 0;
            bool tabbed = secondaryPileType != null && secondaryCount > 0;
            ApplyHeaderStyle(tabbed);
            UpdateToggleVisual(ko);

            bool isDiscard = primaryPileType == PileType.Discard;
            TitleBtn.Text = isDiscard
                ? (ko ? $"버린 카드 {primaryCount}" : $"Discard {primaryCount}")
                : (ko ? $"뽑을 카드 {primaryCount}" : $"Draw {primaryCount}");
            TitleBtn.TooltipText = tabbed && showingSecondary
                ? (ko ? "클릭하여 버린 카드 보기" : "Click to show discard pile")
                : isDiscard
                    ? (ko ? "클릭하여 버린 카드 전체 보기 (단축키 S)" : "Click to open discard pile (Hotkey S)")
                    : (ko ? "클릭하여 뽑을 카드 전체 보기 (단축키 A)" : "Click to open draw pile (Hotkey A)");

            if (tabbed) {
                SecondaryTabBtn.Text = ko ? $"소멸 {secondaryCount}" : $"Exhaust {secondaryCount}";
                SecondaryTabBtn.TooltipText = showingSecondary
                    ? (ko ? "클릭하여 소멸 카드 전체 보기 (단축키 X)" : "Click to open exhaust pile (Hotkey X)")
                    : (ko ? "클릭하여 소멸 카드 보기" : "Click to show exhaust pile");
            }
            if (DeckBtn is { Visible: true }) {
                string mods = OperatingSystem.IsMacOS() ? "⌥⇧V" : "Alt+Shift+V";
                DeckBtn.Text = ko ? "덱" : "Deck";
                DeckBtn.TooltipText = ko
                    ? $"내 덱·유물 상세 보기 ({mods})"
                    : $"Inspect my deck & relics ({mods})";
            }

            var activePile = showingSecondary && latestSecondaryPile != null ? latestSecondaryPile : latestPrimaryPile;
            var activeType = showingSecondary && secondaryPileType is PileType st ? st : primaryPileType;
            var cards = activePile.Cards;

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
                HudStyle.SetText(Empty, activeType switch {
                    PileType.Exhaust => ko ? "소멸 카드 없음" : "Exhaust pile empty",
                    PileType.Discard => ko ? "버린 카드 없음" : "Discard pile empty",
                    _ => ko ? "남은 카드 없음" : "Draw pile empty"
                });
            }

            var energyTex = HudIcons.Energy(lastCharacterId);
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
                    var row = new CardRowView(hoverPreview, activeType, previewPlacement, Scroll);
                    StyleRow(row);
                    group.List.AddChild(row.Box);
                    group.Rows.Add(row);
                }
                for (int i = 0; i < group.Rows.Count; i++) {
                    var row = group.Rows[i];
                    row.Box.Visible = i < entries.Length;
                    if (!row.Box.Visible) { row.Card = null; continue; }
                    var entry = entries[i];
                    row.Bind(entry.Sample, activeType, entry.Title, entry.Upgrade, entry.EnergyCost, entry.StarCost, entry.Count,
                        groupColor, HudStyle.Ink, energyTex, ko);
                }
            }
        }

        public void LayoutScroll(float width, float maxScrollHeight) {
            HeaderBar.CustomMinimumSize = new Vector2(width, 0);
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

        private static void OpenNativePile(CardPile? pile) {
            if (pile == null) return;
            try {
                NCardPileScreen.ShowScreen(pile, Array.Empty<string>());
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

}
