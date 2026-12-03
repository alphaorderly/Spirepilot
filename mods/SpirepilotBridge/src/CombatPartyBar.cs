using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

// Top-center vertical 1-column multiplayer roster + full-screen ally inspection modal:
// - Roster: single sleek panel with 1 aligned row per ally ([Avatar+✓] Name ♥HP 🛡Block ⚡E ★S [Powers] [Hand N ▸]).
// - Modal (on row/button click): full-screen dark backdrop + wide dashboard showing Hand, Powers, Relics, Potions,
//   and multi-column Full Deck all at once, with top switcher pills for instant party member switching.
internal sealed class CombatPartyBar : IDisposable {
    private sealed class PowerCell {
        public readonly PanelContainer Box = new() { CustomMinimumSize = new Vector2(20, 20), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            CustomMinimumSize = new Vector2(16, 16),
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Amount = HudStyle.OutlinedLabel(true, 3);
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Iron;

        public PowerCell(InfoHoverTooltip tooltip) {
            var wrap = new Control { CustomMinimumSize = new Vector2(16, 16), MouseFilter = Control.MouseFilterEnum.Ignore };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            wrap.AddChild(Icon);
            Amount.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            Amount.GrowHorizontal = Control.GrowDirection.Begin;
            Amount.GrowVertical = Control.GrowDirection.Begin;
            Amount.HorizontalAlignment = HorizontalAlignment.Right;
            Amount.AddThemeFontSizeOverride("font_size", 10);
            wrap.AddChild(Amount);
            Box.AddChild(wrap);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false);
            };
            Box.MouseExited += () => tooltip.Hide(this);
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

    private sealed class HandTile {
        public readonly PanelContainer Box = new() { CustomMinimumSize = new Vector2(92, 114), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Title = HudStyle.OutlinedLabel(true, 2);
        public readonly Label FallbackGlyph = HudStyle.OutlinedLabel(true, 2);
        public CardModel? Card;
        public bool Ko;

        public HandTile(CardHoverPreview preview) {
            var col = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            col.AddThemeConstantOverride("separation", 3);
            Box.AddChild(col);

            var artWrap = new Control { CustomMinimumSize = new Vector2(84, 82), ClipContents = true, MouseFilter = Control.MouseFilterEnum.Ignore };
            Art.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            artWrap.AddChild(Art);

            FallbackGlyph.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            FallbackGlyph.HorizontalAlignment = HorizontalAlignment.Center;
            FallbackGlyph.VerticalAlignment = VerticalAlignment.Center;
            FallbackGlyph.AddThemeFontSizeOverride("font_size", 18);
            FallbackGlyph.AddThemeColorOverride("font_color", HudStyle.Muted);
            artWrap.AddChild(FallbackGlyph);

            Cost.Position = new Vector2(3, 2);
            Cost.AddThemeFontSizeOverride("font_size", 12);
            Cost.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0c141ae8"), HudStyle.Gold, 5, 1, 5, 1));
            artWrap.AddChild(Cost);
            col.AddChild(artWrap);

            Title.HorizontalAlignment = HorizontalAlignment.Center;
            Title.ClipText = true;
            Title.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Title.CustomMinimumSize = new Vector2(84, 0);
            col.AddChild(Title);

            Box.MouseEntered += () => { if (Card != null) preview.Show(Card, PileType.Hand, Box, CardHoverPreview.Placement.Below, Ko); };
            Box.MouseExited += () => { if (Card != null) preview.Hide(Card); };
        }
    }

    private sealed class ItemCell {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(44, 44), MouseFilter = Control.MouseFilterEnum.Stop };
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

