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
using MegaCrit.Sts2.Core.Nodes.Cards;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

// Top-center multiplayer party roster with high-contrast STS2-styled HP bars +
// full-screen official-STS2-inspired ally inspector & NCard deck/pile viewer modal.
internal sealed class CombatPartyBar : IDisposable {
    private static readonly Color StsCream = new("#fff6e2");

    // High-contrast STS2 health bar with block shield overlay, health-tier color ramp,
    // low-HP danger rim, and optional incoming damage ghost preview.
    private sealed class PartyHpBar : Control {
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

            // 1. Official-style dark recessed track
            if (HudIcons.HealthBarBg is { } bgTex) {
                DrawTextureRect(bgTex, barRect, false, new Color(0.12f, 0.22f, 0.27f, 0.92f));
            } else {
                DrawRect(barRect, new Color("#0b1319f0"));
            }

            // 2. Filled HP bar with top bevel highlight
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

                // Smooth vertical gradient polygon
                DrawPolygon(
                    new Vector2[] {
                        fillRect.Position,
                        new(fillRect.End.X, fillRect.Position.Y),
                        fillRect.End,
                        new(fillRect.Position.X, fillRect.End.Y)
                    },
                    new[] { topFill, topFill, botFill, botFill }
                );
                // Specular gloss strip on top 32%
                DrawRect(new Rect2(fillRect.Position.X, fillRect.Position.Y, fillW, Math.Max(2f, fillRect.Size.Y * 0.30f)),
                    new Color(1f, 1f, 1f, 0.16f));

                // 3. Incoming unblocked AoE damage ghost preview on right edge of filled HP
                int unblocked = Math.Max(0, Incoming - Block);
                if (unblocked > 0 && Hp > 0) {
                    float dmgRatio = Math.Clamp(unblocked / (float)Math.Max(1, MaxHp), 0f, ratio);
                    float dmgW = Math.Max(3f, inner.Size.X * dmgRatio);
                    float dmgX = Math.Max(inner.Position.X, fillRect.End.X - dmgW);
                    var dmgRect = new Rect2(dmgX, inner.Position.Y, fillRect.End.X - dmgX, inner.Size.Y);
                    DrawRect(dmgRect, new Color(0.08f, 0.01f, 0.02f, 0.58f));
                    // Diagonal hazard hatch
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

            // 4. Shield shimmer strip along bottom when block is active
            if (hasBlock) {
                float shieldW = Math.Clamp(Block / (float)Math.Max(1, MaxHp), 0.14f, 1f) * inner.Size.X;
                DrawRect(new Rect2(inner.Position.X, inner.End.Y - 3f, shieldW, 3f), HudStyle.Block.Lightened(.25f));
            }

            // 5. Crisp border with state glow
            Color rim = hasBlock ? HudStyle.Block.Lightened(.12f)
                : lowHp ? new Color("#ff6666")
                : HudStyle.StsRim.Lightened(.08f);
            if (lowHp || hasBlock)
                DrawRect(barRect.Grow(1f), new Color(rim.R, rim.G, rim.B, 0.32f), false, 2f);
            DrawRect(new Rect2(barRect.Position.X + 0.5f, barRect.Position.Y + 0.5f, barRect.Size.X - 1f, barRect.Size.Y - 1f),
                rim, false, hasBlock || lowHp ? 1.8f : 1.2f);
        }
    }

    // Visual deck type distribution bar (Attack / Skill / Power / Curse-Status)
    private sealed class DeckRatioBar : Control {
        private int atk, skl, pwr, oth;

