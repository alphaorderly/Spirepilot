using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

// Ultra-compact top-right multiplayer ally strip in STS2 deep-teal/ink style:
// Row 1: [CharIcon+✓] Name  ♥HP/Max  🛡Block  ⚡E/Max  ★Stars
// Row 2 (optional): PowerModel.Icon (20px) + stack count -> instant readable InfoHoverTooltip below
// Row 3: CardModel.Portrait mini thumbnails (30x36) -> enlarged NCard via CardHoverPreview.
internal sealed class CombatPartyBar : IDisposable {
    private sealed class PowerCell {
        public readonly PanelContainer Box = new() { CustomMinimumSize = new Vector2(22, 22), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            CustomMinimumSize = new Vector2(18, 18),
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Amount = HudStyle.OutlinedLabel(true, 3);
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Iron;

        public PowerCell(InfoHoverTooltip tooltip) {
            var wrap = new Control { CustomMinimumSize = new Vector2(18, 18), MouseFilter = Control.MouseFilterEnum.Ignore };
            Icon.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            wrap.AddChild(Icon);
            Amount.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.BottomRight);
            Amount.GrowHorizontal = Control.GrowDirection.Begin;
            Amount.GrowVertical = Control.GrowDirection.Begin;
            Amount.HorizontalAlignment = HorizontalAlignment.Right;
            Amount.AddThemeFontSizeOverride("font_size", 11);
            wrap.AddChild(Amount);
            Box.AddChild(wrap);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private sealed class HandThumb {
        public readonly PanelContainer Box = new() { CustomMinimumSize = new Vector2(30, 36), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
        public readonly Label FallbackGlyph = HudStyle.OutlinedLabel(true, 2);
        public CardModel? Card;
        public bool Ko;

        public HandThumb(CardHoverPreview preview) {
            var wrap = new Control { CustomMinimumSize = new Vector2(26, 32), ClipContents = true, MouseFilter = Control.MouseFilterEnum.Ignore };
            Art.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            wrap.AddChild(Art);

            FallbackGlyph.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            FallbackGlyph.HorizontalAlignment = HorizontalAlignment.Center;
            FallbackGlyph.VerticalAlignment = VerticalAlignment.Center;
            FallbackGlyph.AddThemeFontSizeOverride("font_size", 11);
            FallbackGlyph.AddThemeColorOverride("font_color", HudStyle.Muted);
            wrap.AddChild(FallbackGlyph);

            Cost.Position = new Vector2(1, 0);
            Cost.AddThemeFontSizeOverride("font_size", 10);
            Cost.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0c141ad8"), HudStyle.Gold, 3, 0, 3, 1));
            wrap.AddChild(Cost);
            Box.AddChild(wrap);

            Box.MouseEntered += () => { if (Card != null) preview.Show(Card, PileType.Hand, Box, CardHoverPreview.Placement.Below, Ko); };
            Box.MouseExited += () => { if (Card != null) preview.Hide(Card); };
        }
    }

    private sealed class AllyCard {
        public readonly PanelContainer Panel = new() { MouseFilter = Control.MouseFilterEnum.Stop };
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
        public readonly HFlowContainer Powers = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly HFlowContainer Hand = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<PowerCell> PowerPool = new();
        public readonly List<HandThumb> HandPool = new();

        public AllyCard(string name, Texture2D? icon) {
            Panel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTeal, HudStyle.StsBorder, 8, 5, 6, 2));
            var root = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            root.AddThemeConstantOverride("separation", 4);
            Panel.AddChild(root);

            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 5);
            root.AddChild(row);

            var avatar = new Control { CustomMinimumSize = new Vector2(20, 20), MouseFilter = Control.MouseFilterEnum.Ignore };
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
            Name.CustomMinimumSize = new Vector2(44, 0);
            Name.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Name.ClipText = true;
            Name.AddThemeColorOverride("font_color", HudStyle.Ink);
            row.AddChild(Name);

            Hp.AddThemeColorOverride("font_color", HudStyle.Ink);
            Block.AddThemeColorOverride("font_color", HudStyle.Block);
            Energy.AddThemeColorOverride("font_color", HudStyle.Gold);
            Stars.AddThemeColorOverride("font_color", HudStyle.Star);
            row.AddChild(Hp);
            row.AddChild(Block);
            row.AddChild(Energy);
            row.AddChild(Stars);

            Powers.AddThemeConstantOverride("h_separation", 3);
            Powers.AddThemeConstantOverride("v_separation", 2);
            root.AddChild(Powers);

            Hand.AddThemeConstantOverride("h_separation", 3);
            Hand.AddThemeConstantOverride("v_separation", 2);
            root.AddChild(Hand);
        }

        public void SetFontSize(int size) {
            int s = Math.Max(11, size - 2);
            Name.AddThemeFontSizeOverride("font_size", s);
            Hp.AddThemeFontSizeOverride("font_size", s);
            Block.AddThemeFontSizeOverride("font_size", s);
            Energy.AddThemeFontSizeOverride("font_size", s);
            Stars.AddThemeFontSizeOverride("font_size", s);
        }
    }

