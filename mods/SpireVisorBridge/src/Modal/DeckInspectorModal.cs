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
                var gold = HudStyle.Gold.Lightened(.18f);
                float arm = Math.Min(22f, Math.Min(r.Size.X, r.Size.Y) * 0.16f);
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
            countBadge.Position = new Vector2(-4f, 4f);
            countBadge.AddThemeStyleboxOverride("normal", HudSkins.OctaChip(new Color("#2d2010f0"), 7, 2));
            countBadge.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.2f));
            countBadge.AddThemeFontSizeOverride("font_size", 14);
            Box.AddChild(countBadge);

            Box.MouseEntered += () => {
                hoverRim.Visible = true;
                hoverRim.QueueRedraw();
                // Large native cards are already fully readable; only show hover preview when using tiny fallback tiles.
                if (fallback.Visible && Card != null) preview.Show(Card, Pile, Box, placement, Ko, edgeAnchor);
            };
            Box.MouseExited += () => {
                hoverRim.Visible = false;
                if (fallback.Visible && Card != null) preview.Hide(Card);
            };
        }

        public void SetScale(float scale) {
            if (Math.Abs(cardScale - scale) < 0.005f) return;
            cardScale = scale;
            Vector2 slotSize = new(MathF.Round(300f * scale) + 4f, MathF.Round(422f * scale) + 4f);
            Box.CustomMinimumSize = slotSize;
            Box.Size = slotSize;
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

    // Reusable section (either one Type group with color header + rule, or the headerless flat container for Cost/Rarity/Alpha).
    private sealed class CardSection : IDisposable {
        public readonly VBoxContainer Root = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly HBoxContainer HeaderRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly ColorRect AccentPip = new() { CustomMinimumSize = new Vector2(4, 16), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label HeaderLabel = HudStyle.OutlinedLabel(true, 2);
        public readonly ColorRect Rule = new() { CustomMinimumSize = new Vector2(20, 1), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly HFlowContainer CardGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly GridContainer ListGrid = new() { Columns = 3, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly List<NativeCardTile> CardPool = new();
        public readonly List<CardRowView> ListPool = new();

        public CardSection(bool withHeader) {
            Root.AddThemeConstantOverride("separation", 8);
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
            CardGrid.AddThemeConstantOverride("h_separation", 12);
            CardGrid.AddThemeConstantOverride("v_separation", 12);
            ListGrid.AddThemeConstantOverride("h_separation", 7);
            ListGrid.AddThemeConstantOverride("v_separation", 5);
            Root.AddChild(CardGrid);
            Root.AddChild(ListGrid);
        }

        public void SetHeader(string text, Color color) {
            HudStyle.SetText(HeaderLabel, text);
            HeaderLabel.AddThemeColorOverride("font_color", color);
            AccentPip.Color = color;
            Rule.Color = new Color(color.R, color.G, color.B, 0.32f);
        }

        public void SetFontSize(int size) {
            int sub = Math.Max(11, size - 1);
            int micro = Math.Max(10, size - 2);
            HeaderLabel.AddThemeFontSizeOverride("font_size", size);
            foreach (var row in ListPool) {
                row.Cost.AddThemeFontSizeOverride("font_size", micro);
                row.StarCost.AddThemeFontSizeOverride("font_size", micro);
                row.Title.AddThemeFontSizeOverride("font_size", sub);
                row.Count.AddThemeFontSizeOverride("font_size", sub);
            }
        }

        public void SetCardScale(float scale) {
            foreach (var tile in CardPool) tile.SetScale(scale);
        }

        public void Render(
            IReadOnlyList<DeckEntry> entries,
            PileType pileType,
            bool useCompactList,
            float cardScale,
            int fontSize,
            string characterId,
            bool ko,
            CardHoverPreview preview,
            Control edgeAnchor) {
            CardGrid.Visible = !useCompactList;
            ListGrid.Visible = useCompactList;
            if (!useCompactList) {
                while (CardPool.Count < entries.Count) {
                    var tile = new NativeCardTile(preview, CardHoverPreview.Placement.Left, cardScale, edgeAnchor);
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
            } else {
                var energyIconTex = HudIcons.Energy(characterId);
                int sub = Math.Max(11, fontSize - 1);
                int micro = Math.Max(10, fontSize - 2);
                while (ListPool.Count < entries.Count) {
                    var row = new CardRowView(preview, PileType.Deck, CardHoverPreview.Placement.Left, edgeAnchor,
                        minHeight: 30f, costIconSize: 15, artAlpha: 0.28f, padLeft: 7, padRight: 7, separation: 4);
                    row.Cost.AddThemeFontSizeOverride("font_size", micro);
                    row.StarCost.AddThemeFontSizeOverride("font_size", micro);
                    row.Title.AddThemeFontSizeOverride("font_size", sub);
                    row.Count.AddThemeFontSizeOverride("font_size", sub);
                    ListGrid.AddChild(row.Box);
                    ListPool.Add(row);
                }
                for (int i = 0; i < ListPool.Count; i++) {
                    var row = ListPool[i];
                    row.Box.Visible = i < entries.Count;
                    if (!row.Box.Visible) { row.Card = null; continue; }
                    var e = entries[i];
                    row.Bind(e.Sample, pileType, e.Title, e.Upgrade, e.EnergyCost, e.StarCost, e.Count,
                        HudStyle.CardTypeColor(e.Sample.Type), HudStyle.StsCream, energyIconTex, ko);
                }
            }
        }

        public void Dispose() {
            foreach (var tile in CardPool) tile.Dispose();
            CardPool.Clear();
            ListPool.Clear();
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

    private enum DeckPileTab { Deck, Draw, Discard, Exhaust }
    private enum DeckSortMode { Type, Cost, Rarity, Alpha }

    private static readonly StyleBox TabNormal = HudSkins.SwitcherTab(false, false, 12, 5);
    private static readonly StyleBox TabHover = HudSkins.SwitcherTab(false, true, 12, 5);
    private static readonly StyleBox TabActive = HudSkins.SwitcherTab(true, false, 12, 5);

    private static readonly StyleBox SortNormal = HudSkins.TabOnBarNormal(9, 4);
    private static readonly StyleBox SortHover = HudSkins.TabOnBarHover(9, 4);
    private static readonly StyleBox SortActive = HudSkins.TabOnBarActive(9, 4);

    private static readonly StyleBox SelfBadgeStyle = HudStyle.Chip(new Color("#3b2a12f0"), HudStyle.Gold, 7, 1, 4, 1);
    private static readonly StyleBox HandBarNormal = HudSkins.ButtonNormal(12, 5);
    private static readonly StyleBox HandBarHover = HudSkins.ButtonHover(12, 5);

    private static readonly StyleBox ModalPowerBuff = HudSkins.OctaChip(new Color("#163228ea"), 8, 3);
    private static readonly StyleBox ModalPowerDebuff = HudSkins.OctaChip(new Color("#3b1a1dea"), 8, 3);
    private static readonly StyleBox ModalPowerNeutral = HudSkins.OctaChip(new Color("#16252eea"), 8, 3);
    private static readonly Dictionary<CardType, StyleBoxFlat> HandTileStyles = new();

    private static StyleBoxFlat HandTileStyle(CardType type) {
        if (!HandTileStyles.TryGetValue(type, out var sb)) {
            sb = HudStyle.Chip(new Color("#14222ce8"), HudStyle.CardTypeColor(type), 4, 4, 6, 2);
            HandTileStyles[type] = sb;
        }
        return sb;
    }

    // Persist user viewing preferences across screens within the same session
    private static DeckSortMode savedSort = DeckSortMode.Type;
    private static bool savedCompactList;
    private static bool savedSelfHandExpanded;
    private static bool savedAllyHandExpanded = true;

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

    // Right column: Collapsible Hand strip (hidden out of combat) + Clean Toolbar + Grouped/Flat Deck Viewer
    private readonly VBoxContainer rightCol = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly VBoxContainer handSection = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Button handToggleBtn = new() {
        Alignment = HorizontalAlignment.Left,
        FocusMode = Control.FocusModeEnum.None,
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };
    private readonly ScrollContainer handScroll = new() { VerticalScrollMode = ScrollContainer.ScrollMode.Disabled, HorizontalScrollMode = ScrollContainer.ScrollMode.Auto };
    private readonly HBoxContainer handRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label handEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<NativeCardTile> handPool = new();
    private readonly Control handSeparator = HudSkins.MakeDivider(8f, 0.58f);

    private readonly Control deckToolbarWrap = new() { CustomMinimumSize = new Vector2(0, 42), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer pileTabsRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckOnlyBadge = HudStyle.OutlinedLabel(true, 2);
    private readonly (DeckPileTab Tab, Button Btn)[] pileTabButtons;
    private readonly (DeckSortMode Sort, Button Btn)[] sortButtons;
    private readonly Button viewToggleBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    private readonly HBoxContainer deckMetaRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckStatsLabel = HudStyle.OutlinedLabel(false, 2);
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
    private float deckCardScale = 0.60f;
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
            (DeckPileTab.Deck, MakeToolbarBtn()),
            (DeckPileTab.Draw, MakeToolbarBtn()),
            (DeckPileTab.Discard, MakeToolbarBtn()),
            (DeckPileTab.Exhaust, MakeToolbarBtn()),
        };
        sortButtons = new[] {
            (DeckSortMode.Type, MakeToolbarBtn()),
            (DeckSortMode.Cost, MakeToolbarBtn()),
            (DeckSortMode.Rarity, MakeToolbarBtn()),
            (DeckSortMode.Alpha, MakeToolbarBtn()),
        };
        for (int i = 0; i < typeSections.Length; i++) typeSections[i] = new CardSection(withHeader: true);

        BuildModal();
        hudRoot.AddChild(modalBackdrop);
        SetFontSize(fontSize);
    }

    private static Button MakeToolbarBtn() {
        var btn = new Button {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        btn.AddThemeStyleboxOverride("normal", SortNormal);
        btn.AddThemeStyleboxOverride("hover", SortHover);
        btn.AddThemeStyleboxOverride("pressed", SortActive);
        btn.AddThemeColorOverride("font_color", HudStyle.StsCream);
        btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold.Lightened(.18f));
        btn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        btn.AddThemeConstantOverride("outline_size", 3);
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

        // Top Header: Portrait Medallion + Name + Switcher Plaques + Vitals + Native Deck + Close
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

        HudSkins.StyleButton(modalCloseBtn, 10, 5);
        HudIcons.SetButtonIcon(modalCloseBtn, HudIcons.CloseX, 13);
        modalCloseBtn.Pressed += Close;
        header.AddChild(modalCloseBtn);
        rootCol.AddChild(header);

        rootCol.AddChild(HudSkins.MakeDivider(10f, 0.85f));

        // Main Split: Left Recessed Folio (Powers + Relics + Potions + Official Back Banner) | Right (Hand + Deck Gallery)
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

        // Collapsible Hand section (collapsed by default for self, expanded for allies, hidden out of combat)
        handSection.AddThemeConstantOverride("separation", 6);
        handToggleBtn.AddThemeStyleboxOverride("normal", HandBarNormal);
        handToggleBtn.AddThemeStyleboxOverride("hover", HandBarHover);
        handToggleBtn.AddThemeStyleboxOverride("pressed", HandBarHover);
        handToggleBtn.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.15f));
        handToggleBtn.AddThemeColorOverride("font_hover_color", StsCream);
        handToggleBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        handToggleBtn.AddThemeConstantOverride("outline_size", 2);
        handToggleBtn.Pressed += ToggleHandSection;
        handSection.AddChild(handToggleBtn);
        handRow.AddThemeConstantOverride("separation", 8);
        handScroll.AddChild(handRow);
        handSection.AddChild(handScroll);
        handEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        handEmpty.Visible = false;
        handSection.AddChild(handEmpty);
        rightCol.AddChild(handSection);
        rightCol.AddChild(handSeparator);

        // Toolbar: Official STS2 color_tab_bar tinted into our dark slate-bronze world + seamless text tabs
        if (HudIcons.ColorTabBar is { } tabBarTex) {
            var deckToolbarBg = new TextureRect {
                ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
                StretchMode = TextureRect.StretchModeEnum.Scale,
                MouseFilter = Control.MouseFilterEnum.Ignore
            };
            HudIcons.SetTexture(deckToolbarBg, tabBarTex);
            deckToolbarBg.Modulate = new Color(0.44f, 0.56f, 0.64f, 0.92f);
            deckToolbarBg.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            deckToolbarWrap.AddChild(deckToolbarBg);
        }
        var barHBox = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        barHBox.OffsetLeft = 14; barHBox.OffsetRight = -14;
        barHBox.OffsetTop = 4; barHBox.OffsetBottom = -4;
        barHBox.AddThemeConstantOverride("separation", 8);
        deckToolbarWrap.AddChild(barHBox);

        pileTabsRow.AddThemeConstantOverride("separation", 4);
        foreach (var (tab, btn) in pileTabButtons) {
            var captured = tab;
            btn.Pressed += () => {
                if (activePileTab == captured) return;
                activePileTab = captured;
                deckScroll.ScrollVertical = 0;
                preview.Hide();
                SyncModal(lastKo);
            };
            pileTabsRow.AddChild(btn);
        }
        barHBox.AddChild(pileTabsRow);

        deckOnlyBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        deckOnlyBadge.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.18f));
        deckOnlyBadge.Visible = false;
        barHBox.AddChild(deckOnlyBadge);

        var flexSpacer = new Control { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.AddChild(flexSpacer);

        var sortRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        sortRow.AddThemeConstantOverride("separation", 2);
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

        viewToggleBtn.AddThemeStyleboxOverride("normal", SortNormal);
        viewToggleBtn.AddThemeStyleboxOverride("hover", SortHover);
        viewToggleBtn.AddThemeStyleboxOverride("pressed", SortActive);
        viewToggleBtn.AddThemeColorOverride("font_color", HudStyle.StsCream);
        viewToggleBtn.Pressed += () => {
            savedCompactList = !savedCompactList;
            deckScroll.ScrollVertical = 0;
            preview.Hide();
            SyncModal(lastKo);
        };
        barHBox.AddChild(viewToggleBtn);
        rightCol.AddChild(deckToolbarWrap);

        // Deck composition summary + ratio bar
        deckMetaRow.AddThemeConstantOverride("separation", 12);
        deckStatsLabel.AddThemeColorOverride("font_color", StsCream.Darkened(.1f));
        deckMetaRow.AddChild(deckStatsLabel);
        deckMetaRow.AddChild(deckRatioBar);
        rightCol.AddChild(deckMetaRow);

        // Card collection scroll area (Type-grouped sections or Flat sorted view)
        deckScrollBody.AddThemeConstantOverride("separation", 14);
        foreach (var sec in typeSections) deckScrollBody.AddChild(sec.Root);
        deckScrollBody.AddChild(flatSection.Root);
        deckScroll.AddChild(deckScrollBody);
        rightCol.AddChild(deckScroll);

        deckEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        deckEmpty.Visible = false;
        rightCol.AddChild(deckEmpty);
    }

    private void ToggleHandSection() {
        if (selectedPlayerId is not ulong id || !latestSnapshots.TryGetValue(id, out var player)) return;
        if (player.IsSelf) savedSelfHandExpanded = !savedSelfHandExpanded;
        else savedAllyHandExpanded = !savedAllyHandExpanded;
        preview.Hide();
        SyncModal(lastKo);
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
        handToggleBtn.AddThemeFontSizeOverride("font_size", sub);
        handEmpty.AddThemeFontSizeOverride("font_size", sub);
        powerHeading.AddThemeFontSizeOverride("font_size", head);
        powerEmpty.AddThemeFontSizeOverride("font_size", sub);
        relicHeading.AddThemeFontSizeOverride("font_size", head);
        relicEmpty.AddThemeFontSizeOverride("font_size", sub);
        potionHeading.AddThemeFontSizeOverride("font_size", head);
        potionEmpty.AddThemeFontSizeOverride("font_size", sub);
        deckOnlyBadge.AddThemeFontSizeOverride("font_size", fontSize);
        deckStatsLabel.AddThemeFontSizeOverride("font_size", sub);
        deckEmpty.AddThemeFontSizeOverride("font_size", sub);
        foreach (var (_, b) in pileTabButtons) b.AddThemeFontSizeOverride("font_size", micro);
        foreach (var (_, b) in sortButtons) b.AddThemeFontSizeOverride("font_size", micro);
        viewToggleBtn.AddThemeFontSizeOverride("font_size", micro);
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

        // Switcher bar (only shown in multiplayer when 2+ players exist)
        bool showSwitcher = orderedIds.Count > 1;
        switcherBar.Visible = showSwitcher;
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
        modalCloseBtn.Text = ko ? "닫기" : "Close";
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

        // Right column Top: Collapsible Hand strip (hidden out of combat, collapsed by default for self)
        handSection.Visible = player.HasCombatState;
        handSeparator.Visible = player.HasCombatState;
        if (player.HasCombatState) {
            var hand = player.Hand;
            bool expanded = player.IsSelf ? savedSelfHandExpanded : savedAllyHandExpanded;
            HudIcons.SetButtonIcon(handToggleBtn, expanded ? HudIcons.ChevronDown : HudIcons.ChevronRight, 13);
            handToggleBtn.Text = expanded
                ? (ko ? $"현재 손패 ({hand.Count})" : $"Current Hand ({hand.Count})")
                : (ko ? $"현재 손패 ({hand.Count})  ·  클릭해서 펼치기" : $"Current Hand ({hand.Count})  ·  Click to expand");

            handScroll.Visible = expanded && hand.Count > 0;
            handEmpty.Visible = expanded && hand.Count == 0;
            if (handEmpty.Visible) HudStyle.SetText(handEmpty, ko ? "현재 손에 들고 있는 카드가 없습니다." : "No cards in hand.");
            if (expanded && hand.Count > 0) {
                float handScale = 0.42f;
                handScroll.CustomMinimumSize = new Vector2(0, MathF.Round(422f * handScale) + 18f);
                while (handPool.Count < hand.Count) {
                    var tile = new NativeCardTile(preview, CardHoverPreview.Placement.Below, handScale);
                    handRow.AddChild(tile.Box);
                    handPool.Add(tile);
                }
                for (int i = 0; i < handPool.Count; i++) {
                    var tile = handPool[i];
                    tile.Box.Visible = i < hand.Count;
                    if (!tile.Box.Visible) { tile.Card = null; continue; }
                    tile.SetScale(handScale);
                    tile.Bind(hand[i], PileType.Hand, 1, ko);
                }
            }
        }

        // Right column Toolbar: Pile Tabs (combat only) + Sort + View Toggle
        DeckPileTab effectiveTab = player.HasCombatState ? activePileTab : DeckPileTab.Deck;
        pileTabsRow.Visible = player.HasCombatState;
        deckOnlyBadge.Visible = !player.HasCombatState;
        if (player.HasCombatState) {
            foreach (var (tab, btn) in pileTabButtons) {
                int cnt = tab switch {
                    DeckPileTab.Deck => player.Deck.Count,
                    DeckPileTab.Draw => player.DrawCards.Count,
                    DeckPileTab.Discard => player.DiscardCards.Count,
                    DeckPileTab.Exhaust => player.ExhaustCards.Count,
                    _ => 0
                };
                btn.Text = tab switch {
                    DeckPileTab.Deck => ko ? $"전체 덱 ({cnt})" : $"Deck ({cnt})",
                    DeckPileTab.Draw => ko ? $"뽑을 ({cnt})" : $"Draw ({cnt})",
                    DeckPileTab.Discard => ko ? $"버린 ({cnt})" : $"Discard ({cnt})",
                    DeckPileTab.Exhaust => ko ? $"소멸 ({cnt})" : $"Exhaust ({cnt})",
                    _ => ""
                };
                bool active = effectiveTab == tab;
                btn.AddThemeStyleboxOverride("normal", active ? SortActive : SortNormal);
                btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.15f) : HudStyle.Ink);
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
            btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);
        }
        HudIcons.SetButtonIcon(viewToggleBtn, savedCompactList ? HudIcons.ViewGrid : HudIcons.ViewList, 14);
        viewToggleBtn.Text = "";
        viewToggleBtn.TooltipText = savedCompactList
            ? (ko ? "공식 카드 그리드로 보기" : "Switch to STS2 card grid")
            : (ko ? "컴팩트 리스트로 보기" : "Switch to compact list");

        var (activeCards, activePileType) = effectiveTab switch {
            DeckPileTab.Draw => (player.DrawCards, PileType.Draw),
            DeckPileTab.Discard => (player.DiscardCards, PileType.Discard),
            DeckPileTab.Exhaust => (player.ExhaustCards, PileType.Exhaust),
            _ => (player.Deck, PileType.Deck)
        };

        // Deck composition stats + ratio bar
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
        string avgStr = costCnt > 0 ? $"{costSum / (double)costCnt:0.0}" : "-";
        HudStyle.SetText(deckStatsLabel, ko
            ? $"파워 {nPwr} · 공격 {nAtk} · 스킬 {nSkl}" + (nOth > 0 ? $" · 기타 {nOth}" : "") + $"   |   평균 비용 {avgStr}"
            : $"Power {nPwr} · Attack {nAtk} · Skill {nSkl}" + (nOth > 0 ? $" · Other {nOth}" : "") + $"   |   Avg Cost {avgStr}");
        deckRatioBar.SetCounts(nAtk, nSkl, nPwr, nOth);

        var grouped = activeCards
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
                sec.Render(list, activePileType, savedCompactList, deckCardScale, fontSize, player.CharacterId, ko, preview, deckScroll);
            }
        } else {
            foreach (var sec in typeSections) sec.Root.Visible = false;
            flatSection.Root.Visible = entries.Count > 0;
            if (entries.Count > 0)
                flatSection.Render(entries, activePileType, savedCompactList, deckCardScale, fontSize, player.CharacterId, ko, preview, deckScroll);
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

        float leftW = Math.Clamp(innerW * 0.25f, Math.Min(180f, innerW * 0.35f), 340f);
        leftCol.CustomMinimumSize = new Vector2(leftW, 0);

        float rightW = Math.Max(180f, innerW - leftW - 26f);
        int listCols = rightW >= 640f ? 3 : 2;
        foreach (var sec in typeSections) sec.ListGrid.Columns = listCols;
        flatSection.ListGrid.Columns = listCols;

        // Generous 4-column target scale for effortless readability without hovering every card
        int targetCols = rightW >= 780f ? 4 : rightW >= 520f ? 3 : 2;
        float slotW = (rightW - 28f - (targetCols - 1) * 12f) / targetCols;
        float nextScale = Math.Clamp((slotW - 4f) / 300f, 0.50f, 0.68f);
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
        foreach (var tile in handPool) tile.Dispose();
        handPool.Clear();
        foreach (var sec in typeSections) sec.Dispose();
        flatSection.Dispose();
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.QueueFree();
    }
}
