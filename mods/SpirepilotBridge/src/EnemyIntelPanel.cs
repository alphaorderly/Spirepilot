using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;

namespace SpirepilotBridge;

// Top-right tactical enemy intel card during combat:
// - Hidden by default so the battlefield and right column stay completely unobstructed (especially in 2+ enemy fights).
// - Appears ONLY while hovering an enemy on the battlefield, displaying that single hovered enemy's:
//   * Official STS2 intent icons, damage/hits/card counts
//   * Exact buff/debuff/status/block/heal/summon breakdowns (with official icons, target badges, and rich BBCode text)
//   * Active powers (icon + name + stack count)
//   * Next-turn pattern lookahead & cycle (hold Alt for full pattern tree)
// - Entirely MouseFilter.Ignore so it never steals cursor focus, causes hover flicker, or disturbs Discard/End Turn layout.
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
        public readonly PanelContainer Box = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly ColorRect AccentBar = new() { CustomMinimumSize = new Vector2(3, 0), SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 18);
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Target = HudStyle.OutlinedLabel(false, 2);
        public readonly RichTextLabel Desc = HudStyle.RichLabel();

        public EffectRow() {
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
        }
    }

    private sealed class PowerChip {
        public readonly PanelContainer Box = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 15);
        public readonly Label Label = HudStyle.OutlinedLabel(true, 2);

        public PowerChip() {
            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 3);
            row.AddChild(Icon);
            Label.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            row.AddChild(Label);
            Box.AddChild(row);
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
            CustomMinimumSize = new Vector2(86, 17);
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
            DrawRect(new Rect2(Vector2.Zero, s), new Color("#0c141ae6"));
            if (ratio > 0f) {
                Color fill = Block > 0 ? new Color("#3c7ea6") : ratio < 0.35f ? new Color("#d94848") : new Color("#b83939");
                DrawRect(new Rect2(1f, 1f, Math.Max(2f, (s.X - 2f) * ratio), s.Y - 2f), fill);
                DrawLine(new Vector2(1f, 1.5f), new Vector2(Math.Max(2f, (s.X - 2f) * ratio), 1.5f), fill.Lightened(.25f), 1f);
            }
            Color border = Block > 0 ? HudStyle.Block : HudStyle.StsRim.Darkened(.15f);
            DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), border, false, Block > 0 ? 1.5f : 1f);
        }
    }

    private static readonly StyleBoxFlat CardNormal = HudStyle.StsCard(new Color("#101c24f5"), HudStyle.Gold.Darkened(.12f), 10, 8, 8, 2);
    private static readonly StyleBoxFlat CardDanger = HudStyle.StsCard(new Color("#1f1418f5"), HudStyle.Danger.Lightened(.05f), 10, 8, 8, 2);

    private static readonly StyleBoxFlat EffectBgBuff = HudStyle.Chip(new Color("#112624e0"), new Color("#3c7d63"), 6, 4, 5, 1);
    private static readonly StyleBoxFlat EffectBgDebuff = HudStyle.Chip(new Color("#261519e0"), new Color("#8c3e44"), 6, 4, 5, 1);
    private static readonly StyleBoxFlat EffectBgCard = HudStyle.Chip(new Color("#211729e0"), new Color("#7a549c"), 6, 4, 5, 1);
    private static readonly StyleBoxFlat EffectBgBlock = HudStyle.Chip(new Color("#122430e0"), new Color("#437ca3"), 6, 4, 5, 1);
    private static readonly StyleBoxFlat EffectBgNeutral = HudStyle.Chip(new Color("#18252de0"), HudStyle.StsRim, 6, 4, 5, 1);

    private static readonly StyleBoxFlat PowerBuff = HudStyle.Chip(new Color("#102422e8"), HudStyle.Positive.Darkened(.1f), 5, 2, 4, 1);
    private static readonly StyleBoxFlat PowerDebuff = HudStyle.Chip(new Color("#241418e8"), HudStyle.Danger.Darkened(.08f), 5, 2, 4, 1);
    private static readonly StyleBoxFlat PowerNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 5, 2, 4, 1);

    public readonly PanelContainer Root = new() {
        MouseFilter = Control.MouseFilterEnum.Ignore,
        ClipContents = true,
        ZIndex = 20,
        Visible = false
    };

    private readonly VBoxContainer content = new() {
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    private readonly TextureRect headerIcon = HudIcons.MakeIcon(HudIcons.Reticle, 15);
    private readonly Label nameLabel = HudStyle.OutlinedLabel(true, 2);
    private readonly Label killTag = HudStyle.OutlinedLabel(true, 2);
    private readonly MiniHpBar hpBar = new();

    private readonly HBoxContainer currentIntentRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HBoxContainer currentGlyphBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<IntentGlyphChip> currentGlyphs = new();
    private readonly Label currentKindLabel = HudStyle.OutlinedLabel(true, 2);

    private readonly VBoxContainer effectsBox = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<EffectRow> effectRows = new();

    private readonly HFlowContainer powersRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<PowerChip> powerChips = new();

    private readonly HSeparator nextSep = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly VBoxContainer nextBox = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label nextHeading = HudStyle.OutlinedLabel(true, 2);
    private readonly List<NextMoveRow> nextRows = new();
    private readonly Label cycleLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly Label expandedLabel = HudStyle.Label();
    private readonly Label altHintLabel = HudStyle.OutlinedLabel(false, 2);

    private readonly Dictionary<string, EnemyPatternSnapshot> byId = new(StringComparer.Ordinal);
    private HashSet<string>? latestKillable;
    private string? hoveredEnemyId;
    private bool lastAltHeld;
    private int appliedStyle = -1;
    private int fontSize = 14;
    private bool lastKo;

    // Cached placement slot provided by CombatDockView.Place() so 60fps hover changes re-layout immediately.
    private float slotX, slotTopY, slotWidth = 280f, slotMaxHeight = 420f;
    private bool hasSlot;

    public bool Visible => GodotObject.IsInstanceValid(Root) && Root.Visible;
    public Rect2 Rect => Visible ? Root.GetRect() : default;

    public EnemyIntelPanel(Control parent) {
        Root.AddThemeStyleboxOverride("panel", CardNormal);
        parent.AddChild(Root);

        content.AddThemeConstantOverride("separation", 5);
        Root.AddChild(content);

        // Header: Reticle + Enemy name + KILL tag + Mini HP bar
        var head = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        head.AddThemeConstantOverride("separation", 5);
        head.AddChild(headerIcon);

        nameLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        nameLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        nameLabel.ClipText = true;
        nameLabel.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        nameLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.16f));
        head.AddChild(nameLabel);

        killTag.Visible = false;
        killTag.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        killTag.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.Warm, HudStyle.Gold, 4, 0, 4, 1));
        killTag.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.2f));
        head.AddChild(killTag);

        head.AddChild(hpBar);
        content.AddChild(head);

        // Current turn intent row: official STS2 icons + damage/hits + intent summary
        currentIntentRow.AddThemeConstantOverride("separation", 6);
        currentGlyphBox.AddThemeConstantOverride("separation", 6);
        currentIntentRow.AddChild(currentGlyphBox);

        currentKindLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        currentKindLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        currentKindLabel.ClipText = true;
        currentKindLabel.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        currentKindLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.1f));
        currentIntentRow.AddChild(currentKindLabel);
        content.AddChild(currentIntentRow);

        // Exact Buff / Debuff / Status / Block / Heal / Summon effects of current intent
        effectsBox.AddThemeConstantOverride("separation", 4);
        content.AddChild(effectsBox);

        // Enemy's active powers (icon + name + stack)
        powersRow.AddThemeConstantOverride("h_separation", 4);
        powersRow.AddThemeConstantOverride("v_separation", 4);
        content.AddChild(powersRow);

        // Next turn prediction + cycle + optional Alt expanded tree
        content.AddChild(nextSep);
        nextBox.AddThemeConstantOverride("separation", 3);
        nextHeading.AddThemeColorOverride("font_color", HudStyle.Muted);
        nextBox.AddChild(nextHeading);

        cycleLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        cycleLabel.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.18f));
        nextBox.AddChild(cycleLabel);

        expandedLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        expandedLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
        nextBox.AddChild(expandedLabel);

        altHintLabel.AddThemeColorOverride("font_color", HudStyle.Muted.Darkened(.12f));
        nextBox.AddChild(altHintLabel);
        content.AddChild(nextBox);

        SetFontSize(fontSize);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        int main = Math.Max(12, fontSize);
        int sub = Math.Max(11, fontSize - 1);
        int micro = Math.Max(10, fontSize - 2);
        nameLabel.AddThemeFontSizeOverride("font_size", main);
        killTag.AddThemeFontSizeOverride("font_size", micro);
        currentKindLabel.AddThemeFontSizeOverride("font_size", sub);
        nextHeading.AddThemeFontSizeOverride("font_size", micro);
        cycleLabel.AddThemeFontSizeOverride("font_size", micro);
        expandedLabel.AddThemeFontSizeOverride("font_size", micro);
        altHintLabel.AddThemeFontSizeOverride("font_size", Math.Max(9, micro - 1));
        foreach (var g in currentGlyphs) g.Value.AddThemeFontSizeOverride("font_size", main);
        foreach (var e in effectRows) {
            e.Name.AddThemeFontSizeOverride("font_size", sub);
            e.Target.AddThemeFontSizeOverride("font_size", micro);
            e.Desc.AddThemeFontSizeOverride("normal_font_size", micro);
            e.Desc.AddThemeFontSizeOverride("bold_font_size", micro);
        }
        foreach (var pc in powerChips) pc.Label.AddThemeFontSizeOverride("font_size", micro);
        foreach (var nr in nextRows) {
            nr.ProbTag.AddThemeFontSizeOverride("font_size", micro);
            nr.DetailText.AddThemeFontSizeOverride("font_size", micro);
            foreach (var g in nr.Glyphs) g.Value.AddThemeFontSizeOverride("font_size", micro);
        }
    }

    public void Sync(IReadOnlyList<EnemyPatternSnapshot> enemies, HashSet<string>? killableSet, bool ko) {
        lastKo = ko;
        latestKillable = killableSet;
        byId.Clear();
        for (int i = 0; i < enemies.Count; i++) byId[enemies[i].EnemyId] = enemies[i];
        RefreshCard();
    }

    public void SetHoveredEnemy(string? enemyId) {
        bool altHeld = Godot.Input.IsKeyPressed(Key.Alt);
        if (hoveredEnemyId != enemyId || lastAltHeld != altHeld) {
            hoveredEnemyId = enemyId;
            lastAltHeld = altHeld;
            RefreshCard();
        }
        if (hasSlot && Root.Visible) ApplyBounds();
    }

    private void RefreshCard() {
        if (string.IsNullOrEmpty(hoveredEnemyId) || !byId.TryGetValue(hoveredEnemyId, out var snap)) {
            Root.Visible = false;
            return;
        }
        Root.Visible = true;
        bool ko = lastKo;
        bool altHeld = Godot.Input.IsKeyPressed(Key.Alt);
        lastAltHeld = altHeld;

        bool killable = latestKillable?.Contains(snap.EnemyId) == true;
        bool highDanger = (snap.NextGuaranteedAttack && snap.NextMaxDamage >= 16) || snap.NextHeavyDebuff;
        int nextStyle = highDanger ? 1 : 0;
        if (appliedStyle != nextStyle) {
            appliedStyle = nextStyle;
            Root.AddThemeStyleboxOverride("panel", nextStyle == 1 ? CardDanger : CardNormal);
        }

        HudStyle.SetText(nameLabel, snap.EnemyName);
        killTag.Visible = killable;
        if (killable) HudStyle.SetText(killTag, ko ? "처치 가능" : "KILL");
        hpBar.SetValues(snap.Hp, snap.MaxHp, snap.Block, fontSize);

        // 1) Current turn official intent icons + damage + label
        var intents = snap.CurrentIntents ?? Array.Empty<EnemyIntentGlyph>();
        SyncGlyphList(currentGlyphBox, currentGlyphs, intents, iconSize: 22, Math.Max(12, fontSize));
        var kindLabels = intents.Select(g => {
            var (k, e) = MonsterPatternReader.IntentLabel(g.Type, g.CardCount);
            return ko ? k : e;
        }).Distinct().ToArray();
        HudStyle.SetText(currentKindLabel, kindLabels.Length > 0 ? string.Join(" + ", kindLabels) : (ko ? snap.CurrentMoveKo : snap.CurrentMoveEn));
        bool hasAttack = intents.Any(g => g.Type == IntentType.Attack || g.Type == IntentType.DeathBlow);
        bool hasDebuff = intents.Any(g => g.Type is IntentType.Debuff or IntentType.DebuffStrong or IntentType.CardDebuff or IntentType.StatusCard);
        currentKindLabel.AddThemeColorOverride("font_color",
            hasAttack ? HudStyle.Danger.Lightened(.18f) : hasDebuff ? HudStyle.Curse.Lightened(.15f) : HudStyle.Gold.Lightened(.12f));

        // 2) Exact Buff/Debuff/Status/Block/Heal/Summon effects of current intent
        var effects = snap.CurrentEffects ?? Array.Empty<EnemyMoveEffect>();
        effectsBox.Visible = effects.Length > 0;
        while (effectRows.Count < effects.Length) {
            var er = new EffectRow();
            int sub = Math.Max(11, fontSize - 1);
            int micro = Math.Max(10, fontSize - 2);
            er.Name.AddThemeFontSizeOverride("font_size", sub);
            er.Target.AddThemeFontSizeOverride("font_size", micro);
            er.Desc.AddThemeFontSizeOverride("normal_font_size", micro);
            er.Desc.AddThemeFontSizeOverride("bold_font_size", micro);
            effectsBox.AddChild(er.Box);
            effectRows.Add(er);
        }
        for (int i = 0; i < effectRows.Count; i++) {
            var er = effectRows[i];
            er.Box.Visible = i < effects.Length;
            if (!er.Box.Visible) continue;
            var eff = effects[i];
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

            bool showDesc = !string.IsNullOrWhiteSpace(eff.DescriptionRich);
            er.Desc.Visible = showDesc;
            if (showDesc)
                HudStyle.SetRichText(er.Desc, HudStyle.GameRichText(eff.DescriptionRich, Math.Max(11, fontSize - 2)));
        }

        // 3) Currently active powers on the enemy
        var powers = snap.ActivePowers ?? Array.Empty<EnemyActivePower>();
        powersRow.Visible = powers.Length > 0;
        int shownPowers = Math.Min(powers.Length, 8);
        while (powerChips.Count < shownPowers) {
            var pc = new PowerChip();
            pc.Label.AddThemeFontSizeOverride("font_size", Math.Max(10, fontSize - 2));
            powersRow.AddChild(pc.Box);
            powerChips.Add(pc);
        }
        for (int i = 0; i < powerChips.Count; i++) {
            var pc = powerChips[i];
            pc.Box.Visible = i < shownPowers;
            if (!pc.Box.Visible) continue;
            var p = powers[i];
            if (pc.Icon.Texture != p.Icon) pc.Icon.Texture = p.Icon;
            pc.Icon.Visible = p.Icon != null;
            pc.Box.AddThemeStyleboxOverride("panel",
                p.Type == PowerType.Debuff ? PowerDebuff : p.Type == PowerType.Buff ? PowerBuff : PowerNeutral);
            string pText = p.Amount != 0 ? $"{p.Title} {p.Amount}" : p.Title;
            HudStyle.SetText(pc.Label, pText);
            pc.Label.AddThemeColorOverride("font_color",
                p.Type == PowerType.Debuff ? HudStyle.Danger.Lightened(.18f)
                : p.Type == PowerType.Buff ? HudStyle.Positive.Lightened(.12f)
                : HudStyle.Ink);
        }

        // 4) Next-turn forecast with official intent icons
        var nextMoves = snap.Next ?? Array.Empty<EnemyMoveSummary>();
        var exp = ko ? snap.ExpandedLinesKo : snap.ExpandedLinesEn;
        bool hasNext = nextMoves.Length > 0;
        nextSep.Visible = hasNext;
        nextBox.Visible = hasNext;
        if (hasNext) {
            HudStyle.SetText(nextHeading,
                snap.HistoryGap
                    ? (ko ? "다음 턴 후보" : "Next candidates")
                    : nextMoves.Length == 1 && nextMoves[0].ConditionEn == null
                        ? (ko ? "다음 턴 (확정)" : "Next turn (100%)")
                        : (ko ? "다음 턴 예상" : "Next turn"));

            int shownNext = Math.Min(nextMoves.Length, 3);
            while (nextRows.Count < shownNext) {
                var nr = new NextMoveRow();
                int micro = Math.Max(10, fontSize - 2);
                nr.ProbTag.AddThemeFontSizeOverride("font_size", micro);
                nr.DetailText.AddThemeFontSizeOverride("font_size", micro);
                nextBox.AddChild(nr.Row);
                // Keep Cycle, Expanded, and AltHint at the bottom (last 3 children).
                nextBox.MoveChild(nr.Row, Math.Max(1, nextBox.GetChildCount() - 4));
                nextRows.Add(nr);
            }
            for (int i = 0; i < nextRows.Count; i++) {
                var nr = nextRows[i];
                nr.Row.Visible = i < shownNext;
                if (!nr.Row.Visible) continue;
                var nm = nextMoves[i];
                string tag = nm.ConditionEn != null
                    ? (ko ? nm.ConditionKo! : nm.ConditionEn!)
                    : nm.Prob is int prob ? $"{prob}%" : (ko ? "후보" : "?");
                HudStyle.SetText(nr.ProbTag, tag);
                nr.ProbTag.AddThemeColorOverride("font_color", nm.Prob >= 75 ? HudStyle.Gold.Lightened(.12f) : HudStyle.Muted);

                var nGlyphs = nm.Intents ?? Array.Empty<EnemyIntentGlyph>();
                SyncGlyphList(nr.IconsBox, nr.Glyphs, nGlyphs, iconSize: 16, Math.Max(10, fontSize - 2));

                string detailStr = nm.Details.Length > 0
                    ? string.Join(", ", nm.Details.Take(2))
                    : string.Join("+", nGlyphs.Where(g => g.Type != IntentType.Attack).Select(g => ko ? MonsterPatternReader.IntentLabel(g.Type, g.CardCount).Ko : MonsterPatternReader.IntentLabel(g.Type, g.CardCount).En));
                string rule = ko ? (nm.RuleKo ?? "") : (nm.RuleEn ?? "");
                if (rule.Length > 0) detailStr = detailStr.Length > 0 ? $"{detailStr} ({rule})" : $"({rule})";
                nr.DetailText.Visible = detailStr.Length > 0;
                if (nr.DetailText.Visible) HudStyle.SetText(nr.DetailText, detailStr);
            }

            bool showCycle = snap.Cycle is { Steps.Length: > 0 };
            cycleLabel.Visible = showCycle;
            if (showCycle && snap.Cycle != null) {
                var parts = new string[snap.Cycle.Steps.Length];
                for (int cIdx = 0; cIdx < snap.Cycle.Steps.Length; cIdx++)
                    parts[cIdx] = cIdx == snap.Cycle.CurrentIndex ? $"[{snap.Cycle.Steps[cIdx]}]" : snap.Cycle.Steps[cIdx];
                HudStyle.SetText(cycleLabel, (ko ? "순환: " : "Cycle: ") + string.Join(" → ", parts));
            }

            expandedLabel.Visible = altHeld && exp.Length > 0;
            if (expandedLabel.Visible)
                HudStyle.SetText(expandedLabel, string.Join("\n", exp));

            altHintLabel.Visible = !altHeld && exp.Length > 0;
            if (altHintLabel.Visible)
                HudStyle.SetText(altHintLabel, ko ? "Alt 키 유지: 전체 패턴 보기" : "Hold Alt: full pattern tree");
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

    public void SetSlot(float x, float topY, float width, float maxTotalHeight) {
        slotX = x;
        slotTopY = topY;
        slotWidth = Math.Max(200f, width);
        slotMaxHeight = Math.Max(120f, maxTotalHeight);
        hasSlot = true;
        ApplyBounds();
    }

    private void ApplyBounds() {
        if (!Root.Visible) return;
        float innerW = Math.Max(160f, slotWidth - 20f);
        if (Math.Abs(content.CustomMinimumSize.X - innerW) > 0.5f)
            content.CustomMinimumSize = new Vector2(innerW, 0f);
        if (Math.Abs(Root.CustomMinimumSize.X - slotWidth) > 0.5f)
            Root.CustomMinimumSize = new Vector2(slotWidth, 0f);
        float naturalH = Root.GetCombinedMinimumSize().Y;
        float clampedH = Math.Min(Math.Max(64f, naturalH), slotMaxHeight);
        var targetPos = new Vector2(slotX, slotTopY);
        var targetSize = new Vector2(slotWidth, clampedH);
        if ((Root.Position - targetPos).LengthSquared() > 0.25f) Root.Position = targetPos;
        if ((Root.Size - targetSize).LengthSquared() > 0.25f) Root.Size = targetSize;
    }

    public void Dispose() {
        if (GodotObject.IsInstanceValid(Root)) {
            Root.Hide();
            Root.QueueFree();
        }
    }
}
