using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Screens;

namespace SpiresmithBridge;

// Native-feeling left combat overlay:
// - Soft horizontal edge scrim (no heavy grey slab wall covering empty space)
// - Top cluster: frameless relics (instant right-docked InfoHoverTooltip) + compact STS2 teal recommendation card
// - Bottom cluster: 1-row deck-tracker draw pile strips (subtle card portrait fade + crisp cost/name/count + NCard hover)
//   above hexagonal STS2-style Energy / Star / Arrow medallions.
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

    // 1-row Slay-the-Spire deck-tracker card strip with colored left accent, subtle right-side portrait art,
    // circular cost badge, crisp full card title, and right-aligned count.
    private sealed class DrawRow {
        public readonly Control Box = new() { CustomMinimumSize = new Vector2(0, 26), SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, ClipContents = true, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Art = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCovered,
            MouseFilter = Control.MouseFilterEnum.Ignore,
            Modulate = new Color(1f, 1f, 1f, 0.28f)
        };
        public readonly Label Cost = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Title = HudStyle.OutlinedLabel(false, 2);
        public readonly Label Count = HudStyle.OutlinedLabel(true, 2);
        public readonly Control Overlay = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public Color Accent = HudStyle.Iron;
        public bool Hovered;
        public CardModel? Card;
        public bool Ko;

        public DrawRow(CardHoverPreview preview) {
            Box.Draw += () => {
                var s = Box.Size;
                if (s.X < 10 || s.Y < 8) return;
                Box.DrawRect(new Rect2(Vector2.Zero, s), Hovered ? new Color("#213542eb") : new Color("#14222bd8"));
            };

            // Layer 1: right-half portrait background
            Art.AnchorLeft = 0.45f; Art.AnchorRight = 1f; Art.AnchorTop = 0f; Art.AnchorBottom = 1f;
            Art.OffsetLeft = Art.OffsetRight = Art.OffsetTop = Art.OffsetBottom = 0;
            Box.AddChild(Art);

            // Layer 2: smooth fade over portrait left edge + 3.5px type color bar + crisp border
            Overlay.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            Overlay.Draw += () => {
                var s = Overlay.Size;
                if (s.X < 10 || s.Y < 8) return;
                var bg = Hovered ? new Color("#213542") : new Color("#14222b");
                float fadeStart = s.X * 0.44f, fadeEnd = s.X * 0.78f;
                var fadePts = new Vector2[] { new(fadeStart, 0), new(fadeEnd, 0), new(fadeEnd, s.Y), new(fadeStart, s.Y) };
                var solid = new Color(bg.R, bg.G, bg.B, 0.96f);
                var clear = new Color(bg.R, bg.G, bg.B, 0.05f);
                Overlay.DrawPolygon(fadePts, new[] { solid, clear, clear, solid });
                Overlay.DrawRect(new Rect2(0, 0, 3.5f, s.Y), Accent);
                Overlay.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), Hovered ? HudStyle.Gold : HudStyle.StsBorder, false, Hovered ? 1.5f : 1f);
            };
            Box.AddChild(Overlay);

            var content = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            content.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            content.OffsetLeft = 8; content.OffsetRight = -7;
            content.OffsetTop = 1; content.OffsetBottom = -1;
            content.AddThemeConstantOverride("separation", 6);
            Box.AddChild(content);

            Cost.CustomMinimumSize = new Vector2(20, 18);
            Cost.HorizontalAlignment = HorizontalAlignment.Center;
            Cost.VerticalAlignment = VerticalAlignment.Center;
            Cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Cost.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 4, 0, 9, 1));
            content.AddChild(Cost);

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
                if (Card != null) preview.Show(Card, PileType.Draw, Box, true, Ko);
            };
            Box.MouseExited += () => {
                Hovered = false;
                Box.QueueRedraw();
                Overlay.QueueRedraw();
                if (Card != null) preview.Hide(Card);
            };
        }
    }

    private sealed class DrawGroup {
        public readonly VBoxContainer Root = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
        public readonly Label Header = HudStyle.OutlinedLabel(true, 2);
        public readonly VBoxContainer List = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<DrawRow> Rows = new();
        public DrawGroup() {
            Root.AddThemeConstantOverride("separation", 2);
            List.AddThemeConstantOverride("separation", 2);
            Root.AddChild(Header);
            Root.AddChild(List);
        }
    }

    private readonly record struct DrawEntry(
        string Id, string Title, int Upgrade, string CostText, int EnergySort, int StarSort,
        int Count, CardModel Sample);

    public readonly Control Root = new() { Name = "SpiresmithCombatHud", TopLevel = true, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Theme theme = HudStyle.Theme();

    // Soft left-edge dark vignette scrim (fades transparently into the game world — no hard wall!)
    private readonly Control scrim = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    // Top-anchored cluster: Relics + compact Action Recommendation card
    private readonly VBoxContainer topCluster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ScrollContainer relicScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly HFlowContainer relicGrid = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<RelicCell> relicPool = new();
    private readonly Dictionary<RelicModel, (int Amount, ulong FlashUntil)> relicState = new();

    private readonly PanelContainer adviceCard = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly VBoxContainer adviceCol = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer adviceHeader = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label adviceTitle = HudStyle.OutlinedLabel(true, 3);
    private readonly Label stepBadge = HudStyle.OutlinedLabel(true, 2);
    private readonly HBoxContainer vitalsRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label incomingLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly Label blockLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly VBoxContainer planSteps = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<Label> stepPool = new();
    private readonly Label adviceSummary = HudStyle.Label();
    public readonly Button Guide = new();

    // Bottom-anchored cluster: Draw pile 1-row tracker + Hexagonal Energy/Multi-Resource row
    private readonly VBoxContainer bottomCluster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer drawHeaderRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Button drawTitleBtn = new() { Flat = true, Alignment = HorizontalAlignment.Left };
    private readonly Label drawBreakdown = HudStyle.OutlinedLabel(false, 2);
    private readonly ScrollContainer drawScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly VBoxContainer drawList = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label drawEmpty = HudStyle.OutlinedLabel(false, 2);
    private readonly DrawGroup[] drawGroups = new DrawGroup[5];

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
    private CardPile? latestDrawPile;
    private Rect2 dockBounds;

    public HudMarks Marks { get; }
    public CardHoverPreview HoverPreview { get; }
    public InfoHoverTooltip InfoTooltip { get; }
    public CombatPartyBar PartyBar { get; }
    public Vector2 EnergyAnchorCenter { get; private set; }
    public float EnergyAnchorScale => 0.70f;
    public Rect2 PanelRect => dockBounds;
    public Rect2 DrawerRect => drawer.Visible ? drawer.GetRect() : default;
    public bool DrawerOpen => drawer.Visible;
    public bool Alive => GodotObject.IsInstanceValid(Root) && Root.IsInsideTree() && !Root.IsQueuedForDeletion();

    public CombatDockView(Control owner, Action guideClick, Action closeClick) {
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

        // Soft horizontal edge fade so the dungeon remains visible in empty space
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

        // Top Cluster: Relics + Compact Advice Card
        topCluster.AddThemeConstantOverride("separation", 8);
        Root.AddChild(topCluster);

        relicGrid.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        relicGrid.AddThemeConstantOverride("h_separation", 4);
        relicGrid.AddThemeConstantOverride("v_separation", 4);
        relicScroll.AddChild(relicGrid);
        topCluster.AddChild(relicScroll);

        adviceCard.AddThemeStyleboxOverride("panel", HudStyle.StsCard(HudStyle.StsTeal, HudStyle.StsBorder, 10, 8, 7, 2));
        adviceCol.AddThemeConstantOverride("separation", 5);
        adviceCard.AddChild(adviceCol);
        topCluster.AddChild(adviceCard);

        adviceTitle.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        adviceTitle.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        adviceTitle.AddThemeColorOverride("font_color", HudStyle.Ink);
        stepBadge.AddThemeColorOverride("font_color", HudStyle.Gold);
        stepBadge.Visible = false;
        adviceHeader.AddChild(adviceTitle);
        adviceHeader.AddChild(stepBadge);
        adviceCol.AddChild(adviceHeader);

        vitalsRow.AddThemeConstantOverride("separation", 10);
        vitalsRow.AddChild(incomingLabel);
        vitalsRow.AddChild(blockLabel);
        adviceCol.AddChild(vitalsRow);

        planSteps.AddThemeConstantOverride("separation", 2);
        adviceCol.AddChild(planSteps);

        adviceSummary.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        adviceSummary.MaxLinesVisible = 2;
        adviceSummary.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        adviceSummary.AddThemeColorOverride("font_color", HudStyle.Muted);
        adviceCol.AddChild(adviceSummary);

        Guide.Pressed += guideClick;
        adviceCol.AddChild(Guide);

        // Bottom Cluster: Draw Pile Tracker + Hexagonal Multi-Resource Medallions
        bottomCluster.AddThemeConstantOverride("separation", 7);
        Root.AddChild(bottomCluster);

        drawTitleBtn.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        drawTitleBtn.AddThemeColorOverride("font_color", HudStyle.Ink);
        drawTitleBtn.AddThemeColorOverride("font_hover_color", HudStyle.Gold);
        drawTitleBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        drawTitleBtn.AddThemeConstantOverride("outline_size", 3);
        drawTitleBtn.Pressed += OpenNativeDrawPile;
        drawBreakdown.AddThemeColorOverride("font_color", HudStyle.Muted);
        drawBreakdown.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        drawHeaderRow.AddChild(drawTitleBtn);
        drawHeaderRow.AddChild(drawBreakdown);
        bottomCluster.AddChild(drawHeaderRow);

        drawList.AddThemeConstantOverride("separation", 5);
        drawScroll.AddChild(drawList);
        for (int i = 0; i < drawGroups.Length; i++) {
            drawGroups[i] = new DrawGroup();
            drawList.AddChild(drawGroups[i].Root);
        }
        drawEmpty.HorizontalAlignment = HorizontalAlignment.Left;
        drawEmpty.AddThemeColorOverride("font_color", HudStyle.Muted);
        drawEmpty.Visible = false;
        drawList.AddChild(drawEmpty);
        bottomCluster.AddChild(drawScroll);
        bottomCluster.AddChild(energySlot);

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
        adviceTitle.AddThemeFontSizeOverride("font_size", desired + 2);
        stepBadge.AddThemeFontSizeOverride("font_size", desired);
        incomingLabel.AddThemeFontSizeOverride("font_size", desired);
        blockLabel.AddThemeFontSizeOverride("font_size", desired);
        adviceSummary.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        drawTitleBtn.AddThemeFontSizeOverride("font_size", desired + 1);
        drawBreakdown.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        drawEmpty.AddThemeFontSizeOverride("font_size", desired);
        drawerHeading.AddThemeFontSizeOverride("font_size", desired + 3);
        foreach (var g in drawGroups) {
            g.Header.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
            foreach (var r in g.Rows) StyleRow(r);
        }
        foreach (var step in stepPool) step.AddThemeFontSizeOverride("font_size", desired);
        HoverPreview.SetFontSize(desired);
        InfoTooltip.SetFontSize(desired);
        PartyBar.SetFontSize(desired);
    }

    private void StyleRow(DrawRow row) {
        int text = Math.Max(12, fontSize - 1);
        row.Cost.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 2));
        row.Title.AddThemeFontSizeOverride("font_size", text);
        row.Count.AddThemeFontSizeOverride("font_size", text);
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
            cell.TipBody = HudStyle.GameText(RunReader.Text(() => relic.DynamicDescription.GetFormattedText(), ""));
            cell.TipAccent = status == RelicStatus.Active ? HudStyle.Gold : HudStyle.StsRim.Lightened(.2f);
        }
    }

    public void SyncAdvice(string hero, string stepProgress, string note, HudPlan? plan, long incoming, bool hasAttacks, long block, bool picked, bool ko) {
        adviceCard.AddThemeStyleboxOverride("panel", HudStyle.StsCard(
            picked ? new Color("#242a22e6") : HudStyle.StsTeal,
            picked ? HudStyle.Gold : HudStyle.StsBorder,
            10, 7, 7, 2));

        HudStyle.SetText(adviceTitle, hero);
        stepBadge.Visible = stepProgress.Length > 0;
        if (stepBadge.Visible) HudStyle.SetText(stepBadge, stepProgress);

        incomingLabel.Visible = hasAttacks;
        if (hasAttacks) {
            HudStyle.SetText(incomingLabel, (ko ? "예고 피해 " : "Incoming ") + incoming);
            incomingLabel.AddThemeColorOverride("font_color", incoming > block ? HudStyle.Danger : HudStyle.Positive);
        }
        HudStyle.SetText(blockLabel, (ko ? "방어도 " : "Block ") + block);
        blockLabel.AddThemeColorOverride("font_color", block > 0 ? HudStyle.Block : HudStyle.Muted);
        vitalsRow.Visible = hasAttacks || block > 0;

        var steps = plan?.Steps ?? Array.Empty<HudStep>();
        planSteps.Visible = steps.Length > 0;
        while (stepPool.Count < steps.Length) {
            var label = HudStyle.OutlinedLabel(false, 2);
            label.AutowrapMode = TextServer.AutowrapMode.WordSmart;
            label.AddThemeFontSizeOverride("font_size", fontSize);
            planSteps.AddChild(label);
            stepPool.Add(label);
        }
        int nextIdx = plan?.Next ?? 0;
        for (int i = 0; i < stepPool.Count; i++) {
            var lbl = stepPool[i];
            lbl.Visible = i < steps.Length;
            if (!lbl.Visible) continue;
            string marker = i < nextIdx ? "✓ " : i == nextIdx ? "▸ " : "  ";
            HudStyle.SetText(lbl, $"{marker}{i + 1}. {steps[i].Label}");
            lbl.AddThemeFontOverride("font", i == nextIdx ? HudStyle.Bold : HudStyle.Regular);
            lbl.AddThemeColorOverride("font_color", i < nextIdx ? HudStyle.Muted : i == nextIdx ? HudStyle.Gold : HudStyle.Ink);
        }

        adviceSummary.Visible = note.Length > 0;
        HudStyle.SetText(adviceSummary, note);
    }

    public void SyncDrawPile(CardPile pile, bool ko) {
        latestDrawPile = pile;
        var cards = pile.Cards;
        drawTitleBtn.Text = ko ? $"뽑을 카드  {cards.Count}" : $"Draw Pile  {cards.Count}";
        drawTitleBtn.TooltipText = ko ? "클릭하여 뽑을 카드 전체 보기 (단축키 A)" : "Click to open draw pile (Hotkey A)";

        var buckets = new List<CardModel>[5];
        for (int i = 0; i < buckets.Length; i++) buckets[i] = new List<CardModel>();
        foreach (var card in cards) buckets[GroupIndex(card.Type)].Add(card);

        var counts = new List<string>();
        if (buckets[0].Count > 0) counts.Add((ko ? "파" : "P") + buckets[0].Count);
        if (buckets[1].Count > 0) counts.Add((ko ? "공" : "A") + buckets[1].Count);
        if (buckets[2].Count > 0) counts.Add((ko ? "스" : "S") + buckets[2].Count);
        if (buckets[3].Count > 0) counts.Add((ko ? "저" : "C") + buckets[3].Count);
        if (buckets[4].Count > 0) counts.Add((ko ? "기" : "Q") + buckets[4].Count);
        HudStyle.SetText(drawBreakdown, string.Join(" ", counts));

        drawEmpty.Visible = cards.Count == 0;
        if (drawEmpty.Visible) HudStyle.SetText(drawEmpty, ko ? "남은 카드 없음" : "Draw pile empty");

        for (int gIdx = 0; gIdx < drawGroups.Length; gIdx++) {
            var group = drawGroups[gIdx];
            var list = buckets[gIdx];
            group.Root.Visible = list.Count > 0;
            if (list.Count == 0) continue;

            Color groupColor = GroupColor(gIdx);
            HudStyle.SetText(group.Header, $"{GroupLabel(gIdx, ko)}  {list.Count}");
            group.Header.AddThemeColorOverride("font_color", groupColor);

            var entries = list
                .GroupBy(c => {
                    string cost = CardHoverPreview.FormatCardCost(c);
                    return (c.Id.Entry, c.Title, c.CurrentUpgradeLevel, cost);
                })
                .Select(g => {
                    var sample = g.First();
                    int eSort = sample.EnergyCost.CostsX ? 98 : sample.EnergyCost.GetWithModifiers(CostModifiers.All) is >= 0 and var v ? v : 99;
                    int sSort = sample.HasStarCostX ? 98 : Math.Max(0, sample.GetStarCostWithModifiers());
                    return new DrawEntry(g.Key.Entry, g.Key.Title, g.Key.CurrentUpgradeLevel, g.Key.cost, eSort, sSort, g.Count(), sample);
                })
                .OrderBy(e => e.EnergySort).ThenBy(e => e.StarSort).ThenBy(e => e.Title, StringComparer.CurrentCulture)
                .ToArray();

            while (group.Rows.Count < entries.Length) {
                var row = new DrawRow(HoverPreview);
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
                if (row.Accent != groupColor) {
                    row.Accent = groupColor;
                    row.Overlay.QueueRedraw();
                }
                Texture2D? art = null;
                try { art = entry.Sample.Portrait; } catch (Exception) { }
                if (row.Art.Texture != art) row.Art.Texture = art;

                HudStyle.SetText(row.Cost, entry.CostText);
                row.Cost.AddThemeColorOverride("font_color", entry.CostText.Contains('★') ? HudStyle.Star : HudStyle.Gold);
                HudStyle.SetText(row.Title, entry.Title);
                row.Title.AddThemeColorOverride("font_color", entry.Upgrade > 0 ? HudStyle.Positive : HudStyle.Ink);
                row.Count.Visible = entry.Count > 1;
                if (row.Count.Visible) HudStyle.SetText(row.Count, $"×{entry.Count}");
            }
        }
    }

    public void SyncShortcutTooltip(bool ko, bool ready, bool retry, string model) {
        string mods = OperatingSystem.IsMacOS() ? "⌥⇧ " : "Alt+Shift ";
        string action = ready ? (ko ? "R 요청 · " : "R Plan · ") : retry ? (ko ? "R 재시도 · " : "R Retry · ") : "";
        string keys = mods + action + (ko ? "D 상세 · G 숨김" : "D Details · G Hide");
        Guide.TooltipText = model.Length > 0 ? model + "\n" + keys : keys;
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

        float width = Math.Min(Math.Clamp(size.X * 0.19f + (fontSize - 14) * 5f, 240f, 320f), size.X * 0.28f);

        // Soft edge scrim stops cleanly above the relocated native Energy Orb so it stays vibrant
        scrim.Position = new Vector2(0, topY - 4f);
        scrim.Size = new Vector2(width + leftMargin + 36f, Math.Max(100f, size.Y - topY - bottomMargin - 80f));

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

        // 2. Place bottom cluster (Draw Pile 1-row tracker + transparent slot for native Energy Orb)
        float availableMid = Math.Max(80f, (size.Y - bottomMargin) - (topY + topHeight) - 16f);
        float headerAndSlot = drawHeaderRow.GetCombinedMinimumSize().Y + energySlot.CustomMinimumSize.Y + 18f;
        float maxDrawScroll = Math.Max(56f, availableMid - headerAndSlot);
        drawList.CustomMinimumSize = new Vector2(width - 6f, 0);
        float naturalDraw = drawList.GetCombinedMinimumSize().Y + 4f;
        drawScroll.CustomMinimumSize = new Vector2(width, Math.Min(naturalDraw, maxDrawScroll));
        drawScroll.MouseFilter = naturalDraw > maxDrawScroll ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;

        bottomCluster.Size = new Vector2(width, 0);
        float bottomHeight = bottomCluster.GetCombinedMinimumSize().Y;
        bottomCluster.Size = new Vector2(width, bottomHeight);
        bottomCluster.Position = new Vector2(leftMargin, Math.Max(topY + topHeight + 10f, size.Y - bottomMargin - bottomHeight));

        EnergyAnchorCenter = new Vector2(leftMargin + 44f, size.Y - bottomMargin - 38f);
        dockBounds = new Rect2(leftMargin, topY, width, size.Y - topY - bottomMargin);

        // 3. Top-right compact multiplayer strip
        float partyMaxW = Math.Max(220f, size.X - (leftMargin + width) - rightMargin - 24f);
        PartyBar.Place(topY, size.X - rightMargin, partyMaxW);

        // 4. Right-side details drawer when opened
        if (drawer.Visible) {
            float dw = Math.Min(420f, Math.Max(220f, size.X - (leftMargin + width) - rightMargin - gap));
            float dh = Math.Min(420f, (size.Y - topY - bottomMargin) * 0.62f);
            drawer.Size = new Vector2(dw, dh);
            drawer.Position = new Vector2(leftMargin + width + gap, topY);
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

    private void OpenNativeDrawPile() {
        if (latestDrawPile == null) return;
        try {
            NCardPileScreen.ShowScreen(latestDrawPile, Array.Empty<string>());
        } catch (Exception) { }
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
        if (GodotObject.IsInstanceValid(Root)) { Root.Hide(); Root.QueueFree(); }
    }
}
