using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Entities.UI;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Cards;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Nodes.Screens.Capstones;
using MegaCrit.Sts2.Core.Nodes.Screens.PauseMenu;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpireVisorBridge;

internal sealed class DeckInspectorModal : IDisposable {
    private static readonly Color StsCream = HudStyle.StsCream;
    private static readonly Color ToolbarTabIdle = new("#cfdbe2");
    private static readonly Color ToolbarTabActive = HudStyle.Gold.Lightened(.24f);

    private sealed class DeckRatioBar : Control {
        private int atk, skl, pwr, oth;

        public DeckRatioBar() {
            CustomMinimumSize = new Vector2(140, 10);
            SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            MouseFilter = Control.MouseFilterEnum.Ignore;
            Draw += Paint;
        }

        public void SetCounts(int attack, int skill, int power, int other) {
            if (atk == attack && skl == skill && pwr == power && oth == other) return;
            atk = attack; skl = skill; pwr = power; oth = other;
            QueueRedraw();
        }

        private void Paint() {
            var s = Size;
            if (s.X < 10f || s.Y < 4f) return;
            var barRect = new Rect2(Vector2.Zero, s);
            if (HudIcons.Safe(HudIcons.HealthBarBg) is { } bgTex) {
                try { DrawTextureRect(bgTex, barRect, false, new Color(0.08f, 0.13f, 0.17f, 0.92f)); }
                catch (ObjectDisposedException) { DrawRect(barRect, new Color("#0c141ae0")); }
            } else {
                DrawRect(barRect, new Color("#0c141ae0"));
            }
            int total = atk + skl + pwr + oth;
            if (total <= 0) return;
            float x = 2f, w = s.X - 4f, h = s.Y - 4f;
            void Seg(int n, Color c) {
                if (n <= 0) return;
                float sw = w * (n / (float)total);
                DrawRect(new Rect2(x, 2f, Math.Max(2f, sw), h), c);
                x += sw;
            }
            Seg(pwr, HudStyle.Power);
            Seg(atk, HudStyle.Attack);
            Seg(skl, HudStyle.Skill);
            Seg(oth, HudStyle.Curse);
            if (HudIcons.Safe(HudSkins.OfficialHealthStroke) is { } strokeTex) {
                try { DrawTextureRect(strokeTex, barRect, false, new Color("#476878")); }
                catch (ObjectDisposedException) { DrawRect(barRect.Grow(-0.5f), HudStyle.StsRim.Darkened(.1f), false, 1f); }
            } else {
                DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), HudStyle.StsRim.Darkened(.1f), false, 1f);
            }
        }
    }

    private sealed class ModalPowerChip {
        public readonly PanelContainer Box = new() { MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            CustomMinimumSize = new Vector2(22, 22),
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Text = HudStyle.OutlinedLabel(true, 2);
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Iron;

        public ModalPowerChip(InfoHoverTooltip tooltip) {
            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 5);
            row.AddChild(Icon);
            Text.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            row.AddChild(Text);
            Box.AddChild(row);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private sealed class NativeCardTile {
        public readonly Control Box = new() { MouseFilter = Control.MouseFilterEnum.Stop, ClipContents = false };
        private readonly Control cardHost = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        private readonly PanelContainer fallback = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        private readonly TextureRect fallbackArt = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        private readonly Label fallbackTitle = HudStyle.OutlinedLabel(true, 2);
        private readonly Label fallbackCost = HudStyle.OutlinedLabel(true, 2);
        private readonly Label countBadge = HudStyle.OutlinedLabel(true, 3);
        private readonly Control hoverRim = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };

        private NCard? nativeCard;
        private bool nativeFailed;
        private float cardScale;
        public CardModel? Card;
        public PileType Pile;
        public bool Ko;

        public NativeCardTile(CardHoverPreview preview, CardHoverPreview.Placement placement, float scale, Control? edgeAnchor = null) {
            cardScale = scale;
            Vector2 slotSize = new(MathF.Round(300f * scale) + 4f, MathF.Round(422f * scale) + 4f);
            Box.CustomMinimumSize = slotSize;
            Box.Size = slotSize;
            Box.MouseDefaultCursorShape = Control.CursorShape.PointingHand;

            cardHost.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Box.AddChild(cardHost);

            fallback.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            var fCol = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            fCol.AddThemeConstantOverride("separation", 4);
            fallback.AddChild(fCol);
            fallbackArt.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
            fCol.AddChild(fallbackArt);
            fallbackTitle.HorizontalAlignment = HorizontalAlignment.Center;
            fallbackTitle.ClipText = true;
            fallbackTitle.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            fCol.AddChild(fallbackTitle);
            fallbackCost.Position = new Vector2(4, 4);
            fallbackCost.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Gold, 5, 1, 8, 1));
            fallback.AddChild(fallbackCost);
            Box.AddChild(fallback);

            hoverRim.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            hoverRim.Draw += () => {
                var r = new Rect2(Vector2.Zero, hoverRim.Size).Grow(2f);
                var gold = HudStyle.Gold.Lightened(.20f);
                float arm = Math.Min(20f, Math.Min(r.Size.X, r.Size.Y) * 0.16f);
                void Corner(Vector2 p, float dx, float dy) {
                    hoverRim.DrawLine(p, p + new Vector2(dx * arm, 0), gold, 2.5f, true);
                    hoverRim.DrawLine(p, p + new Vector2(0, dy * arm), gold, 2.5f, true);
                }
                Corner(r.Position, 1f, 1f);
                Corner(new Vector2(r.End.X, r.Position.Y), -1f, 1f);
                Corner(new Vector2(r.Position.X, r.End.Y), 1f, -1f);
                Corner(r.End, -1f, -1f);
            };
            Box.AddChild(hoverRim);

            countBadge.Visible = false;
            countBadge.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.TopRight);
            countBadge.GrowHorizontal = Control.GrowDirection.Begin;
            countBadge.Position = new Vector2(-2f, 2f);
            countBadge.AddThemeStyleboxOverride("normal", HudSkins.OctaChip(new Color("#3b2911f5"), 6, 1));
            countBadge.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.24f));
            countBadge.AddThemeFontSizeOverride("font_size", 12);
            Box.AddChild(countBadge);

            Box.MouseEntered += () => {
                hoverRim.Visible = true;
                hoverRim.QueueRedraw();
                // Compact cards (scale < 0.56) show an enlarged hover preview right next to the card for effortless reading.
                if ((fallback.Visible || cardScale < 0.56f) && Card != null)
                    preview.Show(Card, Pile, Box, placement, Ko, edgeAnchor);
            };
            Box.MouseExited += () => {
                hoverRim.Visible = false;
                if (Card != null) preview.Hide(Card);
            };
        }

        public void SetScale(float scale) {
            if (Math.Abs(cardScale - scale) < 0.005f) return;
            cardScale = scale;
            Vector2 slotSize = new(MathF.Round(300f * scale) + 4f, MathF.Round(422f * scale) + 4f);
            Box.CustomMinimumSize = slotSize;
            Box.Size = slotSize;
            countBadge.AddThemeFontSizeOverride("font_size", scale < 0.46f ? 11 : 12);
            PositionNativeCard();
        }

        public void Bind(CardModel card, PileType pile, int count, bool ko) {
            bool sameCard = ReferenceEquals(Card, card) && Pile == pile;
            Card = card;
            Pile = pile;
            Ko = ko;

            countBadge.Visible = count > 1;
            if (count > 1) HudStyle.SetText(countBadge, $"×{count}");

            if (!nativeFailed && TryBindNative(card, pile, sameCard)) {
                fallback.Visible = false;
                cardHost.Visible = true;
                return;
            }
            cardHost.Visible = false;
            fallback.Visible = true;
            fallback.AddThemeStyleboxOverride("panel", HandTileStyle(card.Type));
            Texture2D? art = null;
            try { art = card.Portrait; } catch (Exception) { }
            HudIcons.SetTexture(fallbackArt, art);
            HudStyle.SetText(fallbackTitle, card.Title);
            fallbackTitle.AddThemeColorOverride("font_color", card.CurrentUpgradeLevel > 0 ? HudStyle.Positive : StsCream);
            HudStyle.SetText(fallbackCost, CardHoverPreview.FormatCardCost(card));
        }

        private bool TryBindNative(CardModel card, PileType pile, bool sameCard) {
            try {
                if (nativeCard == null || !GodotObject.IsInstanceValid(nativeCard)) {
                    nativeCard = NCard.Create(card, ModelVisibility.Visible);
                    if (nativeCard == null) { nativeFailed = true; return false; }
                    cardHost.AddChild(nativeCard);
                    HudStyle.DisableMouseRecursive(nativeCard);
                    sameCard = false;
                } else if (!sameCard) {
                    nativeCard.Model = card;
                }
                if (!sameCard) {
                    nativeCard.UpdateVisuals(pile, CardPreviewMode.Normal);
                    HudStyle.DisableMouseRecursive(nativeCard);
                }
                PositionNativeCard();
                return true;
            } catch (Exception) {
                nativeFailed = true;
                if (nativeCard != null && GodotObject.IsInstanceValid(nativeCard)) nativeCard.QueueFree();
                nativeCard = null;
                return false;
            }
        }

        private void PositionNativeCard() {
            if (nativeCard == null || !GodotObject.IsInstanceValid(nativeCard)) return;
            nativeCard.Scale = new Vector2(cardScale, cardScale);
            nativeCard.Position = Box.CustomMinimumSize * 0.5f;
        }

        public void Dispose() {
            if (nativeCard != null && GodotObject.IsInstanceValid(nativeCard)) nativeCard.QueueFree();
            nativeCard = null;
        }
    }

    private sealed class ItemCell {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(48, 48), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Counter = HudStyle.OutlinedLabel(true, 3);
        public Color HaloColor = Colors.Transparent;
        public bool EmptySlot;
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Gold;

        public ItemCell(InfoHoverTooltip tooltip) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 8 || s.Y < 8) return;
                var rect = new Rect2(Vector2.Zero, s);
                Color tint = EmptySlot
                    ? new Color(0.72f, 0.78f, 0.84f, 0.72f)
                    : HaloColor.A > 0.01f
                        ? new Color(1.18f, 1.06f, 0.78f, 0.98f)
                        : new Color(1f, 1f, 1f, 0.94f);
                if (HudIcons.Safe(HudSkins.SlotSocketTex) is { } sock) {
                    try { Box.DrawTextureRect(sock, rect, false, tint); }
                    catch (ObjectDisposedException) { Box.DrawRect(rect, new Color("#101b22d8")); }
                } else {
                    Box.DrawRect(rect, EmptySlot ? new Color("#0b141a88") : new Color("#101b22d8"));
                    Color border = EmptySlot ? HudStyle.StsRim.Darkened(.45f) : HaloColor.A > 0.01f ? HaloColor : HudStyle.StsRim;
                    Box.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), border, false, HaloColor.A > 0.01f && !EmptySlot ? 2f : 1f);
                }
            };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Icon.OffsetLeft = 6; Icon.OffsetTop = 6; Icon.OffsetRight = -6; Icon.OffsetBottom = -6;
            Box.AddChild(Icon);

            Counter.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            Counter.GrowHorizontal = Control.GrowDirection.Begin;
            Counter.GrowVertical = Control.GrowDirection.Begin;
            Counter.HorizontalAlignment = HorizontalAlignment.Right;
            Counter.AddThemeFontSizeOverride("font_size", 12);
            Counter.AddThemeColorOverride("font_color", StsCream);
            Box.AddChild(Counter);

            Box.MouseEntered += () => {
                if (!EmptySlot && TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private enum DeckPileTab { Hand, Deck, Draw, Discard, Exhaust }
    private enum DeckSortMode { Type, Cost, Rarity, Alpha }
    private enum DeckViewMode { Cards, CompactGrid, DetailList }

    // Reusable section (either one Type group with color header + rule, or the headerless flat container for Cost/Rarity/Alpha).
    private sealed class CardSection : IDisposable {
        public readonly VBoxContainer Root = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly HBoxContainer HeaderRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly ColorRect AccentPip = new() { CustomMinimumSize = new Vector2(4, 15), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label HeaderLabel = HudStyle.OutlinedLabel(true, 2);
        public readonly ColorRect Rule = new() { CustomMinimumSize = new Vector2(20, 1), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly HFlowContainer CardGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly GridContainer CompactGrid = new() { Columns = 3, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly VBoxContainer DetailList = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly List<NativeCardTile> CardPool = new();
        public readonly List<CardRowView> CompactPool = new();
        public readonly List<CardDetailRowView> DetailPool = new();

        public CardSection(bool withHeader) {
            Root.AddThemeConstantOverride("separation", 6);
            if (withHeader) {
                HeaderRow.AddThemeConstantOverride("separation", 7);
                HeaderRow.AddChild(AccentPip);
                HeaderLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
                HeaderRow.AddChild(HeaderLabel);
                HeaderRow.AddChild(Rule);
                Root.AddChild(HeaderRow);
            } else {
                HeaderRow.Visible = false;
            }
            CardGrid.AddThemeConstantOverride("h_separation", 9);
            CardGrid.AddThemeConstantOverride("v_separation", 10);
            CompactGrid.AddThemeConstantOverride("h_separation", 7);
            CompactGrid.AddThemeConstantOverride("v_separation", 5);
            DetailList.AddThemeConstantOverride("separation", 5);
            Root.AddChild(CardGrid);
            Root.AddChild(CompactGrid);
            Root.AddChild(DetailList);
        }

        public void SetHeader(string text, Color color) {
            HudStyle.SetText(HeaderLabel, text);
            HeaderLabel.AddThemeColorOverride("font_color", color);
            AccentPip.Color = color;
            Rule.Color = new Color(color.R, color.G, color.B, 0.30f);
        }

        public void SetFontSize(int size) {
            int sub = Math.Max(11, size - 1);
            int micro = Math.Max(10, size - 2);
            HeaderLabel.AddThemeFontSizeOverride("font_size", size);
            foreach (var row in CompactPool) {
                row.Cost.AddThemeFontSizeOverride("font_size", micro);
                row.StarCost.AddThemeFontSizeOverride("font_size", micro);
                row.Title.AddThemeFontSizeOverride("font_size", sub);
                row.Count.AddThemeFontSizeOverride("font_size", sub);
            }
            foreach (var row in DetailPool) row.SetFontSize(size);
        }

        public void SetCardScale(float scale) {
            foreach (var tile in CardPool) tile.SetScale(scale);
        }

        public void Render(
            IReadOnlyList<DeckEntry> entries,
            PileType pileType,
            DeckViewMode viewMode,
            float cardScale,
            int fontSize,
            string characterId,
            bool ko,
            CardHoverPreview preview,
            Control edgeAnchor) {
            CardGrid.Visible = viewMode == DeckViewMode.Cards;
            CompactGrid.Visible = viewMode == DeckViewMode.CompactGrid;
            DetailList.Visible = viewMode == DeckViewMode.DetailList;

            if (viewMode == DeckViewMode.Cards) {
                while (CardPool.Count < entries.Count) {
                    // Anchor preview directly next to the hovered card so it floats naturally beside it.
                    var tile = new NativeCardTile(preview, CardHoverPreview.Placement.Right, cardScale, edgeAnchor: null);
                    CardGrid.AddChild(tile.Box);
                    CardPool.Add(tile);
                }
                for (int i = 0; i < CardPool.Count; i++) {
                    var tile = CardPool[i];
                    tile.Box.Visible = i < entries.Count;
                    if (!tile.Box.Visible) { tile.Card = null; continue; }
                    tile.SetScale(cardScale);
                    tile.Bind(entries[i].Sample, pileType, entries[i].Count, ko);
                }
                return;
            }

            var energyIconTex = HudIcons.Energy(characterId);
            if (viewMode == DeckViewMode.CompactGrid) {
                int sub = Math.Max(11, fontSize - 1);
                int micro = Math.Max(10, fontSize - 2);
                while (CompactPool.Count < entries.Count) {
                    var row = new CardRowView(preview, PileType.Deck, CardHoverPreview.Placement.Left, edgeAnchor,
                        minHeight: 30f, costIconSize: 15, artAlpha: 0.28f, padLeft: 7, padRight: 7, separation: 4);
                    row.Cost.AddThemeFontSizeOverride("font_size", micro);
                    row.StarCost.AddThemeFontSizeOverride("font_size", micro);
                    row.Title.AddThemeFontSizeOverride("font_size", sub);
                    row.Count.AddThemeFontSizeOverride("font_size", sub);
                    CompactGrid.AddChild(row.Box);
                    CompactPool.Add(row);
                }
                for (int i = 0; i < CompactPool.Count; i++) {
                    var row = CompactPool[i];
                    row.Box.Visible = i < entries.Count;
                    if (!row.Box.Visible) { row.Card = null; continue; }
                    var e = entries[i];
                    row.Bind(e.Sample, pileType, e.Title, e.Upgrade, e.EnergyCost, e.StarCost, e.Count,
                        HudStyle.CardTypeColor(e.Sample.Type), HudStyle.StsCream, energyIconTex, ko);
                }
                return;
            }

            // DeckViewMode.DetailList
            while (DetailPool.Count < entries.Count) {
                var row = new CardDetailRowView(preview, PileType.Deck, CardHoverPreview.Placement.Left, edgeAnchor);
                row.SetFontSize(fontSize);
                DetailList.AddChild(row.Box);
                DetailPool.Add(row);
            }
            for (int i = 0; i < DetailPool.Count; i++) {
                var row = DetailPool[i];
                row.Box.Visible = i < entries.Count;
                if (!row.Box.Visible) { row.Card = null; continue; }
                var e = entries[i];
                row.Bind(e.Sample, pileType, e.Title, e.Upgrade, e.EnergyCost, e.StarCost, e.Count,
                    HudStyle.CardTypeColor(e.Sample.Type), energyIconTex, ko);
            }
        }

        public void Dispose() {
            foreach (var tile in CardPool) tile.Dispose();
            CardPool.Clear();
            CompactPool.Clear();
            DetailPool.Clear();
        }
    }

    private sealed class SwitcherPill {
        public readonly Button Btn = new() {
            FocusMode = Control.FocusModeEnum.None,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public ulong PlayerId;
    }

    private readonly record struct DeckEntry(
        string Id, string Title, int Upgrade, string EnergyCost, string StarCost,
        int TypeOrder, int EnergySort, int StarSort, int RaritySort, int Count, CardModel Sample);

    private static readonly StyleBox TabNormal = HudSkins.SwitcherTab(false, false, 12, 5);
    private static readonly StyleBox TabHover = HudSkins.SwitcherTab(false, true, 12, 5);
    private static readonly StyleBox TabActive = HudSkins.SwitcherTab(true, false, 12, 5);

    private static readonly StyleBox PileTabNormal = new StyleBoxEmpty { ContentMarginLeft = 9, ContentMarginRight = 9, ContentMarginTop = 5, ContentMarginBottom = 5 };
    private static readonly StyleBox PileTabHover = CreateUnderlineTabStyle(new Color("#1b2d3890"), new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.45f));
    private static readonly StyleBox PileTabActive = CreateUnderlineTabStyle(new Color("#1a2b34c8"), HudStyle.Gold.Lightened(.12f));

    private static readonly StyleBox SortNormal = HudStyle.Chip(new Color("#14222c99"), new Color("#334c5a88"), 9, 4, 3, 1);
    private static readonly StyleBox SortHover = HudStyle.Chip(new Color("#1e313ed8"), HudStyle.Gold.Darkened(.15f), 9, 4, 3, 1);
    private static readonly StyleBox SortActive = HudStyle.Chip(new Color("#47351be8"), HudStyle.Gold.Lightened(.08f), 9, 4, 3, 1);

    private static readonly StyleBox SegNormal = new StyleBoxEmpty { ContentMarginLeft = 7, ContentMarginRight = 7, ContentMarginTop = 4, ContentMarginBottom = 4 };
    private static readonly StyleBox SegHover = HudStyle.Chip(new Color("#1e313ecc"), new Color("#4d6b7c99"), 7, 4, 3, 1);
    private static readonly StyleBox SegActive = HudStyle.Chip(new Color("#59421ef2"), HudStyle.Gold.Lightened(.12f), 7, 4, 3, 1);

    private static readonly StyleBox FilterIdle = new StyleBoxEmpty { ContentMarginLeft = 4, ContentMarginRight = 4, ContentMarginTop = 1, ContentMarginBottom = 1 };
    private static readonly StyleBox FilterHover = HudStyle.Chip(new Color("#1b2c36b0"), new Color("#49687888"), 4, 1, 3, 1);

    private static readonly StyleBox SelfBadgeStyle = HudStyle.Chip(new Color("#3b2a12f0"), HudStyle.Gold, 7, 1, 4, 1);
    private static readonly StyleBox ModalPowerBuff = HudSkins.OctaChip(new Color("#163228ea"), 8, 3);
    private static readonly StyleBox ModalPowerDebuff = HudSkins.OctaChip(new Color("#3b1a1dea"), 8, 3);
    private static readonly StyleBox ModalPowerNeutral = HudSkins.OctaChip(new Color("#16252eea"), 8, 3);
    private static readonly Dictionary<CardType, StyleBoxFlat> HandTileStyles = new();

    private static StyleBoxFlat CreateUnderlineTabStyle(Color bg, Color underline) {
        var sb = new StyleBoxFlat {
            BgColor = bg,
            BorderColor = underline,
            BorderWidthBottom = 2,
            CornerDetail = 1
        };
        sb.SetCornerRadiusAll(3);
        sb.ContentMarginLeft = sb.ContentMarginRight = 9;
        sb.ContentMarginTop = 5;
        sb.ContentMarginBottom = 3;
        return sb;
    }

    private static StyleBoxFlat HandTileStyle(CardType type) {
        if (!HandTileStyles.TryGetValue(type, out var sb)) {
            sb = HudStyle.Chip(new Color("#14222ce8"), HudStyle.CardTypeColor(type), 4, 4, 6, 2);
            HandTileStyles[type] = sb;
        }
        return sb;
    }

    // Persist user viewing preferences across screens within the same session
    private static DeckSortMode savedSort = DeckSortMode.Type;
    private static DeckViewMode savedViewMode = DeckViewMode.Cards;

    private readonly Control hudRoot;
    private readonly CardHoverPreview preview;
    private readonly InfoHoverTooltip tooltip;

    private readonly ColorRect modalBackdrop = new() {
        Color = new Color(0.02f, 0.04f, 0.06f, 0.84f),
        MouseFilter = Control.MouseFilterEnum.Stop,
        ZIndex = 100,
        Visible = false
    };
    private readonly PanelContainer modalPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly TextureRect modalCharIcon = HudIcons.MakeIcon(null, 36);
    private readonly Label modalPlayerTitle = HudStyle.OutlinedLabel(true, 4);
    private readonly Label selfBadge = HudStyle.OutlinedLabel(true, 2);
    private readonly Label modalCharSub = HudStyle.OutlinedLabel(true, 2);
    private readonly TextureRect modalReadyIcon = HudIcons.MakeIcon(HudIcons.CheckMark, 18);
    private readonly HBoxContainer switcherBar = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<SwitcherPill> switcherPool = new();

    private readonly PartyHpBar modalHpBar = new(196f, 16f, 13) { SizeFlagsHorizontal = Control.SizeFlags.ShrinkCenter };
    private readonly HBoxContainer modalEnergyWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect modalEnergyIcon = HudIcons.MakeIcon(HudIcons.Energy(), 22);
    private readonly Label modalEnergyLabel = HudStyle.OutlinedLabel(true, 3);
    private readonly HBoxContainer modalStarWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect modalStarIcon = HudIcons.MakeIcon(HudIcons.Star, 20);
    private readonly Label modalStarLabel = HudStyle.OutlinedLabel(true, 3);
    private readonly Button modalNativeDeckBtn = new() { FocusMode = Control.FocusModeEnum.None, Visible = false, MouseDefaultCursorShape = Control.CursorShape.PointingHand };
    private readonly Button modalCloseBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    // Left sidebar: Active Powers (hidden out of combat) + Relics + Potions + Back button
    private readonly VBoxContainer leftCol = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly VBoxContainer powerSection = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label powerHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly HFlowContainer modalPowerGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label powerEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<ModalPowerChip> modalPowerPool = new();

    private readonly Label relicHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly ScrollContainer relicScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled, SizeFlagsVertical = Control.SizeFlags.ExpandFill };
    private readonly HFlowContainer relicGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label relicEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<ItemCell> relicPool = new();

    private readonly Label potionHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly HFlowContainer potionGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label potionEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<ItemCell> potionPool = new();
    private readonly Button modalBackBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    // Right column: Unified High-Contrast Toolbar + Filterable Summary Row + 3-Mode Deck Viewer
    private readonly VBoxContainer rightCol = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly PanelContainer deckToolbarPanel = new() { CustomMinimumSize = new Vector2(0, 42), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer pileTabsRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckOnlyBadge = HudStyle.OutlinedLabel(true, 2);
    private readonly (DeckPileTab Tab, Button Btn)[] pileTabButtons;
    private readonly (DeckSortMode Sort, Button Btn)[] sortButtons;
    private readonly (DeckViewMode Mode, Button Btn)[] viewModeButtons;

    private readonly HBoxContainer deckMetaRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Button[] typeFilterButtons = new Button[4]; // 0:Power, 1:Attack, 2:Skill, 3:Other
    private readonly Label[] filterDots = new Label[3];
    private readonly Label avgCostLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly DeckRatioBar deckRatioBar = new();

    private readonly ScrollContainer deckScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill };
    private readonly VBoxContainer deckScrollBody = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly CardSection[] typeSections = new CardSection[5];
    private readonly CardSection flatSection = new(withHeader: false);
    private readonly Label deckEmpty = HudStyle.OutlinedLabel(false, 2);

    private readonly List<ulong> orderedIds = new();
    private readonly Dictionary<ulong, InspectorPlayerSnapshot> latestSnapshots = new();
    private ulong? selfId;
    private ulong? selectedPlayerId;
    private CardPile? selectedDeckPile;
    private DeckPileTab activePileTab = DeckPileTab.Deck;
    private int? activeTypeFilter; // null = all, 0 = Power, 1 = Attack, 2 = Skill, 3 = Other (Curse/Status/Other)
    private float deckCardScale = 0.48f;
    private bool lastKo;
    private int fontSize = 14;

    public bool IsOpen => GodotObject.IsInstanceValid(modalBackdrop) && modalBackdrop.Visible;
    public ulong? SelectedId => IsOpen ? selectedPlayerId : null;
    public event Action? OpenStateChanged;

    public DeckInspectorModal(Control ownerRoot, CardHoverPreview hoverPreview, InfoHoverTooltip infoTooltip) {
        hudRoot = ownerRoot;
        preview = hoverPreview;
        tooltip = infoTooltip;

        pileTabButtons = new[] {
            (DeckPileTab.Hand, MakePileTabBtn()),
            (DeckPileTab.Deck, MakePileTabBtn()),
            (DeckPileTab.Draw, MakePileTabBtn()),
            (DeckPileTab.Discard, MakePileTabBtn()),
            (DeckPileTab.Exhaust, MakePileTabBtn()),
        };
        sortButtons = new[] {
            (DeckSortMode.Type, MakeSortBtn()),
            (DeckSortMode.Cost, MakeSortBtn()),
            (DeckSortMode.Rarity, MakeSortBtn()),
            (DeckSortMode.Alpha, MakeSortBtn()),
        };
        viewModeButtons = new[] {
            (DeckViewMode.Cards, MakeViewModeBtn()),
            (DeckViewMode.CompactGrid, MakeViewModeBtn()),
            (DeckViewMode.DetailList, MakeViewModeBtn()),
        };
        for (int i = 0; i < typeSections.Length; i++) typeSections[i] = new CardSection(withHeader: true);

        BuildModal();
        hudRoot.AddChild(modalBackdrop);
        SetFontSize(fontSize);
    }

    private static Button MakePileTabBtn() {
        var btn = new Button {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        btn.AddThemeStyleboxOverride("normal", PileTabNormal);
        btn.AddThemeStyleboxOverride("hover", PileTabHover);
        btn.AddThemeStyleboxOverride("pressed", PileTabActive);
        btn.AddThemeColorOverride("font_color", ToolbarTabIdle);
        btn.AddThemeColorOverride("font_hover_color", StsCream);
        btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        btn.AddThemeConstantOverride("outline_size", 2);
        return btn;
    }

    private static Button MakeSortBtn() {
        var btn = new Button {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        btn.AddThemeStyleboxOverride("normal", SortNormal);
        btn.AddThemeStyleboxOverride("hover", SortHover);
        btn.AddThemeStyleboxOverride("pressed", SortActive);
        btn.AddThemeColorOverride("font_color", ToolbarTabIdle);
        btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.20f));
        btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        btn.AddThemeConstantOverride("outline_size", 2);
        return btn;
    }

    private static Button MakeViewModeBtn() {
        var btn = new Button {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand,
            CustomMinimumSize = new Vector2(30, 26),
            IconAlignment = HorizontalAlignment.Center
        };
        btn.AddThemeStyleboxOverride("normal", SegNormal);
        btn.AddThemeStyleboxOverride("hover", SegHover);
        btn.AddThemeStyleboxOverride("pressed", SegActive);
        return btn;
    }

    private void BuildModal() {
        modalBackdrop.GuiInput += ev => {
            if (ev is InputEventMouseButton { Pressed: true, ButtonIndex: MouseButton.Left }) {
                var mouse = modalBackdrop.GetViewport().GetMousePosition();
                if (!modalPanel.GetGlobalRect().HasPoint(mouse)) {
                    Close();
                    modalBackdrop.AcceptEvent();
                }
            }
        };

        modalPanel.AddThemeStyleboxOverride("panel", HudSkins.ModalFrame(28, 22));
        modalBackdrop.AddChild(modalPanel);

        var rootCol = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        rootCol.AddThemeConstantOverride("separation", 10);
        modalPanel.AddChild(rootCol);

        // Top Header: Portrait Medallion + Name | Always-expanding Switcher/Spacer | Right-aligned Vitals + Native Deck + Compact Close
        var header = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        header.AddThemeConstantOverride("separation", 10);

        var portraitMedallion = new PanelContainer { SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
        portraitMedallion.AddThemeStyleboxOverride("panel", HudSkins.Socket(4, 4));
        portraitMedallion.AddChild(modalCharIcon);
        header.AddChild(portraitMedallion);

        var titleCol = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore, SizeFlagsVertical = Control.SizeFlags.ShrinkCenter };
        titleCol.AddThemeConstantOverride("separation", 1);
        var nameRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        nameRow.AddThemeConstantOverride("separation", 6);
        modalPlayerTitle.AddThemeColorOverride("font_color", StsCream);
        nameRow.AddChild(modalPlayerTitle);
        selfBadge.AddThemeStyleboxOverride("normal", SelfBadgeStyle);
        selfBadge.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.38f));
        selfBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        selfBadge.Visible = false;
        nameRow.AddChild(selfBadge);
        modalReadyIcon.Visible = false;
        nameRow.AddChild(modalReadyIcon);
        titleCol.AddChild(nameRow);
        modalCharSub.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.10f));
        titleCol.AddChild(modalCharSub);
        header.AddChild(titleCol);

        // Always stays visible so right-side vitals & action buttons remain cleanly right-aligned in solo play too.
        switcherBar.AddThemeConstantOverride("separation", 4);
        switcherBar.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        switcherBar.Alignment = BoxContainer.AlignmentMode.Center;
        header.AddChild(switcherBar);

        header.AddChild(modalHpBar);

        modalEnergyWrap.AddThemeConstantOverride("separation", 4);
        modalEnergyWrap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        modalEnergyWrap.AddChild(modalEnergyIcon);
        modalEnergyLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        modalEnergyWrap.AddChild(modalEnergyLabel);
        header.AddChild(modalEnergyWrap);

        modalStarWrap.AddThemeConstantOverride("separation", 3);
        modalStarWrap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        modalStarWrap.AddChild(modalStarIcon);
        modalStarLabel.AddThemeColorOverride("font_color", HudStyle.Star);
        modalStarWrap.AddChild(modalStarLabel);
        header.AddChild(modalStarWrap);

        HudSkins.StyleButton(modalNativeDeckBtn, 11, 5);
        HudIcons.SetButtonIcon(modalNativeDeckBtn, HudIcons.DeckIcon, 18);
        modalNativeDeckBtn.Pressed += OpenNativeDeck;
        header.AddChild(modalNativeDeckBtn);

        HudSkins.StyleButton(modalCloseBtn, 8, 5);
        modalCloseBtn.CustomMinimumSize = new Vector2(34, 32);
        modalCloseBtn.IconAlignment = HorizontalAlignment.Center;
        HudIcons.SetButtonIcon(modalCloseBtn, HudIcons.CloseX, 14);
        modalCloseBtn.Pressed += Close;
        header.AddChild(modalCloseBtn);
        rootCol.AddChild(header);

        rootCol.AddChild(HudSkins.MakeDivider(10f, 0.85f));

        // Main Split: Left Recessed Folio (Powers + Relics + Potions + Official Back Banner) | Right (Toolbar + Summary + Deck Viewer)
        var body = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        body.AddThemeConstantOverride("separation", 16);
        rootCol.AddChild(body);

        var leftTray = new PanelContainer { SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        leftTray.AddThemeStyleboxOverride("panel", HudSkins.RecessedTray(16, 14));
        leftCol.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        leftCol.AddThemeConstantOverride("separation", 9);
        leftTray.AddChild(leftCol);
        body.AddChild(leftTray);

        powerSection.AddThemeConstantOverride("separation", 6);
        powerHeading.AddThemeColorOverride("font_color", HudStyle.Positive.Lightened(.12f));
        powerSection.AddChild(powerHeading);
        modalPowerGrid.AddThemeConstantOverride("h_separation", 6);
        modalPowerGrid.AddThemeConstantOverride("v_separation", 6);
        powerSection.AddChild(modalPowerGrid);
        powerEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        powerEmpty.Visible = false;
        powerSection.AddChild(powerEmpty);
        powerSection.AddChild(HudSkins.MakeDivider(8f, 0.52f));
        leftCol.AddChild(powerSection);

        relicHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        leftCol.AddChild(relicHeading);
        relicGrid.AddThemeConstantOverride("h_separation", 7);
        relicGrid.AddThemeConstantOverride("v_separation", 7);
        relicScroll.AddChild(relicGrid);
        leftCol.AddChild(relicScroll);
        relicEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        relicEmpty.Visible = false;
        leftCol.AddChild(relicEmpty);

        leftCol.AddChild(HudSkins.MakeDivider(8f, 0.52f));

        potionHeading.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.15f));
        leftCol.AddChild(potionHeading);
        potionGrid.AddThemeConstantOverride("h_separation", 7);
        potionGrid.AddThemeConstantOverride("v_separation", 7);
        leftCol.AddChild(potionGrid);
        potionEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        potionEmpty.Visible = false;
        leftCol.AddChild(potionEmpty);

        var backSpacer = new Control { CustomMinimumSize = new Vector2(0, 6), MouseFilter = Control.MouseFilterEnum.Ignore };
        leftCol.AddChild(backSpacer);
        HudSkins.StyleOfficialBackButton(modalBackBtn, 16, 7);
        modalBackBtn.Pressed += Close;
        leftCol.AddChild(modalBackBtn);

        // Right Column
        rightCol.AddThemeConstantOverride("separation", 8);
        body.AddChild(rightCol);

        // Unified High-Contrast Dark Slate-Bronze Toolbar: Pile Tabs (incl. Hand) | Sort Pills | 3-Mode Segmented Switcher
        deckToolbarPanel.AddThemeStyleboxOverride("panel", HudSkins.ToolbarBar(12, 5));
        var barHBox = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.AddThemeConstantOverride("separation", 8);
        deckToolbarPanel.AddChild(barHBox);

        pileTabsRow.AddThemeConstantOverride("separation", 3);
        foreach (var (tab, btn) in pileTabButtons) {
            var captured = tab;
            btn.Pressed += () => {
                if (activePileTab == captured) return;
                activePileTab = captured;
                activeTypeFilter = null;
                deckScroll.ScrollVertical = 0;
                preview.Hide();
                SyncModal(lastKo);
            };
            pileTabsRow.AddChild(btn);
        }
        barHBox.AddChild(pileTabsRow);

        deckOnlyBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        deckOnlyBadge.AddThemeColorOverride("font_color", ToolbarTabActive);
        deckOnlyBadge.Visible = false;
        barHBox.AddChild(deckOnlyBadge);

        var flexSpacer = new Control { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.AddChild(flexSpacer);

        var sortRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        sortRow.AddThemeConstantOverride("separation", 3);
        foreach (var (sort, btn) in sortButtons) {
            var captured = sort;
            btn.Pressed += () => {
                if (savedSort == captured) return;
                savedSort = captured;
                deckScroll.ScrollVertical = 0;
                preview.Hide();
                SyncModal(lastKo);
            };
            sortRow.AddChild(btn);
        }
        barHBox.AddChild(sortRow);

        var sortDivider = new VSeparator { MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.AddChild(sortDivider);

        var viewSegWrap = new PanelContainer {
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        viewSegWrap.AddThemeStyleboxOverride("panel", HudStyle.Chip(new Color("#0a1319e0"), new Color("#5b4b32aa"), 2, 2, 4, 1));
        var viewSegRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        viewSegRow.AddThemeConstantOverride("separation", 2);
        foreach (var (mode, btn) in viewModeButtons) {
            var captured = mode;
            btn.Pressed += () => {
                if (savedViewMode == captured) return;
                savedViewMode = captured;
                deckScroll.ScrollVertical = 0;
                preview.Hide();
                SyncModal(lastKo);
            };
            viewSegRow.AddChild(btn);
        }
        viewSegWrap.AddChild(viewSegRow);
        barHBox.AddChild(viewSegWrap);
        rightCol.AddChild(deckToolbarPanel);

        // Deck composition summary (clickable type filters) + avg cost + ratio bar
        deckMetaRow.AddThemeConstantOverride("separation", 6);
        for (int i = 0; i < typeFilterButtons.Length; i++) {
            int capturedIdx = i;
            var btn = new Button {
                FocusMode = Control.FocusModeEnum.None,
                SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
                MouseDefaultCursorShape = Control.CursorShape.PointingHand
            };
            btn.AddThemeStyleboxOverride("normal", FilterIdle);
            btn.AddThemeStyleboxOverride("hover", FilterHover);
            btn.AddThemeStyleboxOverride("pressed", FilterHover);
            btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
            btn.AddThemeConstantOverride("outline_size", 2);
            btn.Pressed += () => {
                activeTypeFilter = activeTypeFilter == capturedIdx ? null : capturedIdx;
                deckScroll.ScrollVertical = 0;
                preview.Hide();
                SyncModal(lastKo);
            };
            typeFilterButtons[i] = btn;
            deckMetaRow.AddChild(btn);
            if (i < filterDots.Length) {
                var dot = HudStyle.OutlinedLabel(false, 2);
                dot.Text = "·";
                dot.AddThemeColorOverride("font_color", HudStyle.Muted.Darkened(.15f));
                dot.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
                filterDots[i] = dot;
                deckMetaRow.AddChild(dot);
            }
        }

        avgCostLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        avgCostLabel.AddThemeColorOverride("font_color", StsCream.Darkened(.12f));
        deckMetaRow.AddChild(avgCostLabel);
        deckMetaRow.AddChild(deckRatioBar);
        rightCol.AddChild(deckMetaRow);

        // Card collection scroll area (Type-grouped sections or Flat sorted view)
        deckScrollBody.AddThemeConstantOverride("separation", 12);
        foreach (var sec in typeSections) deckScrollBody.AddChild(sec.Root);
        deckScrollBody.AddChild(flatSection.Root);
        deckScroll.AddChild(deckScrollBody);
        rightCol.AddChild(deckScroll);

        deckEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        deckEmpty.Visible = false;
        rightCol.AddChild(deckEmpty);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        int head = fontSize + 2;
        int sub = Math.Max(11, fontSize - 1);
        int micro = Math.Max(10, fontSize - 2);
        modalPlayerTitle.AddThemeFontSizeOverride("font_size", fontSize + 7);
        selfBadge.AddThemeFontSizeOverride("font_size", micro);
        modalCharSub.AddThemeFontSizeOverride("font_size", sub);
        modalHpBar.SetFontSize(fontSize);
        modalEnergyLabel.AddThemeFontSizeOverride("font_size", fontSize + 2);
        modalStarLabel.AddThemeFontSizeOverride("font_size", fontSize + 1);
        modalNativeDeckBtn.AddThemeFontSizeOverride("font_size", sub);
        modalCloseBtn.AddThemeFontSizeOverride("font_size", sub);
        modalBackBtn.AddThemeFontSizeOverride("font_size", fontSize);
        powerHeading.AddThemeFontSizeOverride("font_size", head);
        powerEmpty.AddThemeFontSizeOverride("font_size", sub);
        relicHeading.AddThemeFontSizeOverride("font_size", head);
        relicEmpty.AddThemeFontSizeOverride("font_size", sub);
        potionHeading.AddThemeFontSizeOverride("font_size", head);
        potionEmpty.AddThemeFontSizeOverride("font_size", sub);
        deckOnlyBadge.AddThemeFontSizeOverride("font_size", fontSize);
        avgCostLabel.AddThemeFontSizeOverride("font_size", sub);
        deckEmpty.AddThemeFontSizeOverride("font_size", sub);
        foreach (var b in typeFilterButtons) b.AddThemeFontSizeOverride("font_size", sub);
        foreach (var d in filterDots) d.AddThemeFontSizeOverride("font_size", sub);
        foreach (var (_, b) in pileTabButtons) b.AddThemeFontSizeOverride("font_size", sub);
        foreach (var (_, b) in sortButtons) b.AddThemeFontSizeOverride("font_size", micro);
        foreach (var pill in switcherPool) pill.Btn.AddThemeFontSizeOverride("font_size", sub);
        foreach (var chip in modalPowerPool) chip.Text.AddThemeFontSizeOverride("font_size", sub);
        foreach (var sec in typeSections) sec.SetFontSize(fontSize);
        flatSection.SetFontSize(fontSize);
    }

    public bool HandleInput(InputEvent ev) {
        if (!IsOpen) return false;
        if (ev is InputEventKey { Pressed: true, Echo: false, Keycode: Key.Escape }) {
            Close();
            DismissLeakedPauseMenu();
            return true;
        }
        return false;
    }

    internal static void DismissLeakedPauseMenu() {
        void TryClose() {
            try {
                if (NCapstoneContainer.Instance is { } cap && GodotObject.IsInstanceValid(cap) && cap.InUse
                    && cap.CurrentCapstoneScreen is NPauseMenu or NCapstoneSubmenuStack) {
                    cap.Close();
                }
            } catch (Exception) { }
        }
        Callable.From(TryClose).CallDeferred();
    }

    public void Open(ulong id) {
        if (!latestSnapshots.ContainsKey(id)) return;
        selectedPlayerId = id;
        activeTypeFilter = null;
        deckScroll.ScrollVertical = 0;
        preview.Hide();
        tooltip.Hide();
        SyncModal(lastKo);
        Place();
        OpenStateChanged?.Invoke();
    }

    public void Toggle(ulong id) {
        if (selectedPlayerId == id && IsOpen) {
            Close();
            return;
        }
        Open(id);
    }

    public void ToggleSelf() {
        ulong? target = selfId ?? (orderedIds.Count > 0 ? orderedIds[0] : (ulong?)null);
        if (target is not ulong id) return;
        if (IsOpen && selectedPlayerId == id) {
            Close();
            return;
        }
        Open(id);
    }

    public void Close() {
        if (selectedPlayerId == null && !modalBackdrop.Visible) return;
        selectedPlayerId = null;
        selectedDeckPile = null;
        activeTypeFilter = null;
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.Visible = false;
        preview.Hide();
        tooltip.Hide();
        OpenStateChanged?.Invoke();
    }

    private void OpenNativeDeck() {
        var pile = selectedDeckPile;
        if (pile == null) return;
        Close();
        try {
            NCardPileScreen.ShowScreen(pile, Array.Empty<string>());
        } catch (Exception) { }
    }

    public void Sync(InspectorPlayerSnapshot[] players, bool ko) {
        lastKo = ko;
        latestSnapshots.Clear();
        orderedIds.Clear();
        selfId = null;
        foreach (var p in players) {
            latestSnapshots[p.Id] = p;
            orderedIds.Add(p.Id);
            if (p.IsSelf) selfId = p.Id;
        }

        if (selectedPlayerId is ulong sel && !latestSnapshots.ContainsKey(sel)) {
            Close();
            return;
        }

        if (selectedPlayerId != null) SyncModal(ko);
    }

    private void SyncModal(bool ko) {
        if (selectedPlayerId is not ulong id || !latestSnapshots.TryGetValue(id, out var player)) {
            modalBackdrop.Visible = false;
            selectedDeckPile = null;
            return;
        }
        modalBackdrop.Visible = true;
        selectedDeckPile = player.DeckPile;

        // Header identity
        HudIcons.SetTexture(modalCharIcon, player.CharacterIcon);
        HudStyle.SetText(modalPlayerTitle, player.Name);
        selfBadge.Visible = player.IsSelf;
        if (selfBadge.Visible) HudStyle.SetText(selfBadge, ko ? "나" : "ME");

        string subText = player.IsSelf
            ? (ko ? $"내 덱 · {player.CharacterTitle}" : $"My Deck · {player.CharacterTitle}")
            : player.CharacterTitle;
        if (player.Ready) subText += ko ? " · 턴 종료 준비" : " · Ready";
        HudStyle.SetText(modalCharSub, subText);
        modalReadyIcon.Visible = player.Ready;

        // Switcher bar stays visible as an expanding spacer even in solo play so right-side vitals stay right-aligned.
        bool showSwitcher = orderedIds.Count > 1;
        if (showSwitcher) {
            while (switcherPool.Count < orderedIds.Count) {
                var pill = new SwitcherPill();
                pill.Btn.CustomMinimumSize = new Vector2(72, 32);
                pill.Btn.Alignment = HorizontalAlignment.Center;
                pill.Btn.AddThemeFontSizeOverride("font_size", Math.Max(12, fontSize - 1));
                pill.Btn.AddThemeConstantOverride("icon_max_width", 20);
                pill.Btn.AddThemeStyleboxOverride("hover", TabHover);
                pill.Btn.AddThemeStyleboxOverride("pressed", TabActive);
                pill.Btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.18f));
                pill.Btn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold.Lightened(.20f));
                pill.Btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
                pill.Btn.AddThemeConstantOverride("outline_size", 3);
                pill.Btn.Pressed += () => {
                    if (selectedPlayerId != pill.PlayerId) Open(pill.PlayerId);
                };
                switcherBar.AddChild(pill.Btn);
                switcherPool.Add(pill);
            }
            for (int i = 0; i < switcherPool.Count; i++) {
                var pill = switcherPool[i];
                pill.Btn.Visible = i < orderedIds.Count;
                if (!pill.Btn.Visible) continue;
                ulong pid = orderedIds[i];
                var snap = latestSnapshots[pid];
                pill.PlayerId = pid;
                bool active = pid == id;
                pill.Btn.Text = snap.IsSelf ? (ko ? "나" : "Me") : snap.Name;
                HudIcons.SetButtonIcon(pill.Btn, snap.CharacterIcon, 20);
                pill.Btn.AddThemeStyleboxOverride("normal", active ? TabActive : TabNormal);
                pill.Btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.38f) : StsCream);
            }
        } else {
            foreach (var pill in switcherPool) pill.Btn.Visible = false;
        }

        // Vitals in header
        modalHpBar.SetValues(player.Hp, player.MaxHp, player.Block, player.IncomingDamage);
        modalEnergyWrap.Visible = player.HasCombatState;
        if (player.HasCombatState) {
            HudIcons.SetTexture(modalEnergyIcon, HudIcons.Energy(player.CharacterId));
            HudStyle.SetText(modalEnergyLabel, $"{player.Energy}/{player.MaxEnergy}");
        }
        modalStarWrap.Visible = player.HasCombatState && player.ShowStars;
        if (modalStarWrap.Visible) HudStyle.SetText(modalStarLabel, player.Stars.ToString());

        modalNativeDeckBtn.Visible = selectedDeckPile != null;
        if (modalNativeDeckBtn.Visible) modalNativeDeckBtn.Text = ko ? "기본 덱 화면" : "Native Deck";
        modalCloseBtn.Text = "";
        modalCloseBtn.TooltipText = ko ? "닫기 (Esc)" : "Close (Esc)";
        modalBackBtn.Text = ko ? "돌아가기 (Esc)" : "Back (Esc)";

        // Left column: Active Powers (hidden outside combat when empty)
        bool showPowers = player.HasCombatState || player.Powers.Length > 0;
        powerSection.Visible = showPowers;
        if (showPowers) {
            HudStyle.SetText(powerHeading, ko ? $"적용 중인 효과 ({player.Powers.Length})" : $"Active Powers ({player.Powers.Length})");
            modalPowerGrid.Visible = player.Powers.Length > 0;
            powerEmpty.Visible = player.Powers.Length == 0;
            if (powerEmpty.Visible) HudStyle.SetText(powerEmpty, ko ? "적용 중인 효과 없음" : "No active powers");
            while (modalPowerPool.Count < player.Powers.Length) {
                var chip = new ModalPowerChip(tooltip);
                chip.Text.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 1));
                modalPowerGrid.AddChild(chip.Box);
                modalPowerPool.Add(chip);
            }
            for (int i = 0; i < modalPowerPool.Count; i++) {
                var chip = modalPowerPool[i];
                chip.Box.Visible = i < player.Powers.Length;
                if (!chip.Box.Visible) { chip.TipTitle = ""; continue; }
                var p = player.Powers[i];
                HudIcons.SetTexture(chip.Icon, p.Icon);
                Color edge = p.Type == PowerType.Debuff ? HudStyle.Danger : p.Type == PowerType.Buff ? HudStyle.Positive : HudStyle.StsRim;
                chip.Box.AddThemeStyleboxOverride("panel",
                    p.Type == PowerType.Debuff ? ModalPowerDebuff : p.Type == PowerType.Buff ? ModalPowerBuff : ModalPowerNeutral);
                HudStyle.SetText(chip.Text, p.Amount != 0 ? $"{p.Title} {p.Amount}" : p.Title);
                chip.Text.AddThemeColorOverride("font_color", p.Type == PowerType.Debuff ? HudStyle.Danger.Lightened(.18f) : StsCream);
                chip.TipIcon = p.Icon;
                chip.TipTitle = p.Title;
                chip.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
                chip.TipBody = p.DescriptionRich;
                chip.TipAccent = edge;
            }
        }

        // Left column: Relics
        HudStyle.SetText(relicHeading, ko ? $"보유 유물 ({player.Relics.Length})" : $"Relics ({player.Relics.Length})");
        relicScroll.Visible = player.Relics.Length > 0;
        relicEmpty.Visible = player.Relics.Length == 0;
        if (relicEmpty.Visible) HudStyle.SetText(relicEmpty, ko ? "보유 유물 없음" : "No relics");
        while (relicPool.Count < player.Relics.Length) {
            var cell = new ItemCell(tooltip);
            relicGrid.AddChild(cell.Box);
            relicPool.Add(cell);
        }
        for (int i = 0; i < relicPool.Count; i++) {
            var cell = relicPool[i];
            cell.Box.Visible = i < player.Relics.Length;
            if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
            var r = player.Relics[i];
            cell.EmptySlot = false;
            HudIcons.SetTexture(cell.Icon, r.Icon);
            cell.Icon.Visible = true;
            cell.Counter.Visible = r.ShowCounter;
            if (r.ShowCounter) HudStyle.SetText(cell.Counter, r.Amount.ToString());
            Color halo = r.Status == RelicStatus.Active ? HudStyle.Gold : Colors.Transparent;
            cell.Box.Modulate = (r.Status == RelicStatus.Disabled || r.Used) ? new Color(1f, 1f, 1f, 0.38f) : Colors.White;
            if (cell.HaloColor != halo) { cell.HaloColor = halo; cell.Box.QueueRedraw(); }
            cell.TipIcon = r.Icon;
            cell.TipTitle = r.Title;
            cell.TipBadge = r.ShowCounter ? r.Amount.ToString() : "";
            cell.TipBody = r.DescriptionRich;
            cell.TipAccent = r.Status == RelicStatus.Active ? HudStyle.Gold : HudStyle.StsRim.Lightened(.2f);
        }

        // Left column: Potions
        int totalPotionSlots = Math.Max(player.PotionCapacity, player.Potions.Length);
        HudStyle.SetText(potionHeading, ko
            ? $"보유 포션 ({player.Potions.Length}/{totalPotionSlots})"
            : $"Potions ({player.Potions.Length}/{totalPotionSlots})");
        potionGrid.Visible = totalPotionSlots > 0;
        potionEmpty.Visible = totalPotionSlots == 0;
        if (potionEmpty.Visible) HudStyle.SetText(potionEmpty, ko ? "포션 슬롯 없음" : "No potion slots");
        while (potionPool.Count < totalPotionSlots) {
            var cell = new ItemCell(tooltip);
            potionGrid.AddChild(cell.Box);
            potionPool.Add(cell);
        }
        for (int i = 0; i < potionPool.Count; i++) {
            var cell = potionPool[i];
            cell.Box.Visible = i < totalPotionSlots;
            if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
            if (i < player.Potions.Length) {
                var p = player.Potions[i];
                cell.EmptySlot = false;
                HudIcons.SetTexture(cell.Icon, p.Icon);
                cell.Icon.Visible = true;
                cell.Counter.Visible = false;
                cell.Box.Modulate = Colors.White;
                if (cell.HaloColor != HudStyle.Skill.Darkened(.15f)) { cell.HaloColor = HudStyle.Skill.Darkened(.15f); cell.Box.QueueRedraw(); }
                cell.TipIcon = p.Icon;
                cell.TipTitle = p.Title;
                cell.TipBadge = "";
                cell.TipBody = p.DescriptionRich;
                cell.TipAccent = HudStyle.Skill;
            } else {
                cell.EmptySlot = true;
                cell.Icon.Visible = false;
                cell.Counter.Visible = false;
                cell.Box.Modulate = Colors.White;
                cell.HaloColor = Colors.Transparent;
                cell.TipTitle = "";
                cell.Box.QueueRedraw();
            }
        }

        // Right column Toolbar: Pile Tabs (combat only, includes Hand) + Sort + 3-Mode View Switcher
        DeckPileTab effectiveTab = player.HasCombatState ? activePileTab : DeckPileTab.Deck;
        pileTabsRow.Visible = player.HasCombatState;
        deckOnlyBadge.Visible = !player.HasCombatState;
        if (player.HasCombatState) {
            foreach (var (tab, btn) in pileTabButtons) {
                int cnt = tab switch {
                    DeckPileTab.Hand => player.Hand.Count,
                    DeckPileTab.Deck => player.Deck.Count,
                    DeckPileTab.Draw => player.DrawCards.Count,
                    DeckPileTab.Discard => player.DiscardCards.Count,
                    DeckPileTab.Exhaust => player.ExhaustCards.Count,
                    _ => 0
                };
                btn.Text = tab switch {
                    DeckPileTab.Hand => ko ? $"손패 ({cnt})" : $"Hand ({cnt})",
                    DeckPileTab.Deck => ko ? $"전체 덱 ({cnt})" : $"Deck ({cnt})",
                    DeckPileTab.Draw => ko ? $"뽑을 ({cnt})" : $"Draw ({cnt})",
                    DeckPileTab.Discard => ko ? $"버린 ({cnt})" : $"Discard ({cnt})",
                    DeckPileTab.Exhaust => ko ? $"소멸 ({cnt})" : $"Exhaust ({cnt})",
                    _ => ""
                };
                bool active = effectiveTab == tab;
                btn.AddThemeStyleboxOverride("normal", active ? PileTabActive : PileTabNormal);
                btn.AddThemeColorOverride("font_color", active ? ToolbarTabActive : ToolbarTabIdle);
            }
        } else {
            HudStyle.SetText(deckOnlyBadge, player.IsSelf
                ? (ko ? $"내 보유 덱 ({player.Deck.Count}장)" : $"My Deck ({player.Deck.Count})")
                : (ko ? $"{player.Name} 덱 ({player.Deck.Count}장)" : $"{player.Name}'s Deck ({player.Deck.Count})"));
        }

        foreach (var (sort, btn) in sortButtons) {
            btn.Text = sort switch {
                DeckSortMode.Type => ko ? "유형" : "Type",
                DeckSortMode.Cost => ko ? "비용" : "Cost",
                DeckSortMode.Rarity => ko ? "희귀도" : "Rarity",
                DeckSortMode.Alpha => ko ? "이름" : "A–Z",
                _ => ""
            };
            bool active = savedSort == sort;
            btn.AddThemeStyleboxOverride("normal", active ? SortActive : SortNormal);
            btn.AddThemeColorOverride("font_color", active ? ToolbarTabActive : ToolbarTabIdle);
        }

        foreach (var (mode, btn) in viewModeButtons) {
            bool active = savedViewMode == mode;
            Texture2D? icon = mode switch {
                DeckViewMode.Cards => HudIcons.ViewGrid,
                DeckViewMode.CompactGrid => HudIcons.ViewCompact ?? HudIcons.ViewGrid,
                _ => HudIcons.ViewList
            };
            HudIcons.SetButtonIcon(btn, icon, 15);
            btn.Text = "";
            btn.AddThemeStyleboxOverride("normal", active ? SegActive : SegNormal);
            btn.Modulate = active ? Colors.White : new Color(0.84f, 0.89f, 0.93f, 0.82f);
            btn.TooltipText = mode switch {
                DeckViewMode.Cards => ko ? "카드 보기 (축소 그리드)" : "Card Grid View",
                DeckViewMode.CompactGrid => ko ? "컴팩트 그리드 (이름·비용 압축)" : "Compact Tile Grid",
                _ => ko ? "상세 리스트 (효과 1줄 요약)" : "Detailed List View"
            };
        }

        var (activeCards, activePileType) = effectiveTab switch {
            DeckPileTab.Hand => (player.Hand, PileType.Hand),
            DeckPileTab.Draw => (player.DrawCards, PileType.Draw),
            DeckPileTab.Discard => (player.DiscardCards, PileType.Discard),
            DeckPileTab.Exhaust => (player.ExhaustCards, PileType.Exhaust),
            _ => (player.Deck, PileType.Deck)
        };

        // Deck composition stats + clickable type filter chips + ratio bar
        int nAtk = 0, nSkl = 0, nPwr = 0, nOth = 0, costSum = 0, costCnt = 0;
        foreach (var c in activeCards) {
            switch (c.Type) {
                case CardType.Attack: nAtk++; break;
                case CardType.Skill: nSkl++; break;
                case CardType.Power: nPwr++; break;
                default: nOth++; break;
            }
            if (!c.EnergyCost.CostsX && c.EnergyCost.Canonical >= 0) {
                costSum += c.EnergyCost.Canonical;
                costCnt++;
            }
        }
        if (activeTypeFilter == 3 && nOth == 0) activeTypeFilter = null;

        int[] filterCounts = { nPwr, nAtk, nSkl, nOth };
        Color[] filterColors = { HudStyle.Power, HudStyle.Attack, HudStyle.Skill, HudStyle.Curse };
        string[] filterNames = ko
            ? new[] { "파워", "공격", "스킬", "기타" }
            : new[] { "Power", "Attack", "Skill", "Other" };

        for (int i = 0; i < typeFilterButtons.Length; i++) {
            var btn = typeFilterButtons[i];
            bool visible = i < 3 || filterCounts[i] > 0;
            btn.Visible = visible;
            if (i > 0 && i - 1 < filterDots.Length) filterDots[i - 1].Visible = visible;
            if (!visible) continue;

            btn.Text = $"{filterNames[i]} {filterCounts[i]}";
            bool selected = activeTypeFilter == i;
            bool dimmed = activeTypeFilter != null && !selected;
            Color c = filterColors[i];
            btn.AddThemeStyleboxOverride("normal", selected
                ? HudStyle.Chip(new Color(c.R, c.G, c.B, 0.20f), c, 5, 1, 3, 1)
                : FilterIdle);
            btn.AddThemeColorOverride("font_color", selected
                ? c.Lightened(.22f)
                : dimmed ? HudStyle.Muted.Darkened(.18f) : StsCream.Darkened(.08f));
            btn.AddThemeColorOverride("font_hover_color", c.Lightened(.20f));
            btn.TooltipText = selected
                ? (ko ? "클릭해서 필터 해제" : "Click to clear filter")
                : (ko ? $"{filterNames[i]} 카드만 보기" : $"Filter to {filterNames[i]} cards");
        }

        string avgStr = costCnt > 0 ? $"{costSum / (double)costCnt:0.0}" : "-";
        HudStyle.SetText(avgCostLabel, ko ? $"  |  평균 비용 {avgStr}" : $"  |  Avg Cost {avgStr}");
        deckRatioBar.SetCounts(nAtk, nSkl, nPwr, nOth);

        IEnumerable<CardModel> filteredCards = activeTypeFilter switch {
            0 => activeCards.Where(c => c.Type == CardType.Power),
            1 => activeCards.Where(c => c.Type == CardType.Attack),
            2 => activeCards.Where(c => c.Type == CardType.Skill),
            3 => activeCards.Where(c => c.Type != CardType.Power && c.Type != CardType.Attack && c.Type != CardType.Skill),
            _ => activeCards
        };

        var grouped = filteredCards
            .GroupBy(c => {
                var (ec, sc) = CardHoverPreview.FormatCardCostParts(c);
                return (c.Id.Entry, c.Title, c.CurrentUpgradeLevel, ec, sc, TypeOrder(c.Type));
            })
            .Select(g => {
                var sample = g.First();
                int eSort = sample.EnergyCost.CostsX ? 99 : sample.EnergyCost.Canonical;
                int sSort = sample.HasStarCostX ? 99 : Math.Max(0, sample.CanonicalStarCost);
                int rSort = RarityOrder(sample.Rarity);
                return new DeckEntry(g.Key.Entry, g.Key.Title, g.Key.CurrentUpgradeLevel, g.Key.ec, g.Key.sc, g.Key.Item6, eSort, sSort, rSort, g.Count(), sample);
            });

        var entries = (savedSort switch {
            DeckSortMode.Cost => grouped.OrderBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.TypeOrder).ThenBy(e => e.Title, StringComparer.CurrentCulture),
            DeckSortMode.Rarity => grouped.OrderBy(e => e.RaritySort).ThenBy(e => e.TypeOrder).ThenBy(e => e.EnergySort).ThenBy(e => e.Title, StringComparer.CurrentCulture),
            DeckSortMode.Alpha => grouped.OrderBy(e => e.Title, StringComparer.CurrentCulture).ThenBy(e => e.Upgrade),
            _ => grouped.OrderBy(e => e.TypeOrder).ThenBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.Title, StringComparer.CurrentCulture)
        }).ToList();

        deckScroll.Visible = entries.Count > 0;
        deckEmpty.Visible = entries.Count == 0;
        if (deckEmpty.Visible) HudStyle.SetText(deckEmpty, ko ? "표시할 카드가 없습니다." : "No cards in this pile.");

        if (savedSort == DeckSortMode.Type) {
            flatSection.Root.Visible = false;
            var buckets = new List<DeckEntry>[typeSections.Length];
            for (int i = 0; i < buckets.Length; i++) buckets[i] = new List<DeckEntry>();
            foreach (var entry in entries) buckets[Math.Clamp(entry.TypeOrder, 0, buckets.Length - 1)].Add(entry);

            for (int gIdx = 0; gIdx < typeSections.Length; gIdx++) {
                var sec = typeSections[gIdx];
                var list = buckets[gIdx];
                sec.Root.Visible = list.Count > 0;
                if (list.Count == 0) continue;
                int totalInGroup = list.Sum(e => e.Count);
                sec.SetHeader($"{TypeLabel(gIdx, ko)}  {totalInGroup}", TypeColor(gIdx));
                sec.Render(list, activePileType, savedViewMode, deckCardScale, fontSize, player.CharacterId, ko, preview, deckScroll);
            }
        } else {
            foreach (var sec in typeSections) sec.Root.Visible = false;
            flatSection.Root.Visible = entries.Count > 0;
            if (entries.Count > 0)
                flatSection.Render(entries, activePileType, savedViewMode, deckCardScale, fontSize, player.CharacterId, ko, preview, deckScroll);
        }
    }

    public void Place() {
        if (!GodotObject.IsInstanceValid(modalBackdrop) || !modalBackdrop.Visible || !GodotObject.IsInstanceValid(hudRoot)) return;
        var viewport = hudRoot.GetViewportRect().Size;
        if (hudRoot.Size.X < viewport.X - 1f || hudRoot.Size.Y < viewport.Y - 1f) hudRoot.Size = viewport;
        modalBackdrop.Position = Vector2.Zero;
        modalBackdrop.Size = viewport;

        float maxModalW = Math.Max(320f, Math.Min(1560f, viewport.X - 40f));
        float minModalW = Math.Min(780f, maxModalW);
        float modalW = Math.Clamp(viewport.X * 0.88f, minModalW, maxModalW);
        float maxModalH = Math.Max(280f, Math.Min(920f, viewport.Y - 40f));
        float minModalH = Math.Min(520f, maxModalH);
        float modalH = Math.Clamp(viewport.Y * 0.86f, minModalH, maxModalH);
        float innerW = Math.Max(260f, modalW - 40f);

        float leftW = Math.Clamp(innerW * 0.24f, Math.Min(180f, innerW * 0.34f), 332f);
        leftCol.CustomMinimumSize = new Vector2(leftW, 0);

        float rightW = Math.Max(180f, innerW - leftW - 26f);
        int compactCols = rightW >= 960f ? 4 : rightW >= 620f ? 3 : 2;
        foreach (var sec in typeSections) sec.CompactGrid.Columns = compactCols;
        flatSection.CompactGrid.Columns = compactCols;

        // Higher-density 6-column target scale (~30% smaller than old 4-column tiles) so 2.5-3 rows fit at once.
        int targetCols = rightW >= 960f ? 6 : rightW >= 740f ? 5 : rightW >= 520f ? 4 : 3;
        float slotW = (rightW - 24f - (targetCols - 1) * 9f) / targetCols;
        float nextScale = Math.Clamp((slotW - 4f) / 300f, 0.38f, 0.52f);
        if (Math.Abs(nextScale - deckCardScale) > 0.01f) {
            deckCardScale = nextScale;
            foreach (var sec in typeSections) sec.SetCardScale(deckCardScale);
            flatSection.SetCardScale(deckCardScale);
        }

        modalPanel.Size = new Vector2(modalW, modalH);
        modalPanel.Position = new Vector2((viewport.X - modalW) * 0.5f, (viewport.Y - modalH) * 0.5f);
    }

    private static int TypeOrder(CardType type) => HudStyle.CardTypeGroupIndex(type);
    private static Color TypeColor(int index) => HudStyle.CardTypeGroupColor(index);
    private static string TypeLabel(int index, bool ko) => HudStyle.CardTypeGroupLabel(index, ko);

    private static int RarityOrder(CardRarity rarity) => rarity switch {
        CardRarity.Ancient => 0,
        CardRarity.Rare => 1,
        CardRarity.Uncommon => 2,
        CardRarity.Common => 3,
        CardRarity.Basic => 4,
        _ => 5
    };

    public void Dispose() {
        Close();
        foreach (var sec in typeSections) sec.Dispose();
        flatSection.Dispose();
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.QueueFree();
    }
}
