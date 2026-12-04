using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;

namespace SpirepilotBridge;

// Top-right tactical enemy intel panel during combat:
// - Displays each live enemy's official game intent icons, exact buff/debuff/status/block/heal/summon details
//   (with official power icons, target badges, and rich descriptions), active powers, and next-turn lookahead.
// - Two-way highlight sync with battlefield enemies (hovering an enemy on screen highlights & expands its card;
//   hovering a card here highlights the enemy on the battlefield).
internal sealed class EnemyIntelPanel : IDisposable {
    private sealed class IntentGlyphChip {
        public readonly HBoxContainer Row = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 22);
        public readonly Label Value = HudStyle.OutlinedLabel(true, 2);

        public IntentGlyphChip(int iconSize) {
            Row.AddThemeConstantOverride("separation", 3);
            Icon.CustomMinimumSize = new Vector2(iconSize, iconSize);
            Row.AddChild(Icon);
            Value.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Row.AddChild(Value);
        }
    }

    private sealed class EffectRow {
        public readonly PanelContainer Box = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly ColorRect AccentBar = new() { CustomMinimumSize = new Vector2(3, 0), SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 18);
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Target = HudStyle.OutlinedLabel(false, 2);
        public readonly RichTextLabel Desc = HudStyle.RichLabel();

        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.Gold;

        public EffectRow(InfoHoverTooltip tooltip) {
            var outer = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            outer.AddThemeConstantOverride("separation", 5);
            Box.AddChild(outer);
            outer.AddChild(AccentBar);

            var col = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            col.AddThemeConstantOverride("separation", 2);
            outer.AddChild(col);

            var head = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            head.AddThemeConstantOverride("separation", 5);
            head.AddChild(Icon);

            Name.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Name.ClipText = true;
            Name.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            head.AddChild(Name);

            Target.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Target.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0d171ee0"), HudStyle.StsRim.Darkened(.15f), 5, 1, 4, 1));
            Target.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.12f));
            head.AddChild(Target);
            col.AddChild(head);

            Desc.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Desc.AddThemeColorOverride("default_color", HudStyle.Ink.Darkened(.08f));
            Desc.AddThemeConstantOverride("line_separation", 1);
            col.AddChild(Desc);

            Box.MouseEntered += () => {
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false, preferLeft: true);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private sealed class PowerMiniCell {
        public readonly PanelContainer Box = new() { CustomMinimumSize = new Vector2(20, 20), MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly TextureRect Icon = new() {
            ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
            StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        public readonly Label Amount = HudStyle.OutlinedLabel(true, 3);
        public Texture2D? TipIcon;
        public string TipTitle = "", TipBadge = "", TipBody = "";
        public Color TipAccent = HudStyle.StsRim;

        public PowerMiniCell(InfoHoverTooltip tooltip) {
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
                if (TipTitle.Length > 0) tooltip.Show(this, TipIcon, TipTitle, TipBadge, TipBody, TipAccent, Box, rightOfDock: false, preferLeft: true);
            };
            Box.MouseExited += () => tooltip.Hide(this);
        }
    }

    private sealed class NextMoveRow {
        public readonly HBoxContainer Row = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label ProbTag = HudStyle.OutlinedLabel(true, 2);
        public readonly HBoxContainer IconsBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<IntentGlyphChip> Glyphs = new();
        public readonly Label DetailText = HudStyle.OutlinedLabel(false, 2);

        public NextMoveRow() {
            Row.AddThemeConstantOverride("separation", 4);
            ProbTag.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            ProbTag.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0e1820dd"), HudStyle.StsRim.Darkened(.15f), 4, 0, 4, 1));
            Row.AddChild(ProbTag);

            IconsBox.AddThemeConstantOverride("separation", 3);
            IconsBox.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Row.AddChild(IconsBox);

            DetailText.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            DetailText.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            DetailText.ClipText = true;
            DetailText.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            DetailText.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.12f));
            Row.AddChild(DetailText);
        }
    }

    private sealed class MiniHpBar : Control {
        public int Hp, MaxHp, Block;
        private readonly Label label = HudStyle.OutlinedLabel(true, 3);
        private readonly TextureRect blockIcon = HudIcons.MakeIcon(HudIcons.Block, 14);
        private readonly Label blockText = HudStyle.OutlinedLabel(true, 3);
        private readonly HBoxContainer blockBadge = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };

        public MiniHpBar() {
            CustomMinimumSize = new Vector2(88, 16);
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            MouseFilter = Control.MouseFilterEnum.Ignore;

            label.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
            label.HorizontalAlignment = HorizontalAlignment.Center;
            label.VerticalAlignment = VerticalAlignment.Center;
            label.AddThemeFontSizeOverride("font_size", 11);
            label.AddThemeColorOverride("font_color", HudStyle.Ink);
            AddChild(label);

            blockBadge.AddThemeConstantOverride("separation", 1);
            blockBadge.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.CenterLeft);
            blockBadge.Position = new Vector2(-2, -7);
            blockBadge.AddChild(blockIcon);
            blockText.AddThemeFontSizeOverride("font_size", 10);
            blockText.AddThemeColorOverride("font_color", HudStyle.Block.Lightened(.2f));
            blockBadge.AddChild(blockText);
            AddChild(blockBadge);

            Draw += Paint;
        }

        public void SetValues(int hp, int maxHp, int block, int fontSize) {
            bool changed = Hp != hp || MaxHp != maxHp || Block != block;
            Hp = hp; MaxHp = Math.Max(1, maxHp); Block = Math.Max(0, block);
            label.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 3));
            HudStyle.SetText(label, $"{Hp}/{MaxHp}");
            blockBadge.Visible = Block > 0;
            if (Block > 0) HudStyle.SetText(blockText, Block.ToString());
            if (changed) QueueRedraw();
        }

        private void Paint() {
            var s = Size;
            if (s.X < 10 || s.Y < 6) return;
            float ratio = Math.Clamp(Hp / (float)Math.Max(1, MaxHp), 0f, 1f);
            // Track background
            DrawRect(new Rect2(Vector2.Zero, s), new Color("#0c141ae6"));
            // Fill
            if (ratio > 0f) {
                Color fill = Block > 0 ? new Color("#3c7ea6") : ratio < 0.35f ? new Color("#d94848") : new Color("#b83939");
                DrawRect(new Rect2(1f, 1f, Math.Max(2f, (s.X - 2f) * ratio), s.Y - 2f), fill);
                // Top highlight
                DrawLine(new Vector2(1f, 1.5f), new Vector2(Math.Max(2f, (s.X - 2f) * ratio), 1.5f), fill.Lightened(.25f), 1f);
            }
            Color border = Block > 0 ? HudStyle.Block : HudStyle.StsRim.Darkened(.15f);
            DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), border, false, Block > 0 ? 1.5f : 1f);
        }
    }

    private sealed class EnemyCard {
        private static readonly StyleBoxFlat CardNormal = HudStyle.StsCard(new Color("#13212ae8"), HudStyle.StsBorder, 8, 6, 6, 1);
        private static readonly StyleBoxFlat CardHighlight = HudStyle.StsCard(new Color("#1c2e39f4"), HudStyle.Gold, 8, 6, 6, 2);
        private static readonly StyleBoxFlat CardDanger = HudStyle.StsCard(new Color("#24191de8"), HudStyle.Danger.Darkened(.1f), 8, 6, 6, 1);

        public readonly PanelContainer Box = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Stop };
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly Label KillTag = HudStyle.OutlinedLabel(true, 2);
        public readonly MiniHpBar HpBar = new();

        public readonly HBoxContainer CurrentIntentRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly HBoxContainer CurrentGlyphBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<IntentGlyphChip> CurrentGlyphs = new();
        public readonly Label CurrentKindLabel = HudStyle.OutlinedLabel(true, 2);

        public readonly VBoxContainer EffectsBox = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<EffectRow> EffectRows = new();

        public readonly HFlowContainer PowersRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<PowerMiniCell> PowerCells = new();

        public readonly HSeparator NextSep = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly VBoxContainer NextBox = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label NextHeading = HudStyle.OutlinedLabel(true, 2);
        public readonly List<NextMoveRow> NextRows = new();
        public readonly Label CycleLabel = HudStyle.OutlinedLabel(false, 2);
        public readonly Label ExpandedLabel = HudStyle.Label();

        public string EnemyId = "";
        public Control? Hitbox;
        public bool CardHovered;
        public bool PinnedExpanded;
        private int appliedStyle = -1;

        public EnemyCard(Action<EnemyCard, bool> onHoverChanged, Action<EnemyCard> onToggleExpand) {
            Box.AddThemeStyleboxOverride("panel", CardNormal);
            Box.MouseDefaultCursorShape = Control.CursorShape.PointingHand;

            var col = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            col.AddThemeConstantOverride("separation", 4);
            Box.AddChild(col);

            // Header: Name + Kill tag + Mini HP bar
            var head = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            head.AddThemeConstantOverride("separation", 5);
            Name.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Name.ClipText = true;
            Name.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Name.AddThemeColorOverride("font_color", HudStyle.Ink);
            head.AddChild(Name);

            KillTag.Visible = false;
            KillTag.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            KillTag.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 4, 0, 4, 1));
            KillTag.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.2f));
            head.AddChild(KillTag);

            head.AddChild(HpBar);
            col.AddChild(head);

            // Current turn intent row: Official icons + damage + summary label
            CurrentIntentRow.AddThemeConstantOverride("separation", 6);
            CurrentGlyphBox.AddThemeConstantOverride("separation", 6);
            CurrentIntentRow.AddChild(CurrentGlyphBox);

            CurrentKindLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            CurrentKindLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            CurrentKindLabel.ClipText = true;
            CurrentKindLabel.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            CurrentKindLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.1f));
            CurrentIntentRow.AddChild(CurrentKindLabel);
            col.AddChild(CurrentIntentRow);

            // Exact Buff / Debuff / Status / Block / Heal / Summon effects of current intent
            EffectsBox.AddThemeConstantOverride("separation", 3);
            col.AddChild(EffectsBox);

            // Enemy's currently active powers
            PowersRow.AddThemeConstantOverride("h_separation", 3);
            PowersRow.AddThemeConstantOverride("v_separation", 3);
            col.AddChild(PowersRow);

            // Next turn prediction + cycle + optional expanded tree
            col.AddChild(NextSep);
            NextBox.AddThemeConstantOverride("separation", 2);
            NextHeading.AddThemeColorOverride("font_color", HudStyle.Muted);
            NextBox.AddChild(NextHeading);

            CycleLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
            CycleLabel.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.18f));
            NextBox.AddChild(CycleLabel);

            ExpandedLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
            ExpandedLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
            NextBox.AddChild(ExpandedLabel);
            col.AddChild(NextBox);

            Box.MouseEntered += () => { CardHovered = true; onHoverChanged(this, true); };
            Box.MouseExited += () => { CardHovered = false; onHoverChanged(this, false); };
            Box.GuiInput += ev => {
                if (ev is InputEventMouseButton { Pressed: true, ButtonIndex: MouseButton.Left }) {
                    PinnedExpanded = !PinnedExpanded;
                    onToggleExpand(this);
                    Box.AcceptEvent();
                }
            };
        }

        public void SetStyle(bool highlighted, bool highDanger) {
            int next = highlighted ? 2 : highDanger ? 1 : 0;
            if (appliedStyle == next) return;
            appliedStyle = next;
            Box.AddThemeStyleboxOverride("panel", next == 2 ? CardHighlight : next == 1 ? CardDanger : CardNormal);
            Name.AddThemeColorOverride("font_color", next == 2 ? HudStyle.Gold.Lightened(.18f) : HudStyle.Ink);
        }
    }

    private static readonly StyleBoxFlat ToggleNormal = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 4, 1, 4, 1);
    private static readonly StyleBoxFlat ToggleHover = HudStyle.Chip(new Color("#213844ee"), HudStyle.Gold, 4, 1, 4, 1);
    private static readonly StyleBoxFlat TogglePressed = HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 4, 1, 4, 1);

    private static readonly StyleBoxFlat EffectBgBuff = HudStyle.Chip(new Color("#112624d8"), new Color("#3c7d63"), 5, 3, 4, 1);
    private static readonly StyleBoxFlat EffectBgDebuff = HudStyle.Chip(new Color("#261519d8"), new Color("#8c3e44"), 5, 3, 4, 1);
    private static readonly StyleBoxFlat EffectBgCard = HudStyle.Chip(new Color("#211729d8"), new Color("#7a549c"), 5, 3, 4, 1);
    private static readonly StyleBoxFlat EffectBgBlock = HudStyle.Chip(new Color("#122430d8"), new Color("#437ca3"), 5, 3, 4, 1);
    private static readonly StyleBoxFlat EffectBgNeutral = HudStyle.Chip(new Color("#18252dd8"), HudStyle.StsRim, 5, 3, 4, 1);

    private static readonly StyleBoxFlat PowerBuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Positive, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerDebuff = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.Danger, 2, 2, 4, 1);
    private static readonly StyleBoxFlat PowerNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 2, 2, 4, 1);

    private static bool savedCollapsed;

    public readonly VBoxContainer Root = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly HBoxContainer headerRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Button toggleBtn = new() { CustomMinimumSize = new Vector2(24, 22), SizeFlagsVertical = Control.SizeFlags.ShrinkCenter, FocusMode = Control.FocusModeEnum.None };
    private readonly TextureRect headerIcon = HudIcons.MakeIcon(HudIcons.Reticle, 16);
    private readonly Label headerTitle = HudStyle.OutlinedLabel(true, 2);
    private readonly Label headerCount = HudStyle.OutlinedLabel(false, 2);
    private readonly ScrollContainer scroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly VBoxContainer list = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<EnemyCard> cardPool = new();

    private readonly InfoHoverTooltip tooltip;
    private readonly Action onLayoutChanged;
    private int fontSize = 14;
    private bool lastKo;
    private string? externalHoverId;
    private string? internalHoverId;
    private Control? internalHoverHitbox;
    private IReadOnlyList<EnemyPatternSnapshot> latestEnemies = Array.Empty<EnemyPatternSnapshot>();
    private HashSet<string>? latestKillable;

    public bool Collapsed { get; private set; } = savedCollapsed;
    public bool Visible => GodotObject.IsInstanceValid(Root) && Root.Visible;
    public Control? HoveredEnemyHitbox => internalHoverHitbox != null && GodotObject.IsInstanceValid(internalHoverHitbox) ? internalHoverHitbox : null;
    public Rect2 Rect => Visible ? Root.GetRect() : default;

    public EnemyIntelPanel(Control parent, InfoHoverTooltip infoTooltip, Action onLayoutChange) {
        tooltip = infoTooltip;
        onLayoutChanged = onLayoutChange;

        Root.AddThemeConstantOverride("separation", 5);
        parent.AddChild(Root);

        headerRow.AddThemeConstantOverride("separation", 5);
        toggleBtn.AddThemeStyleboxOverride("normal", ToggleNormal);
        toggleBtn.AddThemeStyleboxOverride("hover", ToggleHover);
        toggleBtn.AddThemeStyleboxOverride("pressed", TogglePressed);
        toggleBtn.Pressed += ToggleCollapse;
        headerRow.AddChild(toggleBtn);
        headerRow.AddChild(headerIcon);

        headerTitle.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        headerTitle.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        headerTitle.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        headerRow.AddChild(headerTitle);

        headerCount.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        headerCount.AddThemeColorOverride("font_color", HudStyle.Muted);
        headerRow.AddChild(headerCount);
        Root.AddChild(headerRow);

        list.AddThemeConstantOverride("separation", 6);
        scroll.AddChild(list);
        scroll.Visible = !Collapsed;
        Root.AddChild(scroll);

        UpdateToggleVisual();
        SetFontSize(fontSize);
    }

    private void ToggleCollapse() {
        Collapsed = !Collapsed;
        savedCollapsed = Collapsed;
        scroll.Visible = !Collapsed;
        if (Collapsed) {
            internalHoverId = null;
            internalHoverHitbox = null;
        }
        UpdateToggleVisual();
        onLayoutChanged();
    }

    private void UpdateToggleVisual() {
        HudIcons.SetButtonIcon(toggleBtn, Collapsed ? HudIcons.ChevronRight : HudIcons.ChevronDown, 12);
        toggleBtn.Text = "";
        toggleBtn.TooltipText = Collapsed
            ? (lastKo ? "적 의도 및 효과 패널 펼치기" : "Expand enemy intent panel")
            : (lastKo ? "적 의도 및 효과 패널 접기" : "Collapse enemy intent panel");
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        headerTitle.AddThemeFontSizeOverride("font_size", fontSize);
        headerCount.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 2));
        foreach (var card in cardPool) ApplyCardFont(card);
    }

    private void ApplyCardFont(EnemyCard card) {
        int main = Math.Max(11, fontSize - 1);
        int sub = Math.Max(10, fontSize - 2);
        int micro = Math.Max(10, fontSize - 3);
        card.Name.AddThemeFontSizeOverride("font_size", main);
        card.KillTag.AddThemeFontSizeOverride("font_size", micro);
        card.CurrentKindLabel.AddThemeFontSizeOverride("font_size", sub);
        card.NextHeading.AddThemeFontSizeOverride("font_size", micro);
        card.CycleLabel.AddThemeFontSizeOverride("font_size", micro);
        card.ExpandedLabel.AddThemeFontSizeOverride("font_size", micro);
        foreach (var g in card.CurrentGlyphs) g.Value.AddThemeFontSizeOverride("font_size", main);
        foreach (var e in card.EffectRows) {
            e.Name.AddThemeFontSizeOverride("font_size", sub);
            e.Target.AddThemeFontSizeOverride("font_size", micro);
            e.Desc.AddThemeFontSizeOverride("normal_font_size", micro);
            e.Desc.AddThemeFontSizeOverride("bold_font_size", micro);
        }
        foreach (var nr in card.NextRows) {
            nr.ProbTag.AddThemeFontSizeOverride("font_size", micro);
            nr.DetailText.AddThemeFontSizeOverride("font_size", micro);
            foreach (var g in nr.Glyphs) g.Value.AddThemeFontSizeOverride("font_size", micro);
        }
    }

    public void SetExternalHoveredEnemy(string? enemyId) {
        if (externalHoverId == enemyId) return;
        externalHoverId = enemyId;
        RefreshCards();
    }

    public void Sync(IReadOnlyList<EnemyPatternSnapshot> enemies, HashSet<string>? killableSet, bool ko) {
        lastKo = ko;
        latestEnemies = enemies;
        latestKillable = killableSet;
        Root.Visible = enemies.Count > 0;
        if (!Root.Visible) {
            internalHoverId = null;
            internalHoverHitbox = null;
            return;
        }
        HudStyle.SetText(headerTitle, ko ? "적 의도 · 강화/약화" : "Enemy Intents");
        HudStyle.SetText(headerCount, ko ? $"{enemies.Count}체" : $"{enemies.Count}");
        UpdateToggleVisual();
        RefreshCards();
    }

    private void RefreshCards() {
        if (!Root.Visible) return;
        bool ko = lastKo;
        int count = latestEnemies.Count;
        bool compactByDefault = count >= 3;
        bool altHeld = Godot.Input.IsKeyPressed(Key.Alt);

        while (cardPool.Count < count) {
            var card = new EnemyCard(
                onHoverChanged: (c, hovered) => {
                    if (hovered) {
                        internalHoverId = c.EnemyId;
                        internalHoverHitbox = c.Hitbox;
                    } else if (internalHoverId == c.EnemyId) {
                        internalHoverId = null;
                        internalHoverHitbox = null;
                    }
                    RefreshCards();
                    onLayoutChanged();
                },
                onToggleExpand: _ => {
                    RefreshCards();
                    onLayoutChanged();
                }
            );
            ApplyCardFont(card);
            list.AddChild(card.Box);
            cardPool.Add(card);
        }

        for (int i = 0; i < cardPool.Count; i++) {
            var card = cardPool[i];
            card.Box.Visible = i < count;
            if (!card.Box.Visible) {
                card.EnemyId = "";
                card.Hitbox = null;
                continue;
            }
            var snap = latestEnemies[i];
            card.EnemyId = snap.EnemyId;
            card.Hitbox = snap.Hitbox;

            bool highlighted = card.CardHovered || externalHoverId == snap.EnemyId;
            bool showFullDetails = !compactByDefault || highlighted || card.PinnedExpanded || altHeld;
            bool showExpandedTree = card.PinnedExpanded || (highlighted && altHeld);
            bool killable = latestKillable?.Contains(snap.EnemyId) == true;
            bool highDanger = snap.NextGuaranteedAttack && snap.NextMaxDamage >= 16 || snap.NextHeavyDebuff;

            card.SetStyle(highlighted, highDanger);
            HudStyle.SetText(card.Name, snap.EnemyName);
            card.KillTag.Visible = killable;
            if (killable) HudStyle.SetText(card.KillTag, ko ? "처치 가능" : "KILL");
            card.HpBar.SetValues(snap.Hp, snap.MaxHp, snap.Block, fontSize);

            // 1) Current turn official intent icons + damage
            var intents = snap.CurrentIntents ?? Array.Empty<EnemyIntentGlyph>();
            SyncGlyphList(card.CurrentGlyphBox, card.CurrentGlyphs, intents, iconSize: 22, Math.Max(11, fontSize - 1));
            var kindLabels = intents.Select(g => {
                var (k, e) = MonsterPatternReader.IntentLabel(g.Type, g.CardCount);
                return ko ? k : e;
            }).Distinct().ToArray();
            HudStyle.SetText(card.CurrentKindLabel, kindLabels.Length > 0 ? string.Join(" + ", kindLabels) : (ko ? snap.CurrentMoveKo : snap.CurrentMoveEn));
            bool hasAttack = intents.Any(g => g.Type == IntentType.Attack || g.Type == IntentType.DeathBlow);
            bool hasDebuff = intents.Any(g => g.Type is IntentType.Debuff or IntentType.DebuffStrong or IntentType.CardDebuff or IntentType.StatusCard);
            card.CurrentKindLabel.AddThemeColorOverride("font_color",
                hasAttack ? HudStyle.Danger.Lightened(.18f) : hasDebuff ? HudStyle.Curse.Lightened(.15f) : HudStyle.Gold.Lightened(.12f));

            // 2) Exact Buff/Debuff/Status/Block/Heal/Summon effects for current intent
            var effects = snap.CurrentEffects ?? Array.Empty<EnemyMoveEffect>();
            card.EffectsBox.Visible = effects.Length > 0;
            while (card.EffectRows.Count < effects.Length) {
                var er = new EffectRow(tooltip);
                int sub = Math.Max(10, fontSize - 2);
                int micro = Math.Max(10, fontSize - 3);
                er.Name.AddThemeFontSizeOverride("font_size", sub);
                er.Target.AddThemeFontSizeOverride("font_size", micro);
                er.Desc.AddThemeFontSizeOverride("normal_font_size", micro);
                er.Desc.AddThemeFontSizeOverride("bold_font_size", micro);
                card.EffectsBox.AddChild(er.Box);
                card.EffectRows.Add(er);
            }
            for (int eIdx = 0; eIdx < card.EffectRows.Count; eIdx++) {
                var er = card.EffectRows[eIdx];
                er.Box.Visible = eIdx < effects.Length;
                if (!er.Box.Visible) { er.TipTitle = ""; continue; }
                var eff = effects[eIdx];
                var (bg, accent, nameColor) = EffectPalette(eff.Kind);
                er.Box.AddThemeStyleboxOverride("panel", bg);
                er.AccentBar.Color = accent;
                if (er.Icon.Texture != eff.Icon) er.Icon.Texture = eff.Icon;
                er.Icon.Visible = eff.Icon != null;

                string baseName = ko ? eff.NameKo : eff.NameEn;
                string amountStr = eff.Amount is int amt && amt != 0
                    ? (eff.Kind == "card" ? $" ×{amt}" : eff.Kind is "block" or "heal" ? $" +{amt}" : $" {amt}")
                    : "";
                HudStyle.SetText(er.Name, baseName + amountStr);
                er.Name.AddThemeColorOverride("font_color", nameColor);

                string targetTxt = ko ? eff.TargetKo : eff.TargetEn;
                er.Target.Visible = targetTxt.Length > 0;
                if (er.Target.Visible) HudStyle.SetText(er.Target, targetTxt);

                bool showDesc = showFullDetails && !string.IsNullOrWhiteSpace(eff.DescriptionRich);
                er.Desc.Visible = showDesc;
                if (showDesc)
                    HudStyle.SetRichText(er.Desc, HudStyle.GameRichText(eff.DescriptionRich, Math.Max(11, fontSize - 2)));

                er.TipIcon = eff.Icon;
                er.TipTitle = baseName;
                er.TipBadge = targetTxt + (amountStr.Length > 0 ? " ·" + amountStr : "");
                er.TipBody = !string.IsNullOrWhiteSpace(eff.DescriptionRich) ? eff.DescriptionRich : eff.DescriptionPlain;
                er.TipAccent = accent;
            }

            // 3) Currently active powers on the enemy
            var powers = snap.ActivePowers ?? Array.Empty<EnemyActivePower>();
            card.PowersRow.Visible = powers.Length > 0;
            int shownPowers = Math.Min(powers.Length, 8);
            while (card.PowerCells.Count < shownPowers) {
                var pc = new PowerMiniCell(tooltip);
                card.PowersRow.AddChild(pc.Box);
                card.PowerCells.Add(pc);
            }
            for (int pIdx = 0; pIdx < card.PowerCells.Count; pIdx++) {
                var pc = card.PowerCells[pIdx];
                pc.Box.Visible = pIdx < shownPowers;
                if (!pc.Box.Visible) { pc.TipTitle = ""; continue; }
                var p = powers[pIdx];
                if (pc.Icon.Texture != p.Icon) pc.Icon.Texture = p.Icon;
                Color pEdge = p.Type == PowerType.Debuff ? HudStyle.Danger : p.Type == PowerType.Buff ? HudStyle.Positive : HudStyle.StsRim;
                pc.Box.AddThemeStyleboxOverride("panel",
                    p.Type == PowerType.Debuff ? PowerDebuff : p.Type == PowerType.Buff ? PowerBuff : PowerNeutral);
                pc.Amount.Visible = p.Amount != 0;
                if (pc.Amount.Visible) HudStyle.SetText(pc.Amount, p.Amount.ToString());
                pc.TipIcon = p.Icon;
                pc.TipTitle = p.Title;
                pc.TipBadge = p.Amount != 0 ? p.Amount.ToString() : "";
                pc.TipBody = p.DescriptionRich;
                pc.TipAccent = pEdge;
            }

            // 4) Next-turn forecast with official intent icons
            var nextMoves = snap.Next ?? Array.Empty<EnemyMoveSummary>();
            bool hasNext = nextMoves.Length > 0;
            card.NextSep.Visible = hasNext;
            card.NextBox.Visible = hasNext;
            if (hasNext) {
                HudStyle.SetText(card.NextHeading,
                    snap.HistoryGap
                        ? (ko ? "다음 턴 후보" : "Next candidates")
                        : nextMoves.Length == 1 && nextMoves[0].ConditionEn == null
                            ? (ko ? "다음 턴 (확정)" : "Next turn (100%)")
                            : (ko ? "다음 턴 예상" : "Next turn"));

                int shownNext = Math.Min(nextMoves.Length, showFullDetails ? 3 : 2);
                while (card.NextRows.Count < shownNext) {
                    var nr = new NextMoveRow();
                    int micro = Math.Max(10, fontSize - 3);
                    nr.ProbTag.AddThemeFontSizeOverride("font_size", micro);
                    nr.DetailText.AddThemeFontSizeOverride("font_size", micro);
                    card.NextBox.AddChild(nr.Row);
                    card.NextBox.MoveChild(nr.Row, card.NextBox.GetChildCount() - 3); // Keep Cycle & Expanded at bottom
                    card.NextRows.Add(nr);
                }
                for (int nIdx = 0; nIdx < card.NextRows.Count; nIdx++) {
                    var nr = card.NextRows[nIdx];
                    nr.Row.Visible = nIdx < shownNext;
                    if (!nr.Row.Visible) continue;
                    var nm = nextMoves[nIdx];
                    string tag = nm.ConditionEn != null
                        ? (ko ? nm.ConditionKo! : nm.ConditionEn!)
                        : nm.Prob is int prob ? $"{prob}%" : (ko ? "후보" : "?");
                    HudStyle.SetText(nr.ProbTag, tag);
                    nr.ProbTag.AddThemeColorOverride("font_color", nm.Prob >= 75 ? HudStyle.Gold.Lightened(.12f) : HudStyle.Muted);

                    var nGlyphs = nm.Intents ?? Array.Empty<EnemyIntentGlyph>();
                    SyncGlyphList(nr.IconsBox, nr.Glyphs, nGlyphs, iconSize: 16, Math.Max(10, fontSize - 3));

                    string detailStr = nm.Details.Length > 0
                        ? string.Join(", ", nm.Details.Take(2))
                        : string.Join("+", nGlyphs.Where(g => g.Type != IntentType.Attack).Select(g => ko ? MonsterPatternReader.IntentLabel(g.Type, g.CardCount).Ko : MonsterPatternReader.IntentLabel(g.Type, g.CardCount).En));
                    string rule = ko ? (nm.RuleKo ?? "") : (nm.RuleEn ?? "");
                    if (rule.Length > 0) detailStr = detailStr.Length > 0 ? $"{detailStr} ({rule})" : $"({rule})";
                    nr.DetailText.Visible = detailStr.Length > 0;
                    if (nr.DetailText.Visible) HudStyle.SetText(nr.DetailText, detailStr);
                }

                // Cycle summary when deterministic
                bool showCycle = snap.Cycle is { Steps.Length: > 0 } && (showFullDetails || nextMoves.Length == 1);
                card.CycleLabel.Visible = showCycle;
                if (showCycle && snap.Cycle != null) {
                    var parts = new string[snap.Cycle.Steps.Length];
                    for (int cIdx = 0; cIdx < snap.Cycle.Steps.Length; cIdx++)
                        parts[cIdx] = cIdx == snap.Cycle.CurrentIndex ? $"[{snap.Cycle.Steps[cIdx]}]" : snap.Cycle.Steps[cIdx];
                    HudStyle.SetText(card.CycleLabel, (ko ? "순환: " : "Cycle: ") + string.Join(" → ", parts));
                }

                // Full pattern tree on click/pin or Alt+hover
                var exp = ko ? snap.ExpandedLinesKo : snap.ExpandedLinesEn;
                card.ExpandedLabel.Visible = showExpandedTree && exp.Length > 0;
                if (card.ExpandedLabel.Visible)
                    HudStyle.SetText(card.ExpandedLabel, string.Join("\n", exp));
            }
        }
    }

    private static void SyncGlyphList(HBoxContainer host, List<IntentGlyphChip> pool, EnemyIntentGlyph[] glyphs, int iconSize, int textSize) {
        while (pool.Count < glyphs.Length) {
            var chip = new IntentGlyphChip(iconSize);
            chip.Value.AddThemeFontSizeOverride("font_size", textSize);
            host.AddChild(chip.Row);
            pool.Add(chip);
        }
        for (int i = 0; i < pool.Count; i++) {
            var chip = pool[i];
            chip.Row.Visible = i < glyphs.Length;
            if (!chip.Row.Visible) continue;
            var g = glyphs[i];
            if (chip.Icon.Texture != g.Icon) chip.Icon.Texture = g.Icon;
            chip.Icon.Visible = g.Icon != null;
            if (g.Damage is int dmg) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, g.Hits > 1 ? $"{dmg}×{g.Hits}" : dmg.ToString());
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Danger.Lightened(.22f));
            } else if (g.CardCount is int cc && cc > 0) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, $"×{cc}");
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Curse.Lightened(.18f));
            } else {
                chip.Value.Visible = false;
            }
        }
    }

    private static (StyleBoxFlat Bg, Color Accent, Color NameColor) EffectPalette(string kind) => kind switch {
        "buff" => (EffectBgBuff, HudStyle.Positive, HudStyle.Positive.Lightened(.18f)),
        "debuff" => (EffectBgDebuff, HudStyle.Danger, HudStyle.Danger.Lightened(.22f)),
        "card" => (EffectBgCard, HudStyle.Curse, HudStyle.Curse.Lightened(.2f)),
        "block" => (EffectBgBlock, HudStyle.Block, HudStyle.Block.Lightened(.2f)),
        "heal" => (EffectBgBuff, HudStyle.Positive, HudStyle.Positive.Lightened(.18f)),
        "summon" => (EffectBgNeutral, HudStyle.Gold, HudStyle.Gold.Lightened(.15f)),
        _ => (EffectBgNeutral, HudStyle.StsRim, HudStyle.Ink)
    };

    public float Layout(float x, float topY, float width, float maxTotalHeight) {
        if (!Root.Visible) return 0f;
        headerRow.CustomMinimumSize = new Vector2(width, 0);
        float headerH = headerRow.GetCombinedMinimumSize().Y + 5f;
        if (Collapsed) {
            scroll.Visible = false;
            scroll.CustomMinimumSize = Vector2.Zero;
            scroll.MouseFilter = Control.MouseFilterEnum.Ignore;
            Root.Position = new Vector2(x, topY);
            Root.Size = new Vector2(width, headerH);
            return headerH;
        }
        scroll.Visible = true;
        list.CustomMinimumSize = new Vector2(width - 6f, 0);
        float natural = list.GetCombinedMinimumSize().Y + 4f;
        float maxScroll = Math.Max(64f, maxTotalHeight - headerH);
        float scrollH = Math.Min(natural, maxScroll);
        scroll.CustomMinimumSize = new Vector2(width, scrollH);
        scroll.MouseFilter = natural > maxScroll ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;

        float totalH = headerH + scrollH;
        Root.Position = new Vector2(x, topY);
        Root.Size = new Vector2(width, totalH);
        return totalH;
    }

    public void Dispose() {
        if (GodotObject.IsInstanceValid(Root)) {
            Root.Hide();
            Root.QueueFree();
        }
    }
}
