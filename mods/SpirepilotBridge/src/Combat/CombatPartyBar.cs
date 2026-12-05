using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;

namespace SpirepilotBridge;

// Top-center multiplayer party roster with high-contrast STS2-styled HP bars.
// Clicking any teammate row opens the shared full-screen DeckInspectorModal focused on that ally.
internal sealed class CombatPartyBar : IDisposable {
    private static readonly Color StsCream = HudStyle.StsCream;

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

            var topRow = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            topRow.AddThemeConstantOverride("separation", 6);
            col.AddChild(topRow);

            var avatar = new Control { CustomMinimumSize = new Vector2(24, 24), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, MouseFilter = Control.MouseFilterEnum.Ignore };
            HudIcons.SetTexture(Portrait, icon);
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

    private static readonly StyleBoxFlat PowerCellBuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Positive, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerCellDebuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Danger, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerCellNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 2, 2, 4, 1);

    private readonly InfoHoverTooltip tooltip;
    private readonly DeckInspectorModal inspector;
    private readonly PanelContainer rosterPanel = new() { MouseFilter = Control.MouseFilterEnum.Stop, Visible = false };
    private readonly VBoxContainer rosterList = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Dictionary<ulong, AllyRow> rows = new();
    private readonly Dictionary<ulong, InspectorPlayerSnapshot> latestAllies = new();
    private NCreature? reticleOwner;
    private bool lastKo;
    private int fontSize = 14;

    public bool Visible => GodotObject.IsInstanceValid(rosterPanel) && rosterPanel.Visible;
    public bool PopoverOpen => inspector.IsOpen;
    public Rect2 Rect => Visible ? rosterPanel.GetRect() : default;
    public Control? HoveredCreatureControl { get; private set; }
    public string HoveredAllyName { get; private set; } = "";

    public CombatPartyBar(Control ownerRoot, InfoHoverTooltip infoTooltip, DeckInspectorModal deckInspector) {
        tooltip = infoTooltip;
        inspector = deckInspector;
        inspector.OpenStateChanged += SyncSelectionStyles;

        rosterPanel.AddThemeStyleboxOverride("panel", HudStyle.StsCard(new Color("#101b22dc"), HudStyle.StsRim.Darkened(.12f), 6, 6, 8, 1));
        rosterList.AddThemeConstantOverride("separation", 5);
        rosterPanel.AddChild(rosterList);
        ownerRoot.AddChild(rosterPanel);
        SetFontSize(fontSize);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        foreach (var ally in rows.Values) ally.SetFontSize(fontSize);
    }

    private void OpenOrToggleAlly(ulong id) {
        ClearHighlight();
        inspector.Toggle(id);
    }

    private void SyncSelectionStyles() {
        var sel = inspector.SelectedId;
        foreach (var (id, ui) in rows) {
            ui.SetSelected(sel == id);
            int handCount = latestAllies.TryGetValue(id, out var snap) ? snap.Hand.Count : 0;
            ui.InspectBtn.Text = lastKo ? $"패 {handCount}" : $"Hand {handCount}";
        }
    }

    public void Sync(InspectorPlayerSnapshot[] allies, bool ko) {
        lastKo = ko;
        latestAllies.Clear();
        foreach (var ally in allies) {
            if (ally.IsSelf) continue;
            latestAllies[ally.Id] = ally;
        }

        foreach (var id in rows.Keys.Where(id => !latestAllies.ContainsKey(id)).ToArray()) {
            var old = rows[id].Panel;
            old.Hide(); old.QueueFree();
            rows.Remove(id);
        }

        rosterPanel.Visible = latestAllies.Count > 0;
        if (latestAllies.Count == 0) {
            ClearHighlight();
            return;
        }

        const int maxRowPowers = 5;
        var sel = inspector.SelectedId;
        foreach (var ally in allies) {
            if (ally.IsSelf) continue;
            if (!rows.TryGetValue(ally.Id, out var ui)) {
                ui = new AllyRow(ally.Id, ally.Name, ally.CharacterIcon, OpenOrToggleAlly);
                ui.SetFontSize(fontSize);
                rosterList.AddChild(ui.Panel);
                rows[ally.Id] = ui;
            }
            ui.Player = ally.Player;
            ui.DisplayName = ally.Name;
            HudIcons.SetTexture(ui.Portrait, ally.CharacterIcon);
            HudStyle.SetText(ui.Name, ally.Name);
            ui.ReadyBadge.Visible = ally.Ready;
            ui.SetReady(ally.Ready);
            ui.SetSelected(sel == ally.Id);

            ui.HpBar.SetValues(ally.Hp, ally.MaxHp, ally.Block, ally.IncomingDamage);

            ui.EnergyWrap.Visible = ally.HasCombatState;
            if (ally.HasCombatState) {
                var eTex = HudIcons.Energy(ally.CharacterId);
                HudIcons.SetTexture(ui.EnergyIcon, eTex);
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
                HudIcons.SetTexture(cell.Icon, p.Icon);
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

        RefreshHighlight();
    }

    public static InspectorPlayerSnapshot[] BuildPreviewAllies(Player me, PlayerCombatState pcs, int count, bool ko, int incomingAoeDamage = 0) {
        if (count <= 0) return Array.Empty<InspectorPlayerSnapshot>();
        var charPool = ModelDb.AllCharacters.Where(c => c != me.Character).ToList();
        if (charPool.Count == 0) charPool.Add(me.Character);

        var cardPool = pcs.Hand.Cards.Concat(pcs.DrawPile.Cards).Concat(pcs.DiscardPile.Cards).Concat(me.Deck.Cards).ToList();
        var deckSrc = me.Deck.Cards.Count > 0 ? me.Deck.Cards.ToList() : cardPool;

        var relicPoolSrc = new List<InspectorRelicSnapshot>();
        foreach (var r in me.Relics) relicPoolSrc.Add(InspectorPlayerSnapshot.SnapshotRelic(r));
        if (relicPoolSrc.Count < 8) {
            try {
                foreach (var r in ModelDb.AllRelics) {
                    if (relicPoolSrc.Count >= 10) break;
                    Texture2D? rIcon = null;
                    try { rIcon = r.Icon; } catch (Exception) { }
                    if (rIcon == null) continue;
                    string desc = RunReader.Text(() => r.DynamicDescription.GetFormattedText(), "");
                    if (desc.Contains('{')) continue;
                    relicPoolSrc.Add(new InspectorRelicSnapshot(rIcon, RunReader.Text(() => r.Title.GetFormattedText(), r.Id.Entry), desc, false, 0, RelicStatus.Normal, false));
                }
            } catch (Exception) { }
        }

        var potionPoolSrc = new List<InspectorPotionSnapshot>();
        foreach (var p in me.Potions.Where(p => p != null)) potionPoolSrc.Add(InspectorPlayerSnapshot.SnapshotPotion(p));
        if (potionPoolSrc.Count < 4) {
            try {
                foreach (var p in ModelDb.AllPotions) {
                    if (potionPoolSrc.Count >= 4) break;
                    Texture2D? pIcon = null;
                    try { pIcon = p.Image; } catch (Exception) { }
                    if (pIcon == null) continue;
                    string desc = RunReader.Text(() => p.DynamicDescription.GetFormattedText(), "");
                    if (desc.Contains('{')) continue;
                    potionPoolSrc.Add(new InspectorPotionSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc));
                }
            } catch (Exception) { }
        }

        var buffs = new List<InspectorPowerSnapshot>();
        var debuffs = new List<InspectorPowerSnapshot>();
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
                    buffs.Add(new InspectorPowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc, amt, PowerType.Buff));
                } else if (pType == PowerType.Debuff && debuffs.Count < 3) {
                    int amt = debuffs.Count + 1;
                    string desc = RunReader.PowerRawDescription(p, amt);
                    if (desc.Contains('{')) continue;
                    debuffs.Add(new InspectorPowerSnapshot(pIcon, RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry), desc, amt, PowerType.Debuff));
                }
            }
        } catch (Exception) { }

        IReadOnlyList<CardModel> SliceCards(IReadOnlyList<CardModel> src, int start, int take) {
            if (src.Count == 0) return Array.Empty<CardModel>();
            var list = new List<CardModel>(take);
            for (int k = 0; k < take; k++) list.Add(src[(start + k) % src.Count]);
            return list;
        }
        InspectorRelicSnapshot[] SliceRelics(int start, int take) {
            if (relicPoolSrc.Count == 0) return Array.Empty<InspectorRelicSnapshot>();
            int n = Math.Min(take, relicPoolSrc.Count);
            var arr = new InspectorRelicSnapshot[n];
            for (int k = 0; k < n; k++) arr[k] = relicPoolSrc[(start + k) % relicPoolSrc.Count];
            return arr;
        }
        InspectorPotionSnapshot[] SlicePotions(int start, int take) {
            if (potionPoolSrc.Count == 0) return Array.Empty<InspectorPotionSnapshot>();
            int n = Math.Min(take, potionPoolSrc.Count);
            var arr = new InspectorPotionSnapshot[n];
            for (int k = 0; k < n; k++) arr[k] = potionPoolSrc[(start + k) % potionPoolSrc.Count];
            return arr;
        }

        var snaps = new List<InspectorPlayerSnapshot>(count);
        for (int i = 0; i < Math.Min(count, 3); i++) {
            var ch = charPool[i % charPool.Count];
            Texture2D? icon = null;
            string chId = "";
            try { icon = ch.IconTexture; chId = ch.Id.Entry; } catch (Exception) { }
            string chName = RunReader.Text(() => ch.Title.GetFormattedText(), $"Ally {i + 1}");
            if (i == 0) {
                var pw = buffs.Take(2).Concat(debuffs.Take(1)).ToArray();
                snaps.Add(new InspectorPlayerSnapshot(90001UL, false, null, ko ? $"아군1·{chName}" : $"Ally1·{chName}", chId, chName, icon, false,
                    58, 70, 12, true, 2, 3, false, 0, pw, SliceCards(cardPool, 0, 5),
                    SliceRelics(0, 6), SlicePotions(0, 2), 3,
                    SliceCards(deckSrc, 0, Math.Max(10, Math.Min(16, deckSrc.Count))),
                    SliceCards(deckSrc, 0, 7), SliceCards(deckSrc, 4, 4), Array.Empty<CardModel>(), me.Deck, incomingAoeDamage));
            } else if (i == 1) {
                var pw = buffs.Skip(1).Take(1).Concat(debuffs.Take(2)).ToArray();
                snaps.Add(new InspectorPlayerSnapshot(90002UL, false, null, ko ? $"아군2·{chName}" : $"Ally2·{chName}", chId, chName, icon, true,
                    22, 75, 0, true, 0, 3, true, 3, pw, SliceCards(cardPool, 2, 6),
                    SliceRelics(2, 4), SlicePotions(1, 1), 3,
                    SliceCards(deckSrc, 3, Math.Max(8, Math.Min(14, deckSrc.Count))),
                    SliceCards(deckSrc, 2, 4), SliceCards(deckSrc, 6, 6), SliceCards(deckSrc, 0, 1), me.Deck, incomingAoeDamage));
            } else {
                snaps.Add(new InspectorPlayerSnapshot(90003UL, false, null, ko ? $"아군3·{chName}" : $"Ally3·{chName}", chId, chName, icon, false,
                    76, 80, 24, true, 4, 3, false, 0, Array.Empty<InspectorPowerSnapshot>(), SliceCards(cardPool, 4, 4),
                    SliceRelics(4, 5), SlicePotions(0, 3), 3,
                    SliceCards(deckSrc, 1, Math.Max(12, Math.Min(18, deckSrc.Count))),
                    SliceCards(deckSrc, 1, 9), SliceCards(deckSrc, 5, 2), Array.Empty<CardModel>(), me.Deck, incomingAoeDamage));
            }
        }
        return snaps.ToArray();
    }

    public void RefreshHighlight() {
        if (!Visible || PopoverOpen || rows.Count == 0 || !GodotObject.IsInstanceValid(rosterPanel) || !rosterPanel.IsInsideTree()) {
            ClearHighlight();
            return;
        }
        var vp = rosterPanel.GetViewport();
        if (vp == null) return;
        var mouse = vp.GetMousePosition();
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

    public void Place(float topY, float leftX, float rightX) {
        if (!GodotObject.IsInstanceValid(rosterPanel) || !rosterPanel.Visible || rows.Count == 0) return;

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
    }

    public void Dispose() {
        inspector.OpenStateChanged -= SyncSelectionStyles;
        ClearHighlight();
        foreach (var ui in rows.Values)
            if (GodotObject.IsInstanceValid(ui.Panel)) ui.Panel.QueueFree();
        rows.Clear();
        if (GodotObject.IsInstanceValid(rosterPanel)) rosterPanel.QueueFree();
    }
}