    private readonly HFlowContainer strip = new() {
        Alignment = FlowContainer.AlignmentMode.End,
        MouseFilter = Control.MouseFilterEnum.Ignore,
        Visible = false
    };
    private readonly CardHoverPreview preview;
    private readonly InfoHoverTooltip tooltip;
    private readonly Dictionary<ulong, AllyCard> cards = new();
    private int fontSize = 14;

    public bool Visible => GodotObject.IsInstanceValid(strip) && strip.Visible;
    public Rect2 Rect => Visible ? strip.GetRect() : default;

    public CombatPartyBar(Control hudRoot, CardHoverPreview hoverPreview, InfoHoverTooltip infoTooltip) {
        preview = hoverPreview;
        tooltip = infoTooltip;
        strip.AddThemeConstantOverride("h_separation", 6);
        strip.AddThemeConstantOverride("v_separation", 6);
        hudRoot.AddChild(strip);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        foreach (var ally in cards.Values) ally.SetFontSize(fontSize);
    }

    internal sealed record PowerSnapshot(Texture2D? Icon, string Title, string Description, int Amount, PowerType Type);
    internal sealed record AllySnapshot(
        ulong Id, string Name, Texture2D? CharacterIcon, bool Ready,
        int Hp, int MaxHp, int Block, bool HasCombatState, int Energy, int MaxEnergy,
        bool ShowStars, int Stars, PowerSnapshot[] Powers, IReadOnlyList<CardModel> Hand);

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
                    HudStyle.GameText(RunReader.Text(() => p.SmartDescription.GetFormattedText(), "")),
                    p.DisplayAmount,
                    pType);
            }).ToArray();
            var hand = pcs?.Hand.Cards ?? (IReadOnlyList<CardModel>)Array.Empty<CardModel>();
            bool showStars = pcs != null && (ally.Character.ShouldAlwaysShowStarCounter || pcs.Stars > 0);
            snaps[idx] = new AllySnapshot(
                ally.NetId, name, icon, ready,
                c.CurrentHp, c.MaxHp, c.Block,
                pcs != null, pcs?.Energy ?? 0, pcs?.MaxEnergy ?? 0,
                showStars, pcs?.Stars ?? 0, powers, hand);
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
                    buffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                        HudStyle.GameText(RunReader.Text(() => p.Description.GetFormattedText(), "")), buffs.Count + 2, PowerType.Buff));
                } else if (pType == PowerType.Debuff && debuffs.Count < 3) {
                    debuffs.Add(new PowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                        HudStyle.GameText(RunReader.Text(() => p.Description.GetFormattedText(), "")), debuffs.Count + 1, PowerType.Debuff));
                }
            }
        } catch (Exception) { }

        IReadOnlyList<CardModel> SliceCards(int start, int take) {
            if (cardPool.Count == 0) return Array.Empty<CardModel>();
            var list = new List<CardModel>(take);
            for (int k = 0; k < take; k++) list.Add(cardPool[(start + k) % cardPool.Count]);
            return list;
        }

        var snaps = new List<AllySnapshot>(count);
        for (int i = 0; i < Math.Min(count, 3); i++) {
            var ch = charPool[i % charPool.Count];
            Texture2D? icon = null;
            try { icon = ch.IconTexture; } catch (Exception) { }
            string chName = RunReader.Text(() => ch.Title.GetFormattedText(), $"Ally {i + 1}");
            if (i == 0) {
                var pw = buffs.Take(2).Concat(debuffs.Take(1)).ToArray();
                snaps.Add(new AllySnapshot(90001UL, ko ? $"더미1·{chName}" : $"Bot1·{chName}", icon, false,
                    58, 70, 12, true, 2, 3, false, 0, pw, SliceCards(0, 5)));
            } else if (i == 1) {
                var pw = buffs.Skip(1).Take(1).Concat(debuffs.Take(2)).ToArray();
                snaps.Add(new AllySnapshot(90002UL, ko ? $"더미2·{chName}" : $"Bot2·{chName}", icon, true,
                    22, 75, 0, true, 0, 3, true, 3, pw, SliceCards(2, 6)));
            } else {
                snaps.Add(new AllySnapshot(90003UL, ko ? $"더미3·{chName}" : $"Bot3·{chName}", icon, false,
                    76, 80, 24, true, 4, 3, false, 0, Array.Empty<PowerSnapshot>(), SliceCards(4, 4)));
            }
        }
        SyncSnapshots(snaps.ToArray(), ko);
    }

    private void SyncSnapshots(AllySnapshot[] allies, bool ko) {
        foreach (var id in cards.Keys.Where(id => allies.All(p => p.Id != id)).ToArray()) {
            var old = cards[id].Panel;
            old.Hide(); old.QueueFree();
            cards.Remove(id);
        }
        strip.Visible = allies.Length > 0;
        if (allies.Length == 0) return;

        foreach (var ally in allies) {
            if (!cards.TryGetValue(ally.Id, out var ui)) {
                ui = new AllyCard(ally.Name, ally.CharacterIcon);
                ui.SetFontSize(fontSize);
                strip.AddChild(ui.Panel);
                cards[ally.Id] = ui;
            }
            if (ui.Portrait.Texture != ally.CharacterIcon) ui.Portrait.Texture = ally.CharacterIcon;
            HudStyle.SetText(ui.Name, ally.Name);
            ui.ReadyMark.Visible = ally.Ready;
            ui.Panel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTeal, ally.Ready ? HudStyle.Positive.Darkened(.2f) : HudStyle.StsBorder, 8, 5, 6, 2));

            HudStyle.SetText(ui.Hp, $"♥{ally.Hp}/{ally.MaxHp}");
            bool lowHp = ally.MaxHp > 0 && ally.Hp * 100 < ally.MaxHp * 35;
            ui.Hp.AddThemeColorOverride("font_color", lowHp ? HudStyle.Danger : HudStyle.Ink);

            ui.Block.Visible = ally.Block > 0;
            if (ui.Block.Visible) HudStyle.SetText(ui.Block, $"🛡{ally.Block}");

            if (ally.HasCombatState) {
                ui.Energy.Visible = true;
                HudStyle.SetText(ui.Energy, $"{ally.Energy}/{ally.MaxEnergy}");
                ui.Energy.AddThemeColorOverride("font_color", ally.Energy <= 0 ? HudStyle.Muted : HudStyle.EnergyRim);

                ui.Stars.Visible = ally.ShowStars;
                if (ally.ShowStars) HudStyle.SetText(ui.Stars, $"★{ally.Stars}");
            } else {
                ui.Energy.Visible = false;
                ui.Stars.Visible = false;
            }

            var powers = ally.Powers;
            ui.Powers.Visible = powers.Length > 0;
            while (ui.PowerPool.Count < powers.Length) {
                var cell = new PowerCell(tooltip);
                ui.Powers.AddChild(cell.Box);
                ui.PowerPool.Add(cell);
            }
            for (int i = 0; i < ui.PowerPool.Count; i++) {
                var cell = ui.PowerPool[i];
                cell.Box.Visible = i < powers.Length;
                if (!cell.Box.Visible) { cell.TipTitle = ""; continue; }
                var p = powers[i];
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

            var hand = ally.Hand;
            ui.Hand.Visible = hand.Count > 0;
            while (ui.HandPool.Count < hand.Count) {
                var thumb = new HandThumb(preview);
                ui.Hand.AddChild(thumb.Box);
                ui.HandPool.Add(thumb);
            }
            for (int i = 0; i < ui.HandPool.Count; i++) {
                var thumb = ui.HandPool[i];
                thumb.Box.Visible = i < hand.Count;
                if (!thumb.Box.Visible) { thumb.Card = null; continue; }
                var card = hand[i];
                thumb.Card = card;
                thumb.Ko = ko;
                Texture2D? art = null;
                try { art = card.Portrait; } catch (Exception) { }
                if (thumb.Art.Texture != art) thumb.Art.Texture = art;
                thumb.FallbackGlyph.Visible = art == null;
                if (art == null) HudStyle.SetText(thumb.FallbackGlyph, card.Title.Length > 0 ? card.Title[..1] : "?");

                Color typeColor = HudStyle.CardTypeColor(card.Type);
                thumb.Box.AddThemeStyleboxOverride("panel", HudStyle.Chip(HudStyle.StsTealDeep, typeColor, 2, 2, 4, 1));
                string costText = CardHoverPreview.FormatCardCost(card);
                HudStyle.SetText(thumb.Cost, costText);
                thumb.Cost.AddThemeColorOverride("font_color", card.CurrentUpgradeLevel > 0 ? HudStyle.Positive : HudStyle.Gold);
            }
        }
    }

    public void Place(float topY, float rightX, float maxWidth) {
        if (!strip.Visible || cards.Count == 0) return;
        float perCard = Math.Clamp((maxWidth - 12f) / Math.Max(1, cards.Count), 196f, 268f);
        foreach (var ui in cards.Values) {
            ui.Panel.CustomMinimumSize = new Vector2(Math.Min(perCard, 250f), 0);
            ui.Panel.Size = new Vector2(ui.Panel.CustomMinimumSize.X, 0);
        }
        float desiredWidth = Math.Min(maxWidth, cards.Count * (Math.Min(perCard, 250f) + 6f));
        strip.Size = new Vector2(desiredWidth, 0);
        var minSize = strip.GetCombinedMinimumSize();
        float width = Math.Min(maxWidth, Math.Max(desiredWidth, minSize.X));
        strip.Size = new Vector2(width, minSize.Y);
        strip.Position = new Vector2(rightX - width, topY);
    }

    public void Dispose() {
        foreach (var ui in cards.Values)
            if (GodotObject.IsInstanceValid(ui.Panel)) ui.Panel.QueueFree();
        cards.Clear();
        if (GodotObject.IsInstanceValid(strip)) strip.QueueFree();
    }
}