        public ItemCell(InfoHoverTooltip tooltip) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 8 || s.Y < 8) return;
                Box.DrawRect(new Rect2(Vector2.Zero, s), new Color("#101b22cc"));
                Color border = HaloColor.A > 0.01f ? HaloColor : HudStyle.StsRim;
                Box.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), border, false, HaloColor.A > 0.01f ? 2f : 1f);
            };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Icon.OffsetLeft = 4; Icon.OffsetTop = 4; Icon.OffsetRight = -4; Icon.OffsetBottom = -4;
            Box.AddChild(Icon);

            Counter.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            Counter.GrowHorizontal = Control.GrowDirection.Begin;
            Counter.GrowVertical = Control.GrowDirection.Begin;
            Counter.HorizontalAlignment = HorizontalAlignment.Right;
            Counter.AddThemeFontSizeOverride("font_size", 12);
            Counter.AddThemeColorOverride("font_color", HudStyle.Ink);
            Box.AddChild(Counter);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private sealed class DeckRow {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(0, 26), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, ClipContents = true, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, 0.24f)
        };
        public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Title = HudStyle.OutlinedLabel(false, 2);
        public readonly Label Count = HudStyle.OutlinedLabel(true, 2);
        public readonly Control Overlay = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public Color Accent = HudStyle.Iron;
        public bool Hovered;
        public CardModel? Card;
        public bool Ko;

        public DeckRow(CardHoverPreview preview, Control edgeAnchor) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 10 || s.Y < 8) return;
                Box.DrawRect(new Rect2(Vector2.Zero, s), Hovered ? new Color("#213542eb") : new Color("#14222bd8"));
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
                Overlay.DrawRect(new Rect2(0, 0, 3f, s.Y), Accent);
                Overlay.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), Hovered ? HudStyle.Gold : HudStyle.StsBorder, false, Hovered ? 1.5f : 1f);
            };
            Box.AddChild(Overlay);

            var content = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            content.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            content.OffsetLeft = 6; content.OffsetRight = -5;
            content.OffsetTop = 1; content.OffsetBottom = -1;
            content.AddThemeConstantOverride("separation", 5);
            Box.AddChild(content);

            Cost.CustomMinimumSize = new Vector2(20, 18);
            Cost.HorizontalAlignment = HorizontalAlignment.Center;
            Cost.VerticalAlignment = VerticalAlignment.Center;
            Cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Cost.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 3, 0, 8, 1));
            content.AddChild(Cost);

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
                if (Card != null) preview.Show(Card, PileType.Deck, Box, CardHoverPreview.Placement.Left, Ko, edgeAnchor);
            };
            Box.MouseExited += () => {
                Hovered = false;
                Box.QueueRedraw();
                Overlay.QueueRedraw();
                if (Card != null) preview.Hide(Card);
            };
        }
    }

    private sealed class AllyRow {
        private static readonly StyleBoxFlat NormalRow = HudStyle.Chip(new Color("#14232cd8"), HudStyle.StsBorder, 7, 3, 5, 1);
        private static readonly StyleBoxFlat ReadyRow = HudStyle.Chip(new Color("#142728df"), HudStyle.Positive.Darkened(.18f), 7, 3, 5, 1);
        private static readonly StyleBoxFlat HighlightRow = HudStyle.Chip(new Color("#233b49ee"), HudStyle.Gold.Lightened(.15f), 7, 3, 5, 1);
        private static readonly StyleBoxFlat SelectedRow = HudStyle.Chip(new Color("#263d4bf5"), HudStyle.Gold, 7, 3, 5, 2);

        private static readonly StyleBoxFlat BtnNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 7, 1, 5, 1);
        private static readonly StyleBoxFlat BtnHover = HudStyle.Chip(new Color("#223a47ee"), HudStyle.Gold, 7, 1, 5, 1);
        private static readonly StyleBoxFlat BtnOpen = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 7, 1, 5, 1);

        public readonly PanelContainer Panel = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Portrait = new() {
            CustomMinimumSize = new Vector2(20, 20),
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label ReadyMark = HudStyle.OutlinedLabel(true, 3);
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Hp = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Block = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Energy = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Stars = HudStyle.OutlinedLabel(true, 2);
        public readonly HBoxContainer Powers = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label MorePowers = HudStyle.OutlinedLabel(true, 2);
        public readonly List<PowerCell> PowerPool = new();
        public readonly Button InspectBtn = new() {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            CustomMinimumSize = new Vector2(56, 22),
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public Player? Player;
        public string DisplayName = "";
        private bool ready;
        private bool highlighted;
        private bool selected;
        private (bool Ready, bool Highlighted, bool Selected)? appliedStyle;

        public AllyRow(ulong id, string name, Texture2D? icon, Action<ulong> onOpen) {
            DisplayName = name;
            Panel.MouseDefaultCursorShape = Control.CursorShape.PointingHand;
            Panel.AddThemeStyleboxOverride("panel", NormalRow);
            Panel.GuiInput += ev => {
                if (ev is InputEventMouseButton { Pressed: true, ButtonIndex: MouseButton.Left }) {
                    onOpen(id);
                    Panel.AcceptEvent();
                }
            };

            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 7);
            Panel.AddChild(row);

            var avatar = new Control { CustomMinimumSize = new Vector2(20, 20), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
            Portrait.Texture = icon;
            Portrait.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            avatar.AddChild(Portrait);
            ReadyMark.Text = "✓";
            ReadyMark.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            ReadyMark.GrowHorizontal = Control.GrowDirection.Begin;
            ReadyMark.GrowVertical = Control.GrowDirection.Begin;
            ReadyMark.AddThemeFontSizeOverride("font_size", 11);
            ReadyMark.AddThemeColorOverride("font_color", HudStyle.Positive);
            ReadyMark.Visible = false;
            avatar.AddChild(ReadyMark);
            row.AddChild(avatar);

            Name.Text = name;
            Name.CustomMinimumSize = new Vector2(108, 0);
            Name.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Name.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Name.ClipText = true;
            Name.AddThemeColorOverride("font_color", HudStyle.Ink);
            row.AddChild(Name);

            Hp.CustomMinimumSize = new Vector2(62, 0);
            Hp.HorizontalAlignment = HorizontalAlignment.Right;
            Hp.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Hp.AddThemeColorOverride("font_color", HudStyle.Ink);
            row.AddChild(Hp);

            Block.CustomMinimumSize = new Vector2(40, 0);
            Block.HorizontalAlignment = HorizontalAlignment.Right;
            Block.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Block.AddThemeColorOverride("font_color", HudStyle.Block);
            row.AddChild(Block);

            Energy.CustomMinimumSize = new Vector2(42, 0);
            Energy.HorizontalAlignment = HorizontalAlignment.Right;
            Energy.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Energy.AddThemeColorOverride("font_color", HudStyle.Gold);
            row.AddChild(Energy);

            Stars.CustomMinimumSize = new Vector2(26, 0);
            Stars.HorizontalAlignment = HorizontalAlignment.Right;
            Stars.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Stars.AddThemeColorOverride("font_color", HudStyle.Star);
            row.AddChild(Stars);

            Powers.AddThemeConstantOverride("separation", 2);
            Powers.CustomMinimumSize = new Vector2(88, 20);
            Powers.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            row.AddChild(Powers);

            MorePowers.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            MorePowers.AddThemeColorOverride("font_color", HudStyle.Muted);
            MorePowers.Visible = false;
            Powers.AddChild(MorePowers);

            InspectBtn.AddThemeStyleboxOverride("normal", BtnNormal);
            InspectBtn.AddThemeStyleboxOverride("hover", BtnHover);
            InspectBtn.AddThemeStyleboxOverride("pressed", BtnOpen);
            InspectBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            InspectBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            InspectBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
            InspectBtn.Pressed += () => onOpen(id);
            row.AddChild(InspectBtn);
        }

        public void SetReady(bool value) {
            ready = value;
            ApplyStyle();
        }

        public void SetHighlighted(bool value) {
            highlighted = value;
            ApplyStyle();
        }

        public void SetSelected(bool value) {
            selected = value;
            ApplyStyle();
        }

        private void ApplyStyle() {
            var next = (ready, highlighted, selected);
            if (appliedStyle == next) return;
            appliedStyle = next;
            Panel.AddThemeStyleboxOverride("panel",
                selected ? SelectedRow : highlighted ? HighlightRow : ready ? ReadyRow : NormalRow);
            Name.AddThemeColorOverride("font_color", selected || highlighted ? HudStyle.Gold.Lightened(.2f) : HudStyle.Ink);
            InspectBtn.AddThemeStyleboxOverride("normal", selected ? BtnOpen : BtnNormal);
            InspectBtn.AddThemeColorOverride("font_color", selected ? HudStyle.Gold : HudStyle.Ink);
        }

        public void SetFontSize(int size) {
            int s = Math.Max(11, size - 2);
            Name.AddThemeFontSizeOverride("font_size", s);
            Hp.AddThemeFontSizeOverride("font_size", s);
            Block.AddThemeFontSizeOverride("font_size", s);
            Energy.AddThemeFontSizeOverride("font_size", s);
            Stars.AddThemeFontSizeOverride("font_size", s);
            MorePowers.AddThemeFontSizeOverride("font_size", Math.Max(10, size - 3));
            InspectBtn.AddThemeFontSizeOverride("font_size", Math.Max(10, size - 3));
        }
    }

    private sealed class SwitcherPill {
        public readonly Button Btn = new() {
            FocusMode = Control.FocusModeEnum.None,
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };
        public ulong AllyId;
    }

    internal sealed record PowerSnapshot(Texture2D? Icon, string Title, string Description, int Amount, PowerType Type);
    internal sealed record RelicSnapshot(Texture2D? Icon, string Title, string Description, bool ShowCounter, int Amount, RelicStatus Status, bool Used);
    internal sealed record PotionSnapshot(Texture2D? Icon, string Title, string Description);
    internal sealed record AllySnapshot(
        ulong Id, Player? Player, string Name, Texture2D? CharacterIcon, bool Ready,
        int Hp, int MaxHp, int Block, bool HasCombatState, int Energy, int MaxEnergy,
        bool ShowStars, int Stars, PowerSnapshot[] Powers, IReadOnlyList<CardModel> Hand,
        RelicSnapshot[] Relics, PotionSnapshot[] Potions, int PotionCapacity,
        IReadOnlyList<CardModel> Deck, CardPile? DeckPile, int DrawCount, int DiscardCount);

    private readonly record struct DeckEntry(
        string Id, string Title, int Upgrade, string CostText, int TypeOrder, int EnergySort, int StarSort,
        int Count, CardModel Sample);

    private static readonly StyleBoxFlat TabNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 10, 4, 6, 1);
    private static readonly StyleBoxFlat TabHover = HudStyle.Chip(new Color("#223a47ee"), HudStyle.Gold, 10, 4, 6, 1);
    private static readonly StyleBoxFlat TabActive = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 10, 4, 6, 2);

    private readonly Control hudRoot;
    private readonly PanelContainer rosterPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop, Visible = false };
    private readonly VBoxContainer rosterList = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    // Full-screen inspection modal (dark dimmed backdrop + wide centered dashboard)
    private readonly ColorRect modalBackdrop = new() {
        Color = new Color(0.03f, 0.05f, 0.07f, 0.78f),
        MouseFilter = Control.MouseFilterEnum.Stop,
        ZIndex = 100,
        Visible = false
    };
    private readonly PanelContainer modalPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly HBoxContainer switcherBar = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<SwitcherPill> switcherPool = new();
    private readonly Label modalVitals = HudStyle.OutlinedLabel(true, 2);
    private readonly Button modalNativeDeckBtn = new() { FocusMode = Control.FocusModeEnum.None, Visible = false, MouseDefaultCursorShape = Control.CursorShape.PointingHand };
    private readonly Button modalCloseBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    private readonly Label handHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly HFlowContainer handGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label handEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<HandTile> handPool = new();

    private readonly VBoxContainer leftCol = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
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

    private readonly VBoxContainer rightCol = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly ScrollContainer deckScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill };
    private readonly GridContainer deckGrid = new() { Columns = 3, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<DeckRow> deckPool = new();

    private readonly CardHoverPreview preview;
    private readonly InfoHoverTooltip tooltip;
    private readonly Dictionary<ulong, AllyRow> rows = new();
    private readonly List<ulong> orderedIds = new();
    private readonly Dictionary<ulong, AllySnapshot> latestSnapshots = new();
    private NCreature? reticleOwner;
    private ulong? selectedAllyId;
    private CardPile? selectedDeckPile;
    private bool lastKo;
    private int fontSize = 14;

    public bool Visible => GodotObject.IsInstanceValid(rosterPanel) && rosterPanel.Visible;
    public bool PopoverOpen => GodotObject.IsInstanceValid(modalBackdrop) && modalBackdrop.Visible;
    public Rect2 Rect => Visible ? rosterPanel.GetRect() : default;
    public Control? HoveredCreatureControl { get; private set; }
    public string HoveredAllyName { get; private set; } = "";

    public CombatPartyBar(Control ownerRoot, CardHoverPreview hoverPreview, InfoHoverTooltip infoTooltip) {
        hudRoot = ownerRoot;
        preview = hoverPreview;
        tooltip = infoTooltip;

        rosterPanel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(new Color("#101b22d8"), HudStyle.StsRim.Darkened(.15f), 5, 5, 7, 1));
        rosterList.AddThemeConstantOverride("separation", 3);
        rosterPanel.AddChild(rosterList);
        hudRoot.AddChild(rosterPanel);

        BuildModal();
        hudRoot.AddChild(modalBackdrop);
        SetFontSize(fontSize);
    }

    private void BuildModal() {
        modalBackdrop.GuiInput += ev => {
            if (ev is InputEventMouseButton { Pressed: true, ButtonIndex: MouseButton.Left }) {
                var mouse = modalBackdrop.GetViewport().GetMousePosition();
                if (!modalPanel.GetGlobalRect().HasPoint(mouse)) {
                    ClosePopover();
                    modalBackdrop.AcceptEvent();
                }
            }
        };

        modalPanel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(new Color("#101c24fa"), HudStyle.Gold.Darkened(.12f), 16, 14, 10, 2));
        modalBackdrop.AddChild(modalPanel);

        var rootCol = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        rootCol.AddThemeConstantOverride("separation", 10);
        modalPanel.AddChild(rootCol);

        // Top header bar: ally switcher + vitals + native full deck + close
        var header = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        header.AddThemeConstantOverride("separation", 10);
        switcherBar.AddThemeConstantOverride("separation", 6);
        header.AddChild(switcherBar);

        modalVitals.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        modalVitals.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        modalVitals.HorizontalAlignment = HorizontalAlignment.Right;
        modalVitals.AddThemeColorOverride("font_color", HudStyle.Ink);
        header.AddChild(modalVitals);

        modalNativeDeckBtn.AddThemeStyleboxOverride("normal", TabNormal);
        modalNativeDeckBtn.AddThemeStyleboxOverride("hover", TabHover);
        modalNativeDeckBtn.AddThemeStyleboxOverride("pressed", TabActive);
        modalNativeDeckBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        modalNativeDeckBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        modalNativeDeckBtn.Pressed += OpenNativeDeck;
        header.AddChild(modalNativeDeckBtn);

        modalCloseBtn.AddThemeStyleboxOverride("normal", TabNormal);
        modalCloseBtn.AddThemeStyleboxOverride("hover", TabHover);
        modalCloseBtn.AddThemeStyleboxOverride("pressed", TabActive);
        modalCloseBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        modalCloseBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        modalCloseBtn.Pressed += ClosePopover;
        header.AddChild(modalCloseBtn);
        rootCol.AddChild(header);

        rootCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        // Top band: Current Hand (full width, large card tiles)
        var handBlock = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        handBlock.AddThemeConstantOverride("separation", 6);
        handHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        handBlock.AddChild(handHeading);
        handGrid.AddThemeConstantOverride("h_separation", 8);
        handGrid.AddThemeConstantOverride("v_separation", 8);
        handBlock.AddChild(handGrid);
        handEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        handEmpty.Visible = false;
        handBlock.AddChild(handEmpty);
        rootCol.AddChild(handBlock);

        rootCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        // Bottom split: Left (Powers + Relics + Potions) | Right (Multi-column Full Deck)
        var body = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        body.AddThemeConstantOverride("separation", 14);
        rootCol.AddChild(body);

        leftCol.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        leftCol.AddThemeConstantOverride("separation", 8);
        body.AddChild(leftCol);

        powerHeading.AddThemeColorOverride("font_color", HudStyle.Positive.Lightened(.1f));
        leftCol.AddChild(powerHeading);
        modalPowerGrid.AddThemeConstantOverride("h_separation", 6);
        modalPowerGrid.AddThemeConstantOverride("v_separation", 6);
        leftCol.AddChild(modalPowerGrid);
        powerEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        powerEmpty.Visible = false;
        leftCol.AddChild(powerEmpty);

        leftCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        relicHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.1f));
        leftCol.AddChild(relicHeading);
        relicGrid.AddThemeConstantOverride("h_separation", 6);
        relicGrid.AddThemeConstantOverride("v_separation", 6);
        relicScroll.AddChild(relicGrid);
        leftCol.AddChild(relicScroll);
        relicEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        relicEmpty.Visible = false;
        leftCol.AddChild(relicEmpty);

        leftCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        potionHeading.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.12f));
        leftCol.AddChild(potionHeading);
        potionGrid.AddThemeConstantOverride("h_separation", 6);
        potionGrid.AddThemeConstantOverride("v_separation", 6);
        leftCol.AddChild(potionGrid);
        potionEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        potionEmpty.Visible = false;
        leftCol.AddChild(potionEmpty);

        body.AddChild(new VSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        rightCol.AddThemeConstantOverride("separation", 8);
        body.AddChild(rightCol);
        deckHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        rightCol.AddChild(deckHeading);
        deckGrid.AddThemeConstantOverride("h_separation", 6);
        deckGrid.AddThemeConstantOverride("v_separation", 4);
        deckScroll.AddChild(deckGrid);
        rightCol.AddChild(deckScroll);
        deckEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        deckEmpty.Visible = false;
        rightCol.AddChild(deckEmpty);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        foreach (var ally in rows.Values) ally.SetFontSize(fontSize);
        int head = fontSize + 2;
        int sub = Math.Max(11, fontSize - 1);
        modalVitals.AddThemeFontSizeOverride("font_size", fontSize);
        modalNativeDeckBtn.AddThemeFontSizeOverride("font_size", sub);
        modalCloseBtn.AddThemeFontSizeOverride("font_size", sub);
        handHeading.AddThemeFontSizeOverride("font_size", head);
        handEmpty.AddThemeFontSizeOverride("font_size", sub);
        powerHeading.AddThemeFontSizeOverride("font_size", head);
        powerEmpty.AddThemeFontSizeOverride("font_size", sub);
        relicHeading.AddThemeFontSizeOverride("font_size", head);
        relicEmpty.AddThemeFontSizeOverride("font_size", sub);
        potionHeading.AddThemeFontSizeOverride("font_size", head);
        potionEmpty.AddThemeFontSizeOverride("font_size", sub);
        deckHeading.AddThemeFontSizeOverride("font_size", head);
        deckEmpty.AddThemeFontSizeOverride("font_size", sub);
        foreach (var pill in switcherPool) pill.Btn.AddThemeFontSizeOverride("font_size", fontSize);
        foreach (var chip in modalPowerPool) chip.Text.AddThemeFontSizeOverride("font_size", sub);
        foreach (var tile in handPool) tile.Title.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
        foreach (var row in deckPool) {
            row.Cost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 2));
            row.Title.AddThemeFontSizeOverride("font_size", sub);
            row.Count.AddThemeFontSizeOverride("font_size", sub);
        }
    }

    public bool HandleInput(InputEvent ev) {
        if (!PopoverOpen) return false;
        if (ev is InputEventKey { Pressed: true, Echo: false, Keycode: Key.Escape }) {
            ClosePopover();
            return true;
        }
        return false;
    }

    public void ClosePopover() {
        if (selectedAllyId == null && !modalBackdrop.Visible) return;
        selectedAllyId = null;
        selectedDeckPile = null;
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.Visible = false;
        preview.Hide();
        tooltip.Hide();
        foreach (var ui in rows.Values) ui.SetSelected(false);
        SyncButtonLabels();
    }

    private void OpenOrSwitchAlly(ulong id) {
        if (selectedAllyId == id && modalBackdrop.Visible) {
            ClosePopover();
            return;
        }
        selectedAllyId = id;
        preview.Hide();
        tooltip.Hide();
        ClearHighlight();
        SyncButtonLabels();
        SyncModal(lastKo);
        PlaceModal();
    }

    private void SyncButtonLabels() {
        foreach (var (id, ui) in rows) {
            bool open = selectedAllyId == id && modalBackdrop.Visible;
            ui.SetSelected(open);
            int handCount = latestSnapshots.TryGetValue(id, out var snap) ? snap.Hand.Count : 0;
            ui.InspectBtn.Text = lastKo
                ? (open ? $"패 {handCount} ▴" : $"패 {handCount} ▸")
                : (open ? $"H {handCount} ▴" : $"H {handCount} ▸");
        }
    }

    private void OpenNativeDeck() {
        var pile = selectedDeckPile;
        if (pile == null) return;
        ClosePopover();
        try {
            NCardPileScreen.ShowScreen(pile, Array.Empty<string>());
        } catch (Exception) { }
    }

    public void Sync(Player[] others, bool ko) {
        if (others.Length == 0) {
            SyncSnapshots(Array.Empty<AllySnapshot>(), ko);
            return;
        }
        var manager = CombatManager.Instance;
        var snaps = new AllySnapshot[others.Length];
        for (int idx = 0; idx < others.Length; idx++) {
            var ally = others[idx];
            string name = RunReader.Text(() => PlatformUtil.GetPlayerNameRaw(RunManager.Instance.NetService.Platform, ally.NetId), ally.Creature.Name);
            Texture2D? icon = null;
            try { icon = ally.Character.IconTexture; } catch (Exception) { }
            bool ready = false;
            try { ready = manager.IsPlayerReadyToEndTurn(ally); } catch (Exception) { }
            var c = ally.Creature;
            var pcs = ally.PlayerCombatState;
            var powers = c.Powers.Where(p => p.IsVisible).Select(p => {
                Texture2D? pIcon = null;
                try { pIcon = p.Icon; } catch (Exception) { }
                var pType = PowerType.None;
                try { pType = p.TypeForCurrentAmount; } catch (Exception) { }
                return new PowerSnapshot(
                    pIcon,
                    RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                    RunReader.PowerDescription(p),
                    p.DisplayAmount,
                    pType);
            }).ToArray();

            var relics = ally.Relics.Select(SnapshotRelic).ToArray();
            var potions = ally.Potions.Where(p => p != null).Select(SnapshotPotion).ToArray();
            int potionCap = 0;
            try { potionCap = ally.PotionSlots.Count; } catch (Exception) { potionCap = potions.Length; }

            var hand = pcs?.Hand.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            var deckPile = ally.Deck;
            var deckCards = deckPile?.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            int drawCount = pcs?.DrawPile.Cards.Count ?? 0;
            int discardCount = pcs?.DiscardPile.Cards.Count ?? 0;
            bool showStars = pcs != null && (ally.Character.ShouldAlwaysShowStarCounter || pcs.Stars > 0);
            snaps[idx] = new AllySnapshot(
                ally.NetId, ally, name, icon, ready,
                c.CurrentHp, c.MaxHp, c.Block,
                pcs != null, pcs?.Energy ?? 0, pcs?.MaxEnergy ?? 0,
                showStars, pcs?.Stars ?? 0, powers, hand,
                relics, potions, potionCap, deckCards, deckPile, drawCount, discardCount);
        }
        SyncSnapshots(snaps, ko);
    }

    public void SyncPreview(Player me, PlayerCombatState pcs, int count, bool ko) {
        if (count <= 0) {
            SyncSnapshots(Array.Empty<AllySnapshot>(), ko);
            return;
        }
        var charPool = ModelDb.AllCharacters.Where(c => c != me.Character).ToList();
        if (charPool.Count == 0) charPool.Add(me.Character);

        var cardPool = pcs.Hand.Cards.Concat(pcs.DrawPile.Cards).Concat(pcs.DiscardPile.Cards).Concat(me.Deck.Cards).ToList();
        var deckSrc = me.Deck.Cards.Count > 0 ? me.Deck.Cards.ToList() : cardPool;

        var relicPoolSrc = new List<RelicSnapshot>();
        foreach (var r in me.Relics) relicPoolSrc.Add(SnapshotRelic(r));
        if (relicPoolSrc.Count < 8) {
            try {
                foreach (var r in ModelDb.AllRelics) {
                    if (relicPoolSrc.Count >= 10) break;
                    Texture2D? rIcon = null;
                    try { rIcon = r.Icon; } catch (Exception) { }
                    if (rIcon == null) continue;
                    string desc = HudStyle.GameText(RunReader.Text(() => r.DynamicDescription.GetFormattedText(), ""));
                    if (desc.Contains('{')) continue;
                    relicPoolSrc.Add(new RelicSnapshot(rIcon, RunReader.Text(() => r.Title.GetFormattedText(), r.Id.Entry), desc, false, 0, RelicStatus.Normal, false));
                }
            } catch (Exception) { }
        }

        var potionPoolSrc = new List<PotionSnapshot>();
        foreach (var p in me.Potions.Where(p => p != null)) potionPoolSrc.Add(SnapshotPotion(p));
        if (potionPoolSrc.Count < 4) {
            try {
                foreach (var p in ModelDb.AllPotions) {
                    if (potionPoolSrc.Count >= 4) break;
                    Texture2D? pIcon = null;
                    try { pIcon = p.Image; } catch (Exception) { }
                    if (pIcon == null) continue;
                    string desc = HudStyle.GameText(RunReader.Text(() => p.DynamicDescription.GetFormattedText(), ""));
                    if (desc.Contains('{')) continue;
                    potionPoolSrc.Add(new PotionSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc));
                }
            } catch (Exception) { }
        }

        var buffs = new List<PowerSnapshot>();
        var debuffs = new List<PowerSnapshot>();
        try {
            foreach (var p in ModelDb.AllPowers) {
                if (buffs.Count >= 3 && debuffs.Count >= 3) break;
                Texture2D? pIcon = null;
                try { pIcon = p.Icon; } catch (Exception) { }
                if (pIcon == null) continue;
                var pType = p.Type;
                if (pType == PowerType.Buff && buffs.Count < 3) {
                    int amt = buffs.Count + 2;
                    string desc = RunReader.PowerDescription(p, amt);
                    if (desc.Contains('{')) continue;
                    buffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                        desc, amt, PowerType.Buff));
                } else if (pType == PowerType.Debuff && debuffs.Count < 3) {
                    int amt = debuffs.Count + 1;
                    string desc = RunReader.PowerDescription(p, amt);
                    if (desc.Contains('{')) continue;
                    debuffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                        desc, amt, PowerType.Debuff));
                }
            }
        } catch (Exception) { }

        IReadOnlyList<CardModel> SliceCards(IReadOnlyList<CardModel> src, int start, int take) {
            if (src.Count == 0) return Array.Empty<CardModel>();
            var list = new List<CardModel>(take);
            for (int k = 0; k < take; k++) list.Add(src[(start + k) % src.Count]);
            return list;
        }

        RelicSnapshot[] SliceRelics(int start, int take) {
            if (relicPoolSrc.Count == 0) return Array.Empty<RelicSnapshot>();
            int n = Math.Min(take, relicPoolSrc.Count);
            var arr = new RelicSnapshot[n];
            for (int k = 0; k < n; k++) arr[k] = relicPoolSrc[(start + k) % relicPoolSrc.Count];
            return arr;
        }

        PotionSnapshot[] SlicePotions(int start, int take) {
            if (potionPoolSrc.Count == 0) return Array.Empty<PotionSnapshot>();
            int n = Math.Min(take, potionPoolSrc.Count);
            var arr = new PotionSnapshot[n];
            for (int k = 0; k < n; k++) arr[k] = potionPoolSrc[(start + k) % potionPoolSrc.Count];
            return arr;
        }

        var snaps = new List<AllySnapshot>(count);
        for (int i = 0; i < Math.Min(count, 3); i++) {
            var ch = charPool[i % charPool.Count];
            Texture2D? icon = null;
            try { icon = ch.IconTexture; } catch (Exception) { }
            string chName = RunReader.Text(() => ch.Title.GetFormattedText(), $"Ally {i + 1}");
            if (i == 0) {
                var pw = buffs.Take(2).Concat(debuffs.Take(1)).ToArray();
                snaps.Add(new AllySnapshot(90001UL, null, ko ? $"더미1·{chName}" : $"Bot1·{chName}", icon, false,
                    58, 70, 12, true, 2, 3, false, 0, pw, SliceCards(cardPool, 0, 5),
                    SliceRelics(0, 6), SlicePotions(0, 2), 3,
                    SliceCards(deckSrc, 0, Math.Max(10, Math.Min(16, deckSrc.Count))), me.Deck, 7, 4));
            } else if (i == 1) {
                var pw = buffs.Skip(1).Take(1).Concat(debuffs.Take(2)).ToArray();
                snaps.Add(new AllySnapshot(90002UL, null, ko ? $"더미2·{chName}" : $"Bot2·{chName}", icon, true,
                    22, 75, 0, true, 0, 3, true, 3, pw, SliceCards(cardPool, 2, 6),
                    SliceRelics(2, 4), SlicePotions(1, 1), 3,
                    SliceCards(deckSrc, 3, Math.Max(8, Math.Min(14, deckSrc.Count))), me.Deck, 4, 6));
            } else {
                snaps.Add(new AllySnapshot(90003UL, null, ko ? $"더미3·{chName}" : $"Bot3·{chName}", icon, false,
                    76, 80, 24, true, 4, 3, false, 0, Array.Empty<PowerSnapshot>(), SliceCards(cardPool, 4, 4),
                    SliceRelics(4, 5), SlicePotions(0, 3), 3,
                    SliceCards(deckSrc, 1, Math.Max(12, Math.Min(18, deckSrc.Count))), me.Deck, 9, 2));
            }
        }
        SyncSnapshots(snaps.ToArray(), ko);
    }

    private static RelicSnapshot SnapshotRelic(RelicModel relic) {
        Texture2D? icon = null;
        try { icon = relic.Icon; } catch (Exception) { }
        bool showCounter = false;
        int amount = 0;
        try { showCounter = relic.ShowCounter; amount = relic.DisplayAmount; } catch (Exception) { }
        var status = RelicStatus.Normal;
        bool used = false;
        try { status = relic.Status; used = relic.IsUsedUp || relic.IsMelted; } catch (Exception) { }
        return new RelicSnapshot(
            icon,
            RunReader.Text(() => relic.Title.GetFormattedText(), relic.Id.Entry),
            HudStyle.GameText(RunReader.Text(() => relic.DynamicDescription.GetFormattedText(), "")),
            showCounter, amount, status, used);
    }

    private static PotionSnapshot SnapshotPotion(PotionModel potion) {
        Texture2D? icon = null;
        try { icon = potion.Image; } catch (Exception) { }
        return new PotionSnapshot(
            icon,
            RunReader.Text(() => potion.Title.GetFormattedText(), potion.Id.Entry),
            HudStyle.GameText(RunReader.Text(() => potion.DynamicDescription.GetFormattedText(), "")));
    }

    private void SyncSnapshots(AllySnapshot[] allies, bool ko) {
        lastKo = ko;
        latestSnapshots.Clear();
        orderedIds.Clear();
        foreach (var ally in allies) {
            latestSnapshots[ally.Id] = ally;
            orderedIds.Add(ally.Id);
        }

        foreach (var id in rows.Keys.Where(id => !latestSnapshots.ContainsKey(id)).ToArray()) {
            var old = rows[id].Panel;
            old.Hide(); old.QueueFree();
            rows.Remove(id);
        }

        if (selectedAllyId is ulong sel && !latestSnapshots.ContainsKey(sel))
            ClosePopover();

        rosterPanel.Visible = allies.Length > 0;
        if (allies.Length == 0) {
            ClosePopover();
            ClearHighlight();
            return;
        }

        bool anyStars = allies.Any(a => a.ShowStars);
        bool anyPowers = allies.Any(a => a.Powers.Length > 0);
        const int maxRowPowers = 4;

        foreach (var ally in allies) {
            if (!rows.TryGetValue(ally.Id, out var ui)) {
                ui = new AllyRow(ally.Id, ally.Name, ally.CharacterIcon, OpenOrSwitchAlly);
                ui.SetFontSize(fontSize);
                rosterList.AddChild(ui.Panel);
                rows[ally.Id] = ui;
            }
            ui.Player = ally.Player;
            ui.DisplayName = ally.Name;
            if (ui.Portrait.Texture != ally.CharacterIcon) ui.Portrait.Texture = ally.CharacterIcon;
            HudStyle.SetText(ui.Name, ally.Name);
            ui.ReadyMark.Visible = ally.Ready;
            ui.SetReady(ally.Ready);
            bool open = selectedAllyId == ally.Id && modalBackdrop.Visible;
            ui.SetSelected(open);

            HudStyle.SetText(ui.Hp, $"♥{ally.Hp}/{ally.MaxHp}");
            bool lowHp = ally.MaxHp > 0 && ally.Hp * 100 < ally.MaxHp * 35;
            ui.Hp.AddThemeColorOverride("font_color", lowHp ? HudStyle.Danger : HudStyle.Ink);

            HudStyle.SetText(ui.Block, ally.Block > 0 ? $"🛡{ally.Block}" : "");

            if (ally.HasCombatState) {
                HudStyle.SetText(ui.Energy, $"⚡{ally.Energy}/{ally.MaxEnergy}");
                ui.Energy.AddThemeColorOverride("font_color", ally.Energy <= 0 ? HudStyle.Muted : HudStyle.EnergyRim);
                ui.Stars.Visible = anyStars;
                HudStyle.SetText(ui.Stars, ally.ShowStars ? $"★{ally.Stars}" : "");
            } else {
                HudStyle.SetText(ui.Energy, "");
                ui.Stars.Visible = false;
            }

            ui.Powers.Visible = anyPowers;
            int shownPowers = Math.Min(ally.Powers.Length, maxRowPowers);
            while (ui.PowerPool.Count < shownPowers) {
                var cell = new PowerCell(tooltip);
                ui.Powers.AddChild(cell.Box);
                ui.Powers.MoveChild(ui.MorePowers, ui.Powers.GetChildCount() - 1);
                ui.PowerPool.Add(cell);
            }
            for (int i = 0; i < ui.PowerPool.Count; i++) {
                var cell = ui.PowerPool[i];
                cell.Box.Visible = i < shownPowers;
                if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
                var p = ally.Powers[i];
                if (cell.Icon.Texture != p.Icon) cell.Icon.Texture = p.Icon;
                Color edge = p.Type == PowerType.Debuff ? HudStyle.Danger : p.Type == PowerType.Buff ? HudStyle.Positive : HudStyle.StsRim;
                cell.Box.AddThemeStyleboxOverride("panel", HudStyle.Chip(HudStyle.StsTealDeep, edge, 2, 2, 4, 1));
                cell.Amount.Visible = p.Amount != 0;
                if (cell.Amount.Visible) HudStyle.SetText(cell.Amount, p.Amount.ToString());
                cell.TipIcon = p.Icon;
                cell.TipTitle = p.Title;
                cell.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
                cell.TipBody = p.Description;
                cell.TipAccent = edge;
            }
            int extraPowers = ally.Powers.Length - shownPowers;
            ui.MorePowers.Visible = extraPowers > 0;
            if (ui.MorePowers.Visible) HudStyle.SetText(ui.MorePowers, $"+{extraPowers}");

            ui.InspectBtn.Text = ko
                ? (open ? $"패 {ally.Hand.Count} ▴" : $"패 {ally.Hand.Count} ▸")
                : (open ? $"H {ally.Hand.Count} ▴" : $"H {ally.Hand.Count} ▸");
            ui.InspectBtn.TooltipText = ko
                ? "클릭하여 아군 손패·유물·보유 덱 전체 보기"
                : "Click to open full-screen hand, relics & deck view";
        }

        SyncModal(ko);
        RefreshHighlight();
    }

    private void SyncModal(bool ko) {
        if (selectedAllyId is not ulong id || !latestSnapshots.TryGetValue(id, out var ally)) {
            modalBackdrop.Visible = false;
            selectedDeckPile = null;
            return;
        }
        modalBackdrop.Visible = true;
        selectedDeckPile = ally.DeckPile;

        // Ally switcher pills
        while (switcherPool.Count < orderedIds.Count) {
            var pill = new SwitcherPill();
            pill.Btn.AddThemeFontSizeOverride("font_size", fontSize);
            pill.Btn.AddThemeConstantOverride("icon_max_width", 20);
            pill.Btn.AddThemeStyleboxOverride("hover", TabHover);
            pill.Btn.AddThemeStyleboxOverride("pressed", TabActive);
            pill.Btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            pill.Btn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
            pill.Btn.Pressed += () => {
                if (selectedAllyId != pill.AllyId) OpenOrSwitchAlly(pill.AllyId);
            };
            switcherBar.AddChild(pill.Btn);
            switcherPool.Add(pill);
        }
        for (int i = 0; i < switcherPool.Count; i++) {
            var pill = switcherPool[i];
            pill.Btn.Visible = i < orderedIds.Count;
            if (!pill.Btn.Visible) continue;
            ulong aid = orderedIds[i];
            var snap = latestSnapshots[aid];
            pill.AllyId = aid;
            bool active = aid == id;
            pill.Btn.Text = snap.Ready ? $"{snap.Name} ✓" : snap.Name;
            pill.Btn.Icon = snap.CharacterIcon;
            pill.Btn.ExpandIcon = false;
            pill.Btn.AddThemeStyleboxOverride("normal", active ? TabActive : TabNormal);
            pill.Btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold : HudStyle.Ink);
        }

        var vitals = new List<string> { $"♥ {ally.Hp}/{ally.MaxHp}" };
        if (ally.Block > 0) vitals.Add($"🛡 {ally.Block}");
        if (ally.HasCombatState) vitals.Add($"⚡ {ally.Energy}/{ally.MaxEnergy}");
        if (ally.ShowStars) vitals.Add($"★ {ally.Stars}");
        if (ally.Ready) vitals.Add(ko ? "✓ 턴 종료 준비" : "✓ Ready");
        HudStyle.SetText(modalVitals, string.Join("   ", vitals));

        modalNativeDeckBtn.Visible = selectedDeckPile != null;
        if (modalNativeDeckBtn.Visible) modalNativeDeckBtn.Text = ko ? "게임 기본 덱 화면" : "Native Deck Screen";
        modalCloseBtn.Text = ko ? "닫기 (Esc)" : "Close (Esc)";

        // Top band: Hand tiles
        var hand = ally.Hand;
        HudStyle.SetText(handHeading, ko ? $"현재 손패 ({hand.Count})" : $"Current Hand ({hand.Count})");
        handGrid.Visible = hand.Count > 0;
        handEmpty.Visible = hand.Count == 0;
        if (handEmpty.Visible) HudStyle.SetText(handEmpty, ko ? "현재 손에 들고 있는 카드가 없습니다." : "No cards in hand.");
        while (handPool.Count < hand.Count) {
            var tile = new HandTile(preview);
            tile.Title.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            handGrid.AddChild(tile.Box);
            handPool.Add(tile);
        }
        for (int i = 0; i < handPool.Count; i++) {
            var tile = handPool[i];
            tile.Box.Visible = i < hand.Count;
            if (!tile.Box.Visible) { tile.Card = null; continue; }
            var card = hand[i];
            tile.Card = card;
            tile.Ko = ko;
            Texture2D? art = null;
            try { art = card.Portrait; } catch (Exception) { }
            if (tile.Art.Texture != art) tile.Art.Texture = art;
            tile.FallbackGlyph.Visible = art == null;
            if (art == null) HudStyle.SetText(tile.FallbackGlyph, card.Title.Length > 0 ? card.Title[..1] : "?");
            Color typeColor = HudStyle.CardTypeColor(card.Type);
            tile.Box.AddThemeStyleboxOverride("panel", HudStyle.Chip(new Color("#14222ce8"), typeColor, 3, 3, 6, 2));
            HudStyle.SetText(tile.Cost, CardHoverPreview.FormatCardCost(card));
            tile.Cost.AddThemeColorOverride("font_color", card.CurrentUpgradeLevel > 0 ? HudStyle.Positive : HudStyle.Gold);
            HudStyle.SetText(tile.Title, card.Title);
            tile.Title.AddThemeColorOverride("font_color", card.CurrentUpgradeLevel > 0 ? HudStyle.Positive : HudStyle.Ink);
        }

        // Left column: Powers
        HudStyle.SetText(powerHeading, ko ? $"적용 중인 효과 ({ally.Powers.Length})" : $"Active Powers ({ally.Powers.Length})");
        modalPowerGrid.Visible = ally.Powers.Length > 0;
        powerEmpty.Visible = ally.Powers.Length == 0;
        if (powerEmpty.Visible) HudStyle.SetText(powerEmpty, ko ? "적용 중인 버프/디버프 없음" : "No active powers");
        while (modalPowerPool.Count < ally.Powers.Length) {
            var chip = new ModalPowerChip(tooltip);
            chip.Text.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 1));
            modalPowerGrid.AddChild(chip.Box);
            modalPowerPool.Add(chip);
        }
        for (int i = 0; i < modalPowerPool.Count; i++) {
            var chip = modalPowerPool[i];
            chip.Box.Visible = i < ally.Powers.Length;
            if (!chip.Box.Visible) { chip.TipTitle = ""; continue; }
            var p = ally.Powers[i];
            if (chip.Icon.Texture != p.Icon) chip.Icon.Texture = p.Icon;
            Color edge = p.Type == PowerType.Debuff ? HudStyle.Danger : p.Type == PowerType.Buff ? HudStyle.Positive : HudStyle.StsRim;
            chip.Box.AddThemeStyleboxOverride("panel", HudStyle.Chip(HudStyle.StsTealDeep, edge, 6, 3, 5, 1));
            HudStyle.SetText(chip.Text, p.Amount != 0 ? $"{p.Title} {p.Amount}" : p.Title);
            chip.Text.AddThemeColorOverride("font_color", edge.Lightened(.18f));
            chip.TipIcon = p.Icon;
            chip.TipTitle = p.Title;
            chip.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
            chip.TipBody = p.Description;
            chip.TipAccent = edge;
        }

        // Left column: Relics
        HudStyle.SetText(relicHeading, ko ? $"보유 유물 ({ally.Relics.Length})" : $"Relics ({ally.Relics.Length})");
        relicScroll.Visible = ally.Relics.Length > 0;
        relicEmpty.Visible = ally.Relics.Length == 0;
        if (relicEmpty.Visible) HudStyle.SetText(relicEmpty, ko ? "보유 유물 없음" : "No relics");
        while (relicPool.Count < ally.Relics.Length) {
            var cell = new ItemCell(tooltip);
            relicGrid.AddChild(cell.Box);
            relicPool.Add(cell);
        }
        for (int i = 0; i < relicPool.Count; i++) {
            var cell = relicPool[i];
            cell.Box.Visible = i < ally.Relics.Length;
            if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
            var r = ally.Relics[i];
            if (cell.Icon.Texture != r.Icon) cell.Icon.Texture = r.Icon;
            cell.Counter.Visible = r.ShowCounter;
            if (r.ShowCounter) HudStyle.SetText(cell.Counter, r.Amount.ToString());
            Color halo = r.Status == RelicStatus.Active ? HudStyle.Gold : Colors.Transparent;
            cell.Box.Modulate = (r.Status == RelicStatus.Disabled || r.Used) ? new Color(1f, 1f, 1f, 0.38f) : Colors.White;
            if (cell.HaloColor != halo) { cell.HaloColor = halo; cell.Box.QueueRedraw(); }
            cell.TipIcon = r.Icon;
            cell.TipTitle = r.Title;
            cell.TipBadge = r.ShowCounter ? r.Amount.ToString() : "";
            cell.TipBody = r.Description;
            cell.TipAccent = r.Status == RelicStatus.Active ? HudStyle.Gold : HudStyle.StsRim.Lightened(.2f);
        }

        // Left column: Potions
        HudStyle.SetText(potionHeading, ko
            ? $"보유 포션 ({ally.Potions.Length}/{Math.Max(ally.PotionCapacity, ally.Potions.Length)})"
            : $"Potions ({ally.Potions.Length}/{Math.Max(ally.PotionCapacity, ally.Potions.Length)})");
        potionGrid.Visible = ally.Potions.Length > 0;
        potionEmpty.Visible = ally.Potions.Length == 0;
        if (potionEmpty.Visible) HudStyle.SetText(potionEmpty, ko ? "보유 포션 없음" : "No potions");
        while (potionPool.Count < ally.Potions.Length) {
            var cell = new ItemCell(tooltip);
            potionGrid.AddChild(cell.Box);
            potionPool.Add(cell);
        }
        for (int i = 0; i < potionPool.Count; i++) {
            var cell = potionPool[i];
            cell.Box.Visible = i < ally.Potions.Length;
            if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
            var p = ally.Potions[i];
            if (cell.Icon.Texture != p.Icon) cell.Icon.Texture = p.Icon;
            cell.Counter.Visible = false;
            cell.Box.Modulate = Colors.White;
            if (cell.HaloColor != HudStyle.Skill.Darkened(.15f)) { cell.HaloColor = HudStyle.Skill.Darkened(.15f); cell.Box.QueueRedraw(); }
            cell.TipIcon = p.Icon;
            cell.TipTitle = p.Title;
            cell.TipBadge = "";
            cell.TipBody = p.Description;
            cell.TipAccent = HudStyle.Skill;
        }

        // Right column: Full Deck
        HudStyle.SetText(deckHeading, ally.HasCombatState
            ? (ko
                ? $"보유 덱 ({ally.Deck.Count}장)  ·  뽑을 카드 {ally.DrawCount}  ·  버린 카드 {ally.DiscardCount}"
                : $"Deck ({ally.Deck.Count})  ·  Draw {ally.DrawCount}  ·  Discard {ally.DiscardCount}")
            : (ko ? $"보유 덱 ({ally.Deck.Count}장)" : $"Deck ({ally.Deck.Count})"));

        var entries = ally.Deck
            .GroupBy(c => {
                string cost = CardHoverPreview.FormatCardCost(c);
                return (c.Id.Entry, c.Title, c.CurrentUpgradeLevel, cost, TypeOrder(c.Type));
            })
            .Select(g => {
                var sample = g.First();
                int eSort = sample.EnergyCost.CostsX ? 99 : sample.EnergyCost.Canonical;
                int sSort = sample.HasStarCostX ? 99 : Math.Max(0, sample.CanonicalStarCost);
                return new DeckEntry(g.Key.Entry, g.Key.Title, g.Key.CurrentUpgradeLevel, g.Key.cost, g.Key.Item5, eSort, sSort, g.Count(), sample);
            })
            .OrderBy(e => e.TypeOrder)
            .ThenBy(e => e.EnergySort)
            .ThenBy(e => e.StarSort)
            .ThenBy(e => e.Title, StringComparer.CurrentCulture)
            .ToList();

        deckScroll.Visible = entries.Count > 0;
        deckEmpty.Visible = entries.Count == 0;
        if (deckEmpty.Visible) HudStyle.SetText(deckEmpty, ko ? "덱 정보가 없습니다." : "No deck cards.");
        while (deckPool.Count < entries.Count) {
            var row = new DeckRow(preview, deckScroll);
            int sub = Math.Max(11, fontSize - 1);
            row.Cost.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 2));
            row.Title.AddThemeFontSizeOverride("font_size", sub);
            row.Count.AddThemeFontSizeOverride("font_size", sub);
            deckGrid.AddChild(row.Box);
            deckPool.Add(row);
        }
        for (int i = 0; i < deckPool.Count; i++) {
            var row = deckPool[i];
            row.Box.Visible = i < entries.Count;
            if (!row.Box.Visible) { row.Card = null; continue; }
            var e = entries[i];
            row.Card = e.Sample;
            row.Ko = ko;
            Color accent = HudStyle.CardTypeColor(e.Sample.Type);
            if (row.Accent != accent) { row.Accent = accent; row.Overlay.QueueRedraw(); }
            Texture2D? art = null;
            try { art = e.Sample.Portrait; } catch (Exception) { }
            if (row.Art.Texture != art) row.Art.Texture = art;
            HudStyle.SetText(row.Cost, e.CostText);
            row.Cost.AddThemeColorOverride("font_color", e.CostText.Contains('★') ? HudStyle.Star : HudStyle.Gold);
            HudStyle.SetText(row.Title, e.Title);
            row.Title.AddThemeColorOverride("font_color", e.Upgrade > 0 ? HudStyle.Positive : HudStyle.Ink);
            row.Count.Visible = e.Count > 1;
            if (row.Count.Visible) HudStyle.SetText(row.Count, $"×{e.Count}");
        }
    }

    private static int TypeOrder(CardType type) => type switch {
        CardType.Power => 0,
        CardType.Attack => 1,
        CardType.Skill => 2,
        CardType.Curse or CardType.Status => 3,
        _ => 4
    };

    public void RefreshHighlight() {
        if (!Visible || PopoverOpen || rows.Count == 0 || !rosterPanel.IsInsideTree()) {
            ClearHighlight();
            return;
        }
        var mouse = rosterPanel.GetViewport().GetMousePosition();
        var room = NCombatRoom.Instance;
        bool roomValid = room != null && GodotObject.IsInstanceValid(room);
        bool targeting = false;
        try { targeting = NTargetManager.Instance?.IsInSelection == true; } catch (Exception) { }

        NCreature? hoveredCardCreature = null;
        string hoveredName = "";

        foreach (var ui in rows.Values) {
            bool panelHovered = GodotObject.IsInstanceValid(ui.Panel) && ui.Panel.Visible
                && ui.Panel.GetGlobalRect().HasPoint(mouse);
            NCreature? creatureNode = null;
            if (roomValid && ui.Player != null) {
                try { creatureNode = room!.GetCreatureNode(ui.Player.Creature); } catch (Exception) { }
                if (creatureNode != null && !GodotObject.IsInstanceValid(creatureNode)) creatureNode = null;
            }
            bool creatureFocused = creatureNode != null && creatureNode.IsFocused;
            ui.SetHighlighted(panelHovered || creatureFocused);
            if (panelHovered && creatureNode != null) {
                hoveredCardCreature = creatureNode;
                hoveredName = ui.DisplayName;
            }
        }

        HoveredCreatureControl = hoveredCardCreature != null ? (hoveredCardCreature.Hitbox ?? hoveredCardCreature) : null;
        HoveredAllyName = hoveredCardCreature != null ? hoveredName : "";

        NCreature? desiredReticle = !targeting ? hoveredCardCreature : null;
        if (!ReferenceEquals(reticleOwner, desiredReticle)) {
            ReleaseReticle();
            if (desiredReticle != null && GodotObject.IsInstanceValid(desiredReticle)) {
                try {
                    desiredReticle.ShowSingleSelectReticle();
                    reticleOwner = desiredReticle;
                } catch (Exception) { }
            }
        }
    }

    public void ClearHighlight() {
        ReleaseReticle();
        HoveredCreatureControl = null;
        HoveredAllyName = "";
        foreach (var ui in rows.Values) ui.SetHighlighted(false);
    }

    private void ReleaseReticle() {
        if (reticleOwner == null) return;
        if (GodotObject.IsInstanceValid(reticleOwner) && !reticleOwner.IsFocused) {
            try { reticleOwner.HideSingleSelectReticle(); } catch (Exception) { }
        }
        reticleOwner = null;
    }

    public void Place(float topY, float leftX, float rightX, float bottomY) {
        if (!rosterPanel.Visible || rows.Count == 0) {
            modalBackdrop.Visible = false;
            return;
        }

        float maxWidth = Math.Max(320f, rightX - leftX);
        float desiredWidth = Math.Clamp(maxWidth * 0.62f, 430f, Math.Min(560f, maxWidth));
        rosterPanel.Size = new Vector2(desiredWidth, 0);
        var minSize = rosterPanel.GetCombinedMinimumSize();
        float width = Math.Min(maxWidth, Math.Max(desiredWidth, minSize.X));
        rosterPanel.Size = new Vector2(width, minSize.Y);

        float centerX = (leftX + rightX) * 0.5f;
        float posX = Math.Clamp(centerX - width * 0.5f, leftX, Math.Max(leftX, rightX - width));
        rosterPanel.Position = new Vector2(posX, topY);

        PlaceModal();
    }

    private void PlaceModal() {
        if (!modalBackdrop.Visible || !GodotObject.IsInstanceValid(hudRoot)) return;
        var viewport = hudRoot.GetViewportRect().Size;
        modalBackdrop.Position = Vector2.Zero;
        modalBackdrop.Size = viewport;

        float modalW = Math.Clamp(viewport.X * 0.84f, Math.Min(720f, viewport.X - 32f), Math.Min(1480f, viewport.X - 48f));
        float modalH = Math.Clamp(viewport.Y * 0.82f, Math.Min(480f, viewport.Y - 32f), Math.Min(860f, viewport.Y - 48f));
        float innerW = modalW - 36f;

        float leftW = Math.Clamp(innerW * 0.34f, 240f, 430f);
        leftCol.CustomMinimumSize = new Vector2(leftW, 0);
        deckGrid.Columns = innerW - leftW >= 620f ? 3 : 2;

        modalPanel.Size = new Vector2(modalW, modalH);
        modalPanel.Position = new Vector2((viewport.X - modalW) * 0.5f, (viewport.Y - modalH) * 0.5f);
    }

    public void Dispose() {
        ClosePopover();
        ClearHighlight();
        foreach (var ui in rows.Values)
            if (GodotObject.IsInstanceValid(ui.Panel)) ui.Panel.QueueFree();
        rows.Clear();
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.QueueFree();
        if (GodotObject.IsInstanceValid(rosterPanel)) rosterPanel.QueueFree();
    }
}