        public DeckRatioBar() {
            CustomMinimumSize = new Vector2(120, 8);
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
            DrawRect(new Rect2(Vector2.Zero, s), new Color("#0c141ae0"));
            int total = atk + skl + pwr + oth;
            if (total <= 0) return;
            float x = 1f, w = s.X - 2f, h = s.Y - 2f;
            void Seg(int n, Color c) {
                if (n <= 0) return;
                float sw = w * (n / (float)total);
                DrawRect(new Rect2(x, 1f, Math.Max(2f, sw), h), c);
                x += sw;
            }
            Seg(pwr, HudStyle.Power);
            Seg(atk, HudStyle.Attack);
            Seg(skl, HudStyle.Skill);
            Seg(oth, HudStyle.Curse);
            DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), HudStyle.StsRim.Darkened(.1f), false, 1f);
        }
    }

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

    // Native STS2 NCard tile pooled for both Hand strip and Full Deck Grid!
    // Renders the authentic STS2 card visual (frame, banner, rarity gem, portrait, cost, description)
    // with an optional forged gold ×N count ribbon and hover enlargement via CardHoverPreview.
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

            // Fallback tile if NCard.Create fails for a modded card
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

            // Hover highlight frame
            hoverRim.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            hoverRim.Draw += () => {
                var r = new Rect2(Vector2.Zero, hoverRim.Size);
                hoverRim.DrawRect(r.Grow(1f), new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.25f), false, 4f);
                hoverRim.DrawRect(r, HudStyle.Gold.Lightened(.18f), false, 2f);
            };
            Box.AddChild(hoverRim);

            // Forged gold duplicate count badge (×2, ×3...)
            countBadge.Visible = false;
            countBadge.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.TopRight);
            countBadge.GrowHorizontal = Control.GrowDirection.Begin;
            countBadge.Position = new Vector2(-4f, 4f);
            countBadge.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 6, 2, 6, 2));
            countBadge.AddThemeColorOverride("font_color", StsCream);
            countBadge.AddThemeFontSizeOverride("font_size", 13);
            Box.AddChild(countBadge);

            Box.MouseEntered += () => {
                hoverRim.Visible = true;
                hoverRim.QueueRedraw();
                if (Card != null) preview.Show(Card, Pile, Box, placement, Ko, edgeAnchor);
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
            if (fallbackArt.Texture != art) fallbackArt.Texture = art;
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
                    DisableMouseRecursive(nativeCard);
                    sameCard = false;
                } else if (!sameCard) {
                    nativeCard.Model = card;
                }
                if (!sameCard) {
                    nativeCard.UpdateVisuals(pile, CardPreviewMode.Normal);
                    DisableMouseRecursive(nativeCard);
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

        private static void DisableMouseRecursive(Node node) {
            if (node is Control c) c.MouseFilter = Control.MouseFilterEnum.Ignore;
            for (int i = 0; i < node.GetChildCount(); i++) DisableMouseRecursive(node.GetChild(i));
        }

        public void Dispose() {
            if (nativeCard != null && GodotObject.IsInstanceValid(nativeCard)) nativeCard.QueueFree();
            nativeCard = null;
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
        public bool EmptySlot;
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Gold;

        public ItemCell(InfoHoverTooltip tooltip) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 8 || s.Y < 8) return;
                Box.DrawRect(new Rect2(Vector2.Zero, s), EmptySlot ? new Color("#0b141a88") : new Color("#101b22d8"));
                Color border = EmptySlot ? HudStyle.StsRim.Darkened(.45f) : HaloColor.A > 0.01f ? HaloColor : HudStyle.StsRim;
                Box.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), border, false, HaloColor.A > 0.01f && !EmptySlot ? 2f : 1f);
            };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Icon.OffsetLeft = 4; Icon.OffsetTop = 4; Icon.OffsetRight = -4; Icon.OffsetBottom = -4;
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

    // Compact list row (optional toggle mode inside the deck viewer for very large 40+ card decks)
    private sealed class DeckRow {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(0, 28), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, ClipContents = true, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, 0.28f)
        };
        public readonly TextureRect CostIcon = HudIcons.MakeIcon(null, 15);
        public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
        public readonly TextureRect StarIcon = HudIcons.MakeIcon(HudIcons.Star, 13);
        public readonly Label StarCost = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Title = HudStyle.OutlinedLabel(false, 2);
        public readonly Label Count = HudStyle.OutlinedLabel(true, 2);
        public readonly Control Overlay = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public Color Accent = HudStyle.Iron;
        public bool Hovered;
        public CardModel? Card;
        public PileType Pile = PileType.Deck;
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
            content.OffsetLeft = 6; content.OffsetRight = -6;
            content.OffsetTop = 1; content.OffsetBottom = -1;
            content.AddThemeConstantOverride("separation", 4);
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
                if (Card != null) preview.Show(Card, Pile, Box, CardHoverPreview.Placement.Left, Ko, edgeAnchor);
            };
            Box.MouseExited += () => {
                Hovered = false;
                Box.QueueRedraw();
                Overlay.QueueRedraw();
                if (Card != null) preview.Hide(Card);
            };
        }
    }

    // 2-tier compact multiplayer party card:
    // Row 1: [Avatar + Official CheckMark] PlayerName [EnergyIcon E/Max] [StarIcon S] [Deck/Hand Button]
    // Row 2: [High-Contrast STS2 HP Bar (w/ Block Shield & Incoming Preview)] [Powers]
    private sealed class AllyRow {
        private static readonly StyleBoxFlat NormalRow = HudStyle.Chip(new Color("#14232ce0"), HudStyle.StsBorder, 8, 5, 6, 1);
        private static readonly StyleBoxFlat ReadyRow = HudStyle.Chip(new Color("#132828e6"), HudStyle.Positive.Darkened(.15f), 8, 5, 6, 1);
        private static readonly StyleBoxFlat HighlightRow = HudStyle.Chip(new Color("#223947f2"), HudStyle.Gold.Lightened(.15f), 8, 5, 6, 1);
        private static readonly StyleBoxFlat SelectedRow = HudStyle.Chip(new Color("#263d4bf8"), HudStyle.Gold, 8, 5, 6, 2);

        private static readonly StyleBoxFlat BtnNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 7, 2, 5, 1);
        private static readonly StyleBoxFlat BtnHover = HudStyle.Chip(new Color("#223a47ee"), HudStyle.Gold, 7, 2, 5, 1);
        private static readonly StyleBoxFlat BtnOpen = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 7, 2, 5, 1);

        public readonly PanelContainer Panel = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Portrait = new() {
            CustomMinimumSize = new Vector2(24, 24),
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly TextureRect ReadyBadge = HudIcons.MakeIcon(HudIcons.CheckMark, 13);
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly HBoxContainer EnergyWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect EnergyIcon = HudIcons.MakeIcon(HudIcons.Energy(), 16);
        public readonly Label Energy = HudStyle.OutlinedLabel(true, 2);
        public readonly HBoxContainer StarWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly TextureRect StarIcon = HudIcons.MakeIcon(HudIcons.Star, 15);
        public readonly Label Stars = HudStyle.OutlinedLabel(true, 2);
        public readonly Button InspectBtn = new() {
            FocusMode = Control.FocusModeEnum.None,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
            CustomMinimumSize = new Vector2(64, 22),
            MouseDefaultCursorShape = Control.CursorShape.PointingHand
        };

        public readonly PartyHpBar HpBar = new(148f, 20f, 12);
        public readonly HBoxContainer Powers = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label MorePowers = HudStyle.OutlinedLabel(true, 2);
        public readonly List<PowerCell> PowerPool = new();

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

            var col = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            col.AddThemeConstantOverride("separation", 4);
            Panel.AddChild(col);

            // Row 1: Identity + Energy + Stars + Inspect Hand/Deck Button
            var topRow = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            topRow.AddThemeConstantOverride("separation", 6);
            col.AddChild(topRow);

            var avatar = new Control { CustomMinimumSize = new Vector2(24, 24), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
            Portrait.Texture = icon;
            Portrait.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            avatar.AddChild(Portrait);

            ReadyBadge.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            ReadyBadge.GrowHorizontal = Control.GrowDirection.Begin;
            ReadyBadge.GrowVertical = Control.GrowDirection.Begin;
            ReadyBadge.Visible = false;
            avatar.AddChild(ReadyBadge);
            topRow.AddChild(avatar);

            Name.Text = name;
            Name.CustomMinimumSize = new Vector2(96, 0);
            Name.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Name.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Name.ClipText = true;
            Name.AddThemeColorOverride("font_color", StsCream);
            topRow.AddChild(Name);

            EnergyWrap.AddThemeConstantOverride("separation", 3);
            EnergyWrap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            EnergyWrap.AddChild(EnergyIcon);
            Energy.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Energy.AddThemeColorOverride("font_color", HudStyle.Gold);
            EnergyWrap.AddChild(Energy);
            topRow.AddChild(EnergyWrap);

            StarWrap.AddThemeConstantOverride("separation", 2);
            StarWrap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            StarWrap.AddChild(StarIcon);
            Stars.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Stars.AddThemeColorOverride("font_color", HudStyle.Star);
            StarWrap.AddChild(Stars);
            topRow.AddChild(StarWrap);

            InspectBtn.AddThemeStyleboxOverride("normal", BtnNormal);
            InspectBtn.AddThemeStyleboxOverride("hover", BtnHover);
            InspectBtn.AddThemeStyleboxOverride("pressed", BtnOpen);
            InspectBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
            InspectBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
            InspectBtn.AddThemeColorOverride("font_pressed_color", HudStyle.Gold);
            HudIcons.SetButtonIcon(InspectBtn, HudIcons.CardIcon, 14);
            InspectBtn.Pressed += () => onOpen(id);
            topRow.AddChild(InspectBtn);

            // Row 2: High-contrast STS2 HP bar + Active Powers strip
            var botRow = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            botRow.AddThemeConstantOverride("separation", 8);
            col.AddChild(botRow);

            botRow.AddChild(HpBar);

            Powers.AddThemeConstantOverride("separation", 3);
            Powers.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            botRow.AddChild(Powers);

            MorePowers.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            MorePowers.AddThemeColorOverride("font_color", HudStyle.Muted);
            MorePowers.Visible = false;
            Powers.AddChild(MorePowers);
        }

        public void SetReady(bool value) { ready = value; ApplyStyle(); }
        public void SetHighlighted(bool value) { highlighted = value; ApplyStyle(); }
        public void SetSelected(bool value) { selected = value; ApplyStyle(); }

        private void ApplyStyle() {
            var next = (ready, highlighted, selected);
            if (appliedStyle == next) return;
            appliedStyle = next;
            Panel.AddThemeStyleboxOverride("panel",
                selected ? SelectedRow : highlighted ? HighlightRow : ready ? ReadyRow : NormalRow);
            Name.AddThemeColorOverride("font_color", selected || highlighted ? HudStyle.Gold.Lightened(.2f) : StsCream);
            InspectBtn.AddThemeStyleboxOverride("normal", selected ? BtnOpen : BtnNormal);
            InspectBtn.AddThemeColorOverride("font_color", selected ? HudStyle.Gold : HudStyle.Ink);
        }

        public void SetFontSize(int size) {
            int s = Math.Max(11, size - 1);
            Name.AddThemeFontSizeOverride("font_size", s);
            Energy.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 2));
            Stars.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 2));
            HpBar.SetFontSize(Math.Max(11, size - 2));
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

    internal sealed record PowerSnapshot(Texture2D? Icon, string Title, string DescriptionRich, int Amount, PowerType Type);
    internal sealed record RelicSnapshot(Texture2D? Icon, string Title, string DescriptionRich, bool ShowCounter, int Amount, RelicStatus Status, bool Used);
    internal sealed record PotionSnapshot(Texture2D? Icon, string Title, string DescriptionRich);
    internal sealed record AllySnapshot(
        ulong Id, Player? Player, string Name, string CharacterId, string CharacterTitle, Texture2D? CharacterIcon, bool Ready,
        int Hp, int MaxHp, int Block, bool HasCombatState, int Energy, int MaxEnergy,
        bool ShowStars, int Stars, PowerSnapshot[] Powers, IReadOnlyList<CardModel> Hand,
        RelicSnapshot[] Relics, PotionSnapshot[] Potions, int PotionCapacity,
        IReadOnlyList<CardModel> Deck, IReadOnlyList<CardModel> DrawCards, IReadOnlyList<CardModel> DiscardCards, IReadOnlyList<CardModel> ExhaustCards,
        CardPile? DeckPile, int IncomingDamage = 0);

    private readonly record struct DeckEntry(
        string Id, string Title, int Upgrade, string EnergyCost, string StarCost,
        int TypeOrder, int EnergySort, int StarSort, int RaritySort, int Count, CardModel Sample);

    private enum DeckPileTab { Deck, Draw, Discard, Exhaust }
    private enum DeckSortMode { Type, Cost, Rarity, Alpha }

    private static readonly StyleBoxFlat TabNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 10, 4, 6, 1);
    private static readonly StyleBoxFlat TabHover = HudStyle.Chip(new Color("#223a47ee"), HudStyle.Gold, 10, 4, 6, 1);
    private static readonly StyleBoxFlat TabActive = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 10, 4, 6, 2);

    private static readonly StyleBoxFlat SortNormal = HudStyle.Chip(new Color("#101b22cc"), HudStyle.StsRim.Darkened(.15f), 8, 3, 5, 1);
    private static readonly StyleBoxFlat SortActive = HudStyle.Chip(new Color("#2c2518ee"), HudStyle.Gold, 8, 3, 5, 2);

    private static readonly StyleBoxFlat PowerCellBuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Positive, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerCellDebuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Danger, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerCellNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 2, 2, 4, 1);
    private static readonly StyleBoxFlat ModalPowerBuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Positive, 6, 3, 5, 1);
    private static readonly StyleBoxFlat ModalPowerDebuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Danger, 6, 3, 5, 1);
    private static readonly StyleBoxFlat ModalPowerNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 6, 3, 5, 1);
    private static readonly Dictionary<CardType, StyleBoxFlat> HandTileStyles = new();

    private static StyleBoxFlat HandTileStyle(CardType type) {
        if (!HandTileStyles.TryGetValue(type, out var sb)) {
            sb = HudStyle.Chip(new Color("#14222ce8"), HudStyle.CardTypeColor(type), 4, 4, 6, 2);
            HandTileStyles[type] = sb;
        }
        return sb;
    }

    private readonly Control hudRoot;
    private readonly PanelContainer rosterPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop, Visible = false };
    private readonly VBoxContainer rosterList = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    // Full-screen STS2-styled inspection modal
    private readonly ColorRect modalBackdrop = new() {
        Color = new Color(0.02f, 0.04f, 0.06f, 0.84f),
        MouseFilter = Control.MouseFilterEnum.Stop,
        ZIndex = 100,
        Visible = false
    };
    private readonly PanelContainer modalPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly TextureRect modalCharIcon = HudIcons.MakeIcon(null, 36);
    private readonly Label modalPlayerTitle = HudStyle.OutlinedLabel(true, 4);
    private readonly Label modalCharSub = HudStyle.OutlinedLabel(true, 2);
    private readonly TextureRect modalReadyIcon = HudIcons.MakeIcon(HudIcons.CheckMark, 18);
    private readonly HBoxContainer switcherBar = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<SwitcherPill> switcherPool = new();

    private readonly PartyHpBar modalHpBar = new(176f, 24f, 14);
    private readonly HBoxContainer modalEnergyWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect modalEnergyIcon = HudIcons.MakeIcon(HudIcons.Energy(), 22);
    private readonly Label modalEnergyLabel = HudStyle.OutlinedLabel(true, 3);
    private readonly HBoxContainer modalStarWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect modalStarIcon = HudIcons.MakeIcon(HudIcons.Star, 20);
    private readonly Label modalStarLabel = HudStyle.OutlinedLabel(true, 3);
    private readonly Button modalNativeDeckBtn = new() { FocusMode = Control.FocusModeEnum.None, Visible = false, MouseDefaultCursorShape = Control.CursorShape.PointingHand };
    private readonly Button modalCloseBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    // Left sidebar (Powers + Relics + Potions)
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

    // Right main column: Hand strip (NCard) + Official STS2 Deck/Pile Viewer (color_tab_bar + NCard Grid / Compact List)
    private readonly VBoxContainer rightCol = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label handHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly ScrollContainer handScroll = new() { VerticalScrollMode = ScrollContainer.ScrollMode.Disabled, HorizontalScrollMode = ScrollContainer.ScrollMode.Auto };
    private readonly HBoxContainer handRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label handEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<NativeCardTile> handPool = new();

    // Official STS2 color_tab_bar styled pile + sort toolbar
    private readonly Control deckToolbarWrap = new() { CustomMinimumSize = new Vector2(0, 42), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect deckToolbarBg = new() { ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize, StretchMode = TextureRect.StretchModeEnum.Scale, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly (DeckPileTab Tab, Button Btn)[] pileTabButtons;
    private readonly (DeckSortMode Sort, Button Btn)[] sortButtons;
    private readonly Button viewToggleBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    private readonly HBoxContainer deckMetaRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label deckStatsLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly DeckRatioBar deckRatioBar = new();

    private readonly ScrollContainer deckScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill };
    private readonly VBoxContainer deckScrollBody = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HFlowContainer deckCardGrid = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly GridContainer deckListGrid = new() { Columns = 3, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly Label deckEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly List<NativeCardTile> deckCardPool = new();
    private readonly List<DeckRow> deckListPool = new();

    // Bottom-left official back button
    private readonly Button modalBackBtn = new() { FocusMode = Control.FocusModeEnum.None, MouseDefaultCursorShape = Control.CursorShape.PointingHand };

    private readonly CardHoverPreview preview;
    private readonly InfoHoverTooltip tooltip;
    private readonly Dictionary<ulong, AllyRow> rows = new();
    private readonly List<ulong> orderedIds = new();
    private readonly Dictionary<ulong, AllySnapshot> latestSnapshots = new();
    private NCreature? reticleOwner;
    private ulong? selectedAllyId;
    private CardPile? selectedDeckPile;
    private DeckPileTab activePileTab = DeckPileTab.Deck;
    private DeckSortMode activeSort = DeckSortMode.Type;
    private bool useCompactList;
    private float deckCardScale = 0.50f;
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

        rosterPanel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(new Color("#101b22dc"), HudStyle.StsRim.Darkened(.12f), 6, 6, 8, 1));
        rosterList.AddThemeConstantOverride("separation", 5);
        rosterPanel.AddChild(rosterList);
        hudRoot.AddChild(rosterPanel);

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
        btn.AddThemeStyleboxOverride("hover", TabHover);
        btn.AddThemeStyleboxOverride("pressed", SortActive);
        btn.AddThemeColorOverride("font_color", HudStyle.Ink);
        btn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        return btn;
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

        modalPanel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(new Color("#0e1a22fb"), HudStyle.Gold.Darkened(.1f), 18, 14, 12, 2));
        modalBackdrop.AddChild(modalPanel);

        var rootCol = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        rootCol.AddThemeConstantOverride("separation", 10);
        modalPanel.AddChild(rootCol);

        // Top Header (official NMultiplayerPlayerExpandedState style: Portrait + Cream Title + Switcher + Vitals + Close)
        var header = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        header.AddThemeConstantOverride("separation", 10);

        header.AddChild(modalCharIcon);
        var titleCol = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        titleCol.AddThemeConstantOverride("separation", 1);
        var nameRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        nameRow.AddThemeConstantOverride("separation", 6);
        modalPlayerTitle.AddThemeColorOverride("font_color", StsCream);
        nameRow.AddChild(modalPlayerTitle);
        modalReadyIcon.Visible = false;
        nameRow.AddChild(modalReadyIcon);
        titleCol.AddChild(nameRow);
        modalCharSub.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        titleCol.AddChild(modalCharSub);
        header.AddChild(titleCol);

        switcherBar.AddThemeConstantOverride("separation", 5);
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

        modalNativeDeckBtn.AddThemeStyleboxOverride("normal", TabNormal);
        modalNativeDeckBtn.AddThemeStyleboxOverride("hover", TabHover);
        modalNativeDeckBtn.AddThemeStyleboxOverride("pressed", TabActive);
        modalNativeDeckBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        modalNativeDeckBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        HudIcons.SetButtonIcon(modalNativeDeckBtn, HudIcons.DeckIcon, 18);
        modalNativeDeckBtn.Pressed += OpenNativeDeck;
        header.AddChild(modalNativeDeckBtn);

        modalCloseBtn.AddThemeStyleboxOverride("normal", TabNormal);
        modalCloseBtn.AddThemeStyleboxOverride("hover", TabHover);
        modalCloseBtn.AddThemeStyleboxOverride("pressed", TabActive);
        modalCloseBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        modalCloseBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        HudIcons.SetButtonIcon(modalCloseBtn, HudIcons.CloseX, 14);
        modalCloseBtn.Pressed += ClosePopover;
        header.AddChild(modalCloseBtn);
        rootCol.AddChild(header);

        rootCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        // Main Split: Left (Powers + Relics + Potions) | Right (Hand NCard strip + Official Deck/Pile Viewer)
        var body = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        body.AddThemeConstantOverride("separation", 14);
        rootCol.AddChild(body);

        leftCol.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        leftCol.AddThemeConstantOverride("separation", 8);
        body.AddChild(leftCol);

        powerHeading.AddThemeColorOverride("font_color", HudStyle.Positive.Lightened(.12f));
        leftCol.AddChild(powerHeading);
        modalPowerGrid.AddThemeConstantOverride("h_separation", 6);
        modalPowerGrid.AddThemeConstantOverride("v_separation", 6);
        leftCol.AddChild(modalPowerGrid);
        powerEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        powerEmpty.Visible = false;
        leftCol.AddChild(powerEmpty);

        leftCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        relicHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        leftCol.AddChild(relicHeading);
        relicGrid.AddThemeConstantOverride("h_separation", 6);
        relicGrid.AddThemeConstantOverride("v_separation", 6);
        relicScroll.AddChild(relicGrid);
        leftCol.AddChild(relicScroll);
        relicEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        relicEmpty.Visible = false;
        leftCol.AddChild(relicEmpty);

        leftCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        potionHeading.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.15f));
        leftCol.AddChild(potionHeading);
        potionGrid.AddThemeConstantOverride("h_separation", 6);
        potionGrid.AddThemeConstantOverride("v_separation", 6);
        leftCol.AddChild(potionGrid);
        potionEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        potionEmpty.Visible = false;
        leftCol.AddChild(potionEmpty);

        // Official-style Back button at bottom of left sidebar
        var backSpacer = new Control { CustomMinimumSize = new Vector2(0, 4), MouseFilter = Control.MouseFilterEnum.Ignore };
        leftCol.AddChild(backSpacer);
        modalBackBtn.AddThemeStyleboxOverride("normal", TabNormal);
        modalBackBtn.AddThemeStyleboxOverride("hover", TabHover);
        modalBackBtn.AddThemeStyleboxOverride("pressed", TabActive);
        modalBackBtn.AddThemeColorOverride("font_color", StsCream);
        modalBackBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        HudIcons.SetButtonIcon(modalBackBtn, HudIcons.BackButton ?? HudIcons.CloseX, 22);
        modalBackBtn.Pressed += ClosePopover;
        leftCol.AddChild(modalBackBtn);

        body.AddChild(new VSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        // Right Column
        rightCol.AddThemeConstantOverride("separation", 8);
        body.AddChild(rightCol);

        // Current Hand strip rendered with native STS2 NCards
        handHeading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.15f));
        rightCol.AddChild(handHeading);
        handRow.AddThemeConstantOverride("separation", 8);
        handScroll.AddChild(handRow);
        rightCol.AddChild(handScroll);
        handEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        handEmpty.Visible = false;
        rightCol.AddChild(handEmpty);

        rightCol.AddChild(new HSeparator { MouseFilter = Control.MouseFilterEnum.Ignore });

        // Official STS2 color_tab_bar Deck/Pile & Sort Toolbar
        if (HudIcons.ColorTabBar is { } tabBarTex) {
            deckToolbarBg.Texture = tabBarTex;
            deckToolbarBg.Modulate = new Color(0.85f, 0.92f, 0.98f, 0.85f);
            deckToolbarBg.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            deckToolbarWrap.AddChild(deckToolbarBg);
        }
        var barHBox = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        barHBox.OffsetLeft = 10; barHBox.OffsetRight = -10;
        barHBox.OffsetTop = 4; barHBox.OffsetBottom = -4;
        barHBox.AddThemeConstantOverride("separation", 6);
        deckToolbarWrap.AddChild(barHBox);

        foreach (var (tab, btn) in pileTabButtons) {
            var captured = tab;
            btn.Pressed += () => { activePileTab = captured; SyncModal(lastKo); };
            barHBox.AddChild(btn);
        }

        var flexSpacer = new Control { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        barHBox.AddChild(flexSpacer);

        foreach (var (sort, btn) in sortButtons) {
            var captured = sort;
            btn.Pressed += () => { activeSort = captured; SyncModal(lastKo); };
            barHBox.AddChild(btn);
        }

        viewToggleBtn.AddThemeStyleboxOverride("normal", SortNormal);
        viewToggleBtn.AddThemeStyleboxOverride("hover", TabHover);
        viewToggleBtn.AddThemeStyleboxOverride("pressed", SortActive);
        viewToggleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        viewToggleBtn.Pressed += () => { useCompactList = !useCompactList; SyncModal(lastKo); };
        barHBox.AddChild(viewToggleBtn);
        rightCol.AddChild(deckToolbarWrap);

        // Deck composition summary + ratio bar
        deckMetaRow.AddThemeConstantOverride("separation", 10);
        deckStatsLabel.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.12f));
        deckMetaRow.AddChild(deckStatsLabel);
        deckMetaRow.AddChild(deckRatioBar);
        rightCol.AddChild(deckMetaRow);

        // Card collection scroll area (NCard Grid or Compact List)
        deckCardGrid.AddThemeConstantOverride("h_separation", 10);
        deckCardGrid.AddThemeConstantOverride("v_separation", 10);
        deckListGrid.AddThemeConstantOverride("h_separation", 6);
        deckListGrid.AddThemeConstantOverride("v_separation", 4);
        deckScrollBody.AddChild(deckCardGrid);
        deckScrollBody.AddChild(deckListGrid);
        deckScroll.AddChild(deckScrollBody);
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
        int micro = Math.Max(10, fontSize - 2);
        modalPlayerTitle.AddThemeFontSizeOverride("font_size", fontSize + 7);
        modalCharSub.AddThemeFontSizeOverride("font_size", sub);
        modalHpBar.SetFontSize(fontSize);
        modalEnergyLabel.AddThemeFontSizeOverride("font_size", fontSize + 2);
        modalStarLabel.AddThemeFontSizeOverride("font_size", fontSize + 1);
        modalNativeDeckBtn.AddThemeFontSizeOverride("font_size", sub);
        modalCloseBtn.AddThemeFontSizeOverride("font_size", sub);
        modalBackBtn.AddThemeFontSizeOverride("font_size", fontSize);
        handHeading.AddThemeFontSizeOverride("font_size", head);
        handEmpty.AddThemeFontSizeOverride("font_size", sub);
        powerHeading.AddThemeFontSizeOverride("font_size", head);
        powerEmpty.AddThemeFontSizeOverride("font_size", sub);
        relicHeading.AddThemeFontSizeOverride("font_size", head);
        relicEmpty.AddThemeFontSizeOverride("font_size", sub);
        potionHeading.AddThemeFontSizeOverride("font_size", head);
        potionEmpty.AddThemeFontSizeOverride("font_size", sub);
        deckStatsLabel.AddThemeFontSizeOverride("font_size", micro);
        deckEmpty.AddThemeFontSizeOverride("font_size", sub);
        foreach (var (_, b) in pileTabButtons) b.AddThemeFontSizeOverride("font_size", micro);
        foreach (var (_, b) in sortButtons) b.AddThemeFontSizeOverride("font_size", micro);
        viewToggleBtn.AddThemeFontSizeOverride("font_size", micro);
        foreach (var pill in switcherPool) pill.Btn.AddThemeFontSizeOverride("font_size", sub);
        foreach (var chip in modalPowerPool) chip.Text.AddThemeFontSizeOverride("font_size", sub);
        foreach (var row in deckListPool) {
            row.Cost.AddThemeFontSizeOverride("font_size", micro);
            row.StarCost.AddThemeFontSizeOverride("font_size", micro);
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
            ui.InspectBtn.Text = lastKo ? $"패 {handCount}" : $"Hand {handCount}";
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

    public void Sync(Player[] others, bool ko, int incomingAoeDamage = 0) {
        if (others.Length == 0) {
            SyncSnapshots(Array.Empty<AllySnapshot>(), ko);
            return;
        }
        var manager = CombatManager.Instance;
        var snaps = new AllySnapshot[others.Length];
        for (int idx = 0; idx < others.Length; idx++) {
            var ally = others[idx];
            string name = RunReader.Text(() => PlatformUtil.GetPlayerNameRaw(RunManager.Instance.NetService.Platform, ally.NetId), ally.Creature.Name);
            string charId = "";
            string charTitle = "";
            Texture2D? icon = null;
            try { charId = ally.Character.Id.Entry; } catch (Exception) { }
            try { charTitle = RunReader.Text(() => ally.Character.Title.GetFormattedText(), charId); } catch (Exception) { }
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
                    RunReader.PowerRawDescription(p),
                    p.DisplayAmount,
                    pType);
            }).ToArray();

            var relics = ally.Relics.Select(SnapshotRelic).ToArray();
            var potions = ally.Potions.Where(p => p != null).Select(SnapshotPotion).ToArray();
            int potionCap = 0;
            try { potionCap = ally.PotionSlots.Count; } catch (Exception) { potionCap = potions.Length; }

            var hand = pcs?.Hand.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            var drawCards = pcs?.DrawPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            var discardCards = pcs?.DiscardPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            var exhaustCards = pcs?.ExhaustPile.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            var deckPile = ally.Deck;
            var deckCards = deckPile?.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            bool showStars = pcs != null && (ally.Character.ShouldAlwaysShowStarCounter || pcs.Stars > 0);
            snaps[idx] = new AllySnapshot(
                ally.NetId, ally, name, charId, charTitle, icon, ready,
                c.CurrentHp, c.MaxHp, c.Block,
                pcs != null, pcs?.Energy ?? 0, pcs?.MaxEnergy ?? 0,
                showStars, pcs?.Stars ?? 0, powers, hand,
                relics, potions, potionCap, deckCards, drawCards, discardCards, exhaustCards, deckPile, incomingAoeDamage);
        }
        SyncSnapshots(snaps, ko);
    }

    public void SyncPreview(Player me, PlayerCombatState pcs, int count, bool ko, int incomingAoeDamage = 0) {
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
                    string desc = RunReader.Text(() => r.DynamicDescription.GetFormattedText(), "");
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
                    string desc = RunReader.Text(() => p.DynamicDescription.GetFormattedText(), "");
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
                    string desc = RunReader.PowerRawDescription(p, amt);
                    if (desc.Contains('{')) continue;
                    buffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc, amt, PowerType.Buff));
                } else if (pType == PowerType.Debuff && debuffs.Count < 3) {
                    int amt = debuffs.Count + 1;
                    string desc = RunReader.PowerRawDescription(p, amt);
                    if (desc.Contains('{')) continue;
                    debuffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc, amt, PowerType.Debuff));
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
            string chId = "";
            try { icon = ch.IconTexture; chId = ch.Id.Entry; } catch (Exception) { }
            string chName = RunReader.Text(() => ch.Title.GetFormattedText(), $"Ally {i + 1}");
            if (i == 0) {
                var pw = buffs.Take(2).Concat(debuffs.Take(1)).ToArray();
                snaps.Add(new AllySnapshot(90001UL, null, ko ? $"아군1·{chName}" : $"Ally1·{chName}", chId, chName, icon, false,
                    58, 70, 12, true, 2, 3, false, 0, pw, SliceCards(cardPool, 0, 5),
                    SliceRelics(0, 6), SlicePotions(0, 2), 3,
                    SliceCards(deckSrc, 0, Math.Max(10, Math.Min(16, deckSrc.Count))),
                    SliceCards(deckSrc, 0, 7), SliceCards(deckSrc, 4, 4), Array.Empty<CardModel>(), me.Deck, incomingAoeDamage));
            } else if (i == 1) {
                var pw = buffs.Skip(1).Take(1).Concat(debuffs.Take(2)).ToArray();
                snaps.Add(new AllySnapshot(90002UL, null, ko ? $"아군2·{chName}" : $"Ally2·{chName}", chId, chName, icon, true,
                    22, 75, 0, true, 0, 3, true, 3, pw, SliceCards(cardPool, 2, 6),
                    SliceRelics(2, 4), SlicePotions(1, 1), 3,
                    SliceCards(deckSrc, 3, Math.Max(8, Math.Min(14, deckSrc.Count))),
                    SliceCards(deckSrc, 2, 4), SliceCards(deckSrc, 6, 6), SliceCards(deckSrc, 0, 1), me.Deck, incomingAoeDamage));
            } else {
                snaps.Add(new AllySnapshot(90003UL, null, ko ? $"아군3·{chName}" : $"Ally3·{chName}", chId, chName, icon, false,
                    76, 80, 24, true, 4, 3, false, 0, Array.Empty<PowerSnapshot>(), SliceCards(cardPool, 4, 4),
                    SliceRelics(4, 5), SlicePotions(0, 3), 3,
                    SliceCards(deckSrc, 1, Math.Max(12, Math.Min(18, deckSrc.Count))),
                    SliceCards(deckSrc, 1, 9), SliceCards(deckSrc, 5, 2), Array.Empty<CardModel>(), me.Deck, incomingAoeDamage));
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
            RunReader.Text(() => relic.DynamicDescription.GetFormattedText(), ""),
            showCounter, amount, status, used);
    }

    private static PotionSnapshot SnapshotPotion(PotionModel potion) {
        Texture2D? icon = null;
        try { icon = potion.Image; } catch (Exception) { }
        return new PotionSnapshot(
            icon,
            RunReader.Text(() => potion.Title.GetFormattedText(), potion.Id.Entry),
            RunReader.Text(() => potion.DynamicDescription.GetFormattedText(), ""));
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

        const int maxRowPowers = 5;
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
            ui.ReadyBadge.Visible = ally.Ready;
            ui.SetReady(ally.Ready);
            bool open = selectedAllyId == ally.Id && modalBackdrop.Visible;
            ui.SetSelected(open);

            ui.HpBar.SetValues(ally.Hp, ally.MaxHp, ally.Block, ally.IncomingDamage);

            ui.EnergyWrap.Visible = ally.HasCombatState;
            if (ally.HasCombatState) {
                var eTex = HudIcons.Energy(ally.CharacterId);
                if (ui.EnergyIcon.Texture != eTex) ui.EnergyIcon.Texture = eTex;
                HudStyle.SetText(ui.Energy, $"{ally.Energy}/{ally.MaxEnergy}");
                ui.Energy.AddThemeColorOverride("font_color", ally.Energy <= 0 ? HudStyle.Muted : HudStyle.EnergyRim);
                ui.StarWrap.Visible = ally.ShowStars;
                if (ally.ShowStars) HudStyle.SetText(ui.Stars, ally.Stars.ToString());
            } else {
                ui.StarWrap.Visible = false;
            }

            ui.Powers.Visible = ally.Powers.Length > 0;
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
                cell.Box.AddThemeStyleboxOverride("panel",
                    p.Type == PowerType.Debuff ? PowerCellDebuff : p.Type == PowerType.Buff ? PowerCellBuff : PowerCellNeutral);
                cell.Amount.Visible = p.Amount != 0;
                if (cell.Amount.Visible) HudStyle.SetText(cell.Amount, p.Amount.ToString());
                cell.TipIcon = p.Icon;
                cell.TipTitle = p.Title;
                cell.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
                cell.TipBody = p.DescriptionRich;
                cell.TipAccent = edge;
            }
            int extraPowers = ally.Powers.Length - shownPowers;
            ui.MorePowers.Visible = extraPowers > 0;
            if (ui.MorePowers.Visible) HudStyle.SetText(ui.MorePowers, $"+{extraPowers}");

            ui.InspectBtn.Text = ko ? $"패 {ally.Hand.Count}" : $"Hand {ally.Hand.Count}";
            ui.InspectBtn.TooltipText = ko
                ? "클릭하여 아군 손패·유물·보유 덱 상세 보기"
                : "Click to open STS2 ally hand, relics & deck viewer";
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

        // Header identity
        if (modalCharIcon.Texture != ally.CharacterIcon) modalCharIcon.Texture = ally.CharacterIcon;
        HudStyle.SetText(modalPlayerTitle, ally.Name);
        HudStyle.SetText(modalCharSub, ally.Ready
            ? (ko ? $"{ally.CharacterTitle} · 턴 종료 준비" : $"{ally.CharacterTitle} · Ready")
            : ally.CharacterTitle);
        modalReadyIcon.Visible = ally.Ready;

        // Ally switcher pills
        while (switcherPool.Count < orderedIds.Count) {
            var pill = new SwitcherPill();
            pill.Btn.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 1));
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
            pill.Btn.Visible = i < orderedIds.Count && orderedIds.Count > 1;
            if (!pill.Btn.Visible) continue;
            ulong aid = orderedIds[i];
            var snap = latestSnapshots[aid];
            pill.AllyId = aid;
            bool active = aid == id;
            pill.Btn.Text = snap.Name;
            pill.Btn.Icon = snap.CharacterIcon;
            pill.Btn.ExpandIcon = false;
            pill.Btn.AddThemeStyleboxOverride("normal", active ? TabActive : TabNormal);
            pill.Btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold : HudStyle.Ink);
        }

        // Vitals in header (official HP bar + Energy orb + Star)
        modalHpBar.SetValues(ally.Hp, ally.MaxHp, ally.Block, ally.IncomingDamage);
        modalEnergyWrap.Visible = ally.HasCombatState;
        if (ally.HasCombatState) {
            var eTex = HudIcons.Energy(ally.CharacterId);
            if (modalEnergyIcon.Texture != eTex) modalEnergyIcon.Texture = eTex;
            HudStyle.SetText(modalEnergyLabel, $"{ally.Energy}/{ally.MaxEnergy}");
        }
        modalStarWrap.Visible = ally.ShowStars;
        if (ally.ShowStars) HudStyle.SetText(modalStarLabel, ally.Stars.ToString());

        modalNativeDeckBtn.Visible = selectedDeckPile != null;
        if (modalNativeDeckBtn.Visible) modalNativeDeckBtn.Text = ko ? "기본 덱 화면" : "Native Deck";
        modalCloseBtn.Text = ko ? "닫기" : "Close";
        modalBackBtn.Text = ko ? "돌아가기 (Esc)" : "Back (Esc)";

        // Left column: Active Powers
        HudStyle.SetText(powerHeading, ko ? $"적용 중인 효과 ({ally.Powers.Length})" : $"Active Powers ({ally.Powers.Length})");
        modalPowerGrid.Visible = ally.Powers.Length > 0;
        powerEmpty.Visible = ally.Powers.Length == 0;
        if (powerEmpty.Visible) HudStyle.SetText(powerEmpty, ko ? "적용 중인 효과 없음" : "No active powers");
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
            chip.Box.AddThemeStyleboxOverride("panel",
                p.Type == PowerType.Debuff ? ModalPowerDebuff : p.Type == PowerType.Buff ? ModalPowerBuff : ModalPowerNeutral);
            HudStyle.SetText(chip.Text, p.Amount != 0 ? $"{p.Title} {p.Amount}" : p.Title);
            chip.Text.AddThemeColorOverride("font_color", edge.Lightened(.18f));
            chip.TipIcon = p.Icon;
            chip.TipTitle = p.Title;
            chip.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
            chip.TipBody = p.DescriptionRich;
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
            cell.EmptySlot = false;
            if (cell.Icon.Texture != r.Icon) cell.Icon.Texture = r.Icon;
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

        // Left column: Potions (renders empty belt slots as well!)
        int totalPotionSlots = Math.Max(ally.PotionCapacity, ally.Potions.Length);
        HudStyle.SetText(potionHeading, ko
            ? $"보유 포션 ({ally.Potions.Length}/{totalPotionSlots})"
            : $"Potions ({ally.Potions.Length}/{totalPotionSlots})");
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
            if (i < ally.Potions.Length) {
                var p = ally.Potions[i];
                cell.EmptySlot = false;
                if (cell.Icon.Texture != p.Icon) cell.Icon.Texture = p.Icon;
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

        // Right column Top: Current Hand (authentic NCard tiles)
        var hand = ally.Hand;
        HudStyle.SetText(handHeading, ko ? $"현재 손패 ({hand.Count})" : $"Current Hand ({hand.Count})");
        handScroll.Visible = hand.Count > 0;
        handEmpty.Visible = hand.Count == 0;
        if (handEmpty.Visible) HudStyle.SetText(handEmpty, ko ? "현재 손에 들고 있는 카드가 없습니다." : "No cards in hand.");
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

        // Right column Bottom: Official STS2 Pile Tabs + Sort Bar + NCard Grid / List
        foreach (var (tab, btn) in pileTabButtons) {
            int cnt = tab switch {
                DeckPileTab.Deck => ally.Deck.Count,
                DeckPileTab.Draw => ally.DrawCards.Count,
                DeckPileTab.Discard => ally.DiscardCards.Count,
                DeckPileTab.Exhaust => ally.ExhaustCards.Count,
                _ => 0
            };
            btn.Visible = tab == DeckPileTab.Deck || ally.HasCombatState;
            btn.Text = tab switch {
                DeckPileTab.Deck => ko ? $"전체 덱 ({cnt})" : $"Deck ({cnt})",
                DeckPileTab.Draw => ko ? $"뽑을 카드 ({cnt})" : $"Draw ({cnt})",
                DeckPileTab.Discard => ko ? $"버린 카드 ({cnt})" : $"Discard ({cnt})",
                DeckPileTab.Exhaust => ko ? $"소멸 ({cnt})" : $"Exhaust ({cnt})",
                _ => ""
            };
            bool active = activePileTab == tab;
            btn.AddThemeStyleboxOverride("normal", active ? SortActive : SortNormal);
            btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.15f) : HudStyle.Ink);
        }
        foreach (var (sort, btn) in sortButtons) {
            btn.Text = sort switch {
                DeckSortMode.Type => ko ? "유형순" : "Type",
                DeckSortMode.Cost => ko ? "비용순" : "Cost",
                DeckSortMode.Rarity => ko ? "희귀도" : "Rarity",
                DeckSortMode.Alpha => ko ? "이름순" : "A–Z",
                _ => ""
            };
            bool active = activeSort == sort;
            btn.AddThemeStyleboxOverride("normal", active ? SortActive : SortNormal);
            btn.AddThemeColorOverride("font_color", active ? HudStyle.Gold.Lightened(.15f) : HudStyle.Muted);
        }
        HudIcons.SetButtonIcon(viewToggleBtn, useCompactList ? HudIcons.ViewGrid : HudIcons.ViewList, 14);
        viewToggleBtn.Text = "";
        viewToggleBtn.TooltipText = useCompactList
            ? (ko ? "공식 카드 그리드로 보기" : "Switch to STS2 card grid")
            : (ko ? "컴팩트 리스트로 보기" : "Switch to compact list");

        var (activeCards, activePileType) = activePileTab switch {
            DeckPileTab.Draw => (ally.DrawCards, PileType.Draw),
            DeckPileTab.Discard => (ally.DiscardCards, PileType.Discard),
            DeckPileTab.Exhaust => (ally.ExhaustCards, PileType.Exhaust),
            _ => (ally.Deck, PileType.Deck)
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
            ? $"파워 {nPwr} · 공격 {nAtk} · 스킬 {nSkl}" + (nOth > 0 ? $" · 기타 {nOth}" : "") + $"  |  평균 비용 {avgStr}"
            : $"Power {nPwr} · Attack {nAtk} · Skill {nSkl}" + (nOth > 0 ? $" · Other {nOth}" : "") + $"  |  Avg Cost {avgStr}");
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

        var entries = (activeSort switch {
            DeckSortMode.Cost => grouped.OrderBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.TypeOrder).ThenBy(e => e.Title, StringComparer.CurrentCulture),
            DeckSortMode.Rarity => grouped.OrderBy(e => e.RaritySort).ThenBy(e => e.TypeOrder).ThenBy(e => e.EnergySort).ThenBy(e => e.Title, StringComparer.CurrentCulture),
            DeckSortMode.Alpha => grouped.OrderBy(e => e.Title, StringComparer.CurrentCulture).ThenBy(e => e.Upgrade),
            _ => grouped.OrderBy(e => e.TypeOrder).ThenBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.Title, StringComparer.CurrentCulture)
        }).ToList();

        deckScroll.Visible = entries.Count > 0;
        deckEmpty.Visible = entries.Count == 0;
        if (deckEmpty.Visible) HudStyle.SetText(deckEmpty, ko ? "표시할 카드가 없습니다." : "No cards in this pile.");

        deckCardGrid.Visible = !useCompactList;
        deckListGrid.Visible = useCompactList;

        if (!useCompactList) {
            // Authentic STS2 NCard Grid!
            while (deckCardPool.Count < entries.Count) {
                var tile = new NativeCardTile(preview, CardHoverPreview.Placement.Left, deckCardScale, deckScroll);
                deckCardGrid.AddChild(tile.Box);
                deckCardPool.Add(tile);
            }
            for (int i = 0; i < deckCardPool.Count; i++) {
                var tile = deckCardPool[i];
                tile.Box.Visible = i < entries.Count;
                if (!tile.Box.Visible) { tile.Card = null; continue; }
                tile.SetScale(deckCardScale);
                tile.Bind(entries[i].Sample, activePileType, entries[i].Count, ko);
            }
        } else {
            // Compact list view with official Energy/Star icons
            var energyIconTex = HudIcons.Energy(ally.CharacterId);
            while (deckListPool.Count < entries.Count) {
                var row = new DeckRow(preview, deckScroll);
                int sub = Math.Max(11, fontSize - 1);
                int micro = Math.Max(10, fontSize - 2);
                row.Cost.AddThemeFontSizeOverride("font_size", micro);
                row.StarCost.AddThemeFontSizeOverride("font_size", micro);
                row.Title.AddThemeFontSizeOverride("font_size", sub);
                row.Count.AddThemeFontSizeOverride("font_size", sub);
                deckListGrid.AddChild(row.Box);
                deckListPool.Add(row);
            }
            for (int i = 0; i < deckListPool.Count; i++) {
                var row = deckListPool[i];
                row.Box.Visible = i < entries.Count;
                if (!row.Box.Visible) { row.Card = null; continue; }
                var e = entries[i];
                row.Card = e.Sample;
                row.Pile = activePileType;
                row.Ko = ko;
                Color accent = HudStyle.CardTypeColor(e.Sample.Type);
                if (row.Accent != accent) { row.Accent = accent; row.Overlay.QueueRedraw(); }
                Texture2D? art = null;
                try { art = e.Sample.Portrait; } catch (Exception) { }
                if (row.Art.Texture != art) row.Art.Texture = art;

                bool hasEnergy = e.EnergyCost.Length > 0;
                row.CostIcon.Visible = hasEnergy;
                if (hasEnergy && row.CostIcon.Texture != energyIconTex) row.CostIcon.Texture = energyIconTex;
                row.Cost.Visible = hasEnergy;
                if (hasEnergy) HudStyle.SetText(row.Cost, e.EnergyCost);

                bool hasStar = e.StarCost.Length > 0;
                row.StarIcon.Visible = hasStar;
                row.StarCost.Visible = hasStar;
                if (hasStar) HudStyle.SetText(row.StarCost, e.StarCost);

                HudStyle.SetText(row.Title, e.Title);
                row.Title.AddThemeColorOverride("font_color", e.Upgrade > 0 ? HudStyle.Positive : StsCream);
                row.Count.Visible = e.Count > 1;
                if (row.Count.Visible) HudStyle.SetText(row.Count, $"×{e.Count}");
            }
        }
    }

    private static int TypeOrder(CardType type) => type switch {
        CardType.Power => 0,
        CardType.Attack => 1,
        CardType.Skill => 2,
        CardType.Curse or CardType.Status => 3,
        _ => 4
    };

    private static int RarityOrder(CardRarity rarity) => rarity switch {
        CardRarity.Ancient => 0,
        CardRarity.Rare => 1,
        CardRarity.Uncommon => 2,
        CardRarity.Common => 3,
        CardRarity.Basic => 4,
        _ => 5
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

        float maxWidth = Math.Max(260f, rightX - leftX);
        float upperWidth = Math.Min(540f, maxWidth);
        float lowerWidth = Math.Min(400f, upperWidth);
        float desiredWidth = Math.Clamp(maxWidth * 0.64f, lowerWidth, upperWidth);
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

        float maxModalW = Math.Max(320f, Math.Min(1560f, viewport.X - 40f));
        float minModalW = Math.Min(780f, maxModalW);
        float modalW = Math.Clamp(viewport.X * 0.88f, minModalW, maxModalW);
        float maxModalH = Math.Max(280f, Math.Min(920f, viewport.Y - 40f));
        float minModalH = Math.Min(520f, maxModalH);
        float modalH = Math.Clamp(viewport.Y * 0.86f, minModalH, maxModalH);
        float innerW = modalW - 40f;

        float leftW = Math.Clamp(innerW * 0.28f, 230f, 380f);
        leftCol.CustomMinimumSize = new Vector2(leftW, 0);

        float rightW = Math.Max(420f, innerW - leftW - 22f);
        deckListGrid.Columns = rightW >= 640f ? 3 : 2;
        // Scale NCard cleanly so 4~5 cards fit horizontally in the deck grid
        int targetCols = rightW >= 920f ? 5 : rightW >= 680f ? 4 : 3;
        float slotW = (rightW - 24f - (targetCols - 1) * 10f) / targetCols;
        float nextScale = Math.Clamp((slotW - 4f) / 300f, 0.42f, 0.58f);
        if (Math.Abs(nextScale - deckCardScale) > 0.01f) {
            deckCardScale = nextScale;
            foreach (var tile in deckCardPool) tile.SetScale(deckCardScale);
        }

        modalPanel.Size = new Vector2(modalW, modalH);
        modalPanel.Position = new Vector2((viewport.X - modalW) * 0.5f, (viewport.Y - modalH) * 0.5f);
    }

    public void Dispose() {
        ClosePopover();
        ClearHighlight();
        foreach (var tile in handPool) tile.Dispose();
        handPool.Clear();
        foreach (var tile in deckCardPool) tile.Dispose();
        deckCardPool.Clear();
        foreach (var ui in rows.Values)
            if (GodotObject.IsInstanceValid(ui.Panel)) ui.Panel.QueueFree();
        rows.Clear();
        if (GodotObject.IsInstanceValid(modalBackdrop)) modalBackdrop.QueueFree();
        if (GodotObject.IsInstanceValid(rosterPanel)) rosterPanel.QueueFree();
    }
}
