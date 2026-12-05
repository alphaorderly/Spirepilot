using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;

namespace SpirepilotBridge;

// Top-right tactical enemy intel card during combat:
// - Hidden by default so the battlefield and right column stay completely unobstructed.
// - Appears ONLY while hovering an enemy on the battlefield, displaying:
//   * High-visibility current turn intent hero bar (large official STS2 intent icons + bold numbers + optional killable badge)
//   * Exact buff/debuff/status/heal/summon breakdowns & active powers
//   * STS2-styled icon-first cycle timeline (or probabilistic next-turn rows) using official STS2 arrows & glyphs
// - Entirely MouseFilter.Ignore so it never steals cursor focus, causes hover flicker, or disturbs Discard/End Turn layout.
internal sealed class EnemyIntelPanel : IDisposable {
    private sealed class IntentGlyphChip {
        public readonly HBoxContainer Row = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 24);
        public readonly Label Value = HudStyle.OutlinedLabel(true, 3);

        public IntentGlyphChip(int iconSize) {
            Row.AddThemeConstantOverride("separation", 3);
            Row.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Icon.CustomMinimumSize = new Vector2(iconSize, iconSize);
            Row.AddChild(Icon);
            Value.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Row.AddChild(Value);
        }

        public void SetScale(int iconSize, int textSize) {
            var target = new Vector2(iconSize, iconSize);
            if (Icon.CustomMinimumSize != target) Icon.CustomMinimumSize = target;
            Value.AddThemeFontSizeOverride("font_size", textSize);
        }
    }

    private sealed class EffectRow {
        public readonly PanelContainer Box = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly ColorRect AccentBar = new() { CustomMinimumSize = new Vector2(3, 0), SizeFlagsVertical = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 20);
        public readonly Label Name = HudStyle.OutlinedLabel(true, 2);
        public readonly Label Target = HudStyle.OutlinedLabel(false, 2);
        public readonly RichTextLabel Desc = HudStyle.RichLabel();

        public EffectRow() {
            var outer = new HBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
            outer.AddThemeConstantOverride("separation", 6);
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
            Target.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0d171ee8"), HudStyle.StsRim.Darkened(.15f), 5, 1, 4, 1));
            Target.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.14f));
            head.AddChild(Target);
            col.AddChild(head);

            Desc.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Desc.AddThemeColorOverride("default_color", HudStyle.Ink.Darkened(.06f));
            Desc.AddThemeConstantOverride("line_separation", 1);
            col.AddChild(Desc);
        }
    }

    private sealed class PowerChip {
        public readonly PanelContainer Box = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect Icon = HudIcons.MakeIcon(null, 18);
        public readonly Label Label = HudStyle.OutlinedLabel(true, 2);

        public PowerChip() {
            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 4);
            row.AddChild(Icon);
            Label.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            row.AddChild(Label);
            Box.AddChild(row);
        }
    }

    private sealed class CycleStepTile {
        public readonly PanelContainer Box = new() {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            SizeFlagsVertical = Control.SizeFlags.ShrinkCenter
        };
        public readonly HBoxContainer GlyphsBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<IntentGlyphChip> Glyphs = new();

        public CycleStepTile() {
            GlyphsBox.AddThemeConstantOverride("separation", 6);
            GlyphsBox.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Box.AddChild(GlyphsBox);
        }
    }

    private sealed class NextMoveRow {
        public readonly HBoxContainer Row = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly TextureRect LeadArrow = HudIcons.MakeIcon(null, 16);
        public readonly Label ProbTag = HudStyle.OutlinedLabel(true, 2);
        public readonly PanelContainer Tile = new() { MouseFilter = Control.MouseFilterEnum.Ignore, SizeFlagsVertical = Control.SizeFlags.ShrinkCenter };
        public readonly HBoxContainer IconsBox = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly List<IntentGlyphChip> Glyphs = new();
        public readonly Label DetailText = HudStyle.OutlinedLabel(true, 2);

        public NextMoveRow() {
            Row.AddThemeConstantOverride("separation", 6);

            LeadArrow.Visible = false;
            Row.AddChild(LeadArrow);

            ProbTag.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            ProbTag.AddThemeStyleboxOverride("normal", HudStyle.Chip(new Color("#0e1820eb"), HudStyle.StsRim.Darkened(.1f), 6, 2, 5, 1));
            Row.AddChild(ProbTag);

            IconsBox.AddThemeConstantOverride("separation", 6);
            IconsBox.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            Tile.AddChild(IconsBox);
            Row.AddChild(Tile);

            DetailText.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            DetailText.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
            DetailText.ClipText = true;
            DetailText.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
            Row.AddChild(DetailText);
        }
    }

    // Nearly opaque card shells so game version/mod watermarks behind the top-right slot do not reduce contrast.
    private static readonly StyleBoxFlat CardNormal = HudStyle.StsCard(new Color("#0d1820fa"), HudStyle.Gold.Darkened(.08f), 12, 10, 9, 2);
    private static readonly StyleBoxFlat CardDanger = HudStyle.StsCard(new Color("#1f1216fa"), HudStyle.Danger.Lightened(.08f), 12, 10, 9, 2);

    // Current-turn hero intent sub-panel palettes.
    private static readonly StyleBoxFlat HeroAttack = HudStyle.Chip(new Color("#241419f0"), new Color("#9e4246"), 10, 7, 7, 1);
    private static readonly StyleBoxFlat HeroDebuff = HudStyle.Chip(new Color("#1e1526f0"), new Color("#8557a8"), 10, 7, 7, 1);
    private static readonly StyleBoxFlat HeroDefend = HudStyle.Chip(new Color("#112330f0"), new Color("#4888b3"), 10, 7, 7, 1);
    private static readonly StyleBoxFlat HeroBuff = HudStyle.Chip(new Color("#102522f0"), new Color("#418a6d"), 10, 7, 7, 1);
    private static readonly StyleBoxFlat HeroNeutral = HudStyle.Chip(new Color("#15242ef0"), HudStyle.StsRim, 10, 7, 7, 1);

    // Cycle & next-move step tiles (visual hierarchy replaces verbose "다음 턴 (확정)" / "[100%]" labels).
    private static readonly StyleBoxFlat TileCurrent = HudStyle.Chip(new Color("#122029d8"), HudStyle.StsRim.Darkened(.18f), 7, 4, 6, 1);
    private static readonly StyleBoxFlat TileNext = HudStyle.Chip(new Color("#1b2c36fa"), HudStyle.Gold, 9, 5, 7, 2);
    private static readonly StyleBoxFlat TileNextDanger = HudStyle.Chip(new Color("#2c161bfa"), HudStyle.Danger.Lightened(.1f), 9, 5, 7, 2);
    private static readonly StyleBoxFlat TileFuture = HudStyle.Chip(new Color("#12212be6"), HudStyle.StsRim, 7, 4, 6, 1);

    private static readonly StyleBoxFlat EffectBgBuff = HudStyle.Chip(new Color("#112624e8"), new Color("#3c7d63"), 7, 5, 6, 1);
    private static readonly StyleBoxFlat EffectBgDebuff = HudStyle.Chip(new Color("#261519e8"), new Color("#8c3e44"), 7, 5, 6, 1);
    private static readonly StyleBoxFlat EffectBgCard = HudStyle.Chip(new Color("#211729e8"), new Color("#7a549c"), 7, 5, 6, 1);
    private static readonly StyleBoxFlat EffectBgBlock = HudStyle.Chip(new Color("#122430e8"), new Color("#437ca3"), 7, 5, 6, 1);
    private static readonly StyleBoxFlat EffectBgNeutral = HudStyle.Chip(new Color("#18252de8"), HudStyle.StsRim, 7, 5, 6, 1);

    private static readonly StyleBoxFlat PowerBuff = HudStyle.Chip(new Color("#102422ee"), HudStyle.Positive.Darkened(.1f), 6, 3, 5, 1);
    private static readonly StyleBoxFlat PowerDebuff = HudStyle.Chip(new Color("#241418ee"), HudStyle.Danger.Darkened(.08f), 6, 3, 5, 1);
    private static readonly StyleBoxFlat PowerNeutral = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsRim, 6, 3, 5, 1);

    private static readonly StyleBoxFlat KillChipStyle = HudStyle.Chip(new Color("#3b2914f0"), HudStyle.Gold, 6, 2, 5, 1);
    private static readonly StyleBoxFlat KeycapStyle = HudStyle.Chip(new Color("#15232ce8"), HudStyle.StsRim, 5, 1, 4, 1);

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
    private readonly PanelContainer killChip = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect killIcon = HudIcons.MakeIcon(HudIcons.LethalEmblem, 15);
    private readonly Label killTag = HudStyle.OutlinedLabel(true, 2);

    private readonly PanelContainer currentIntentBox = new() {
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    private readonly HBoxContainer currentIntentRow = new() {
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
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

    private readonly HFlowContainer cycleStrip = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<CycleStepTile> cycleTiles = new();
    private readonly List<TextureRect> cycleArrows = new();
    private readonly HFlowContainer cycleNextEffectsRow = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<PowerChip> cycleNextEffectChips = new();

    private readonly VBoxContainer nextRowsBox = new() { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<NextMoveRow> nextRows = new();

    private readonly Label expandedLabel = HudStyle.OutlinedLabel(false, 2);
    private readonly HBoxContainer altHintRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label altKeyCap = HudStyle.OutlinedLabel(true, 2);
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

    private int HeroFontSize => Math.Clamp(fontSize + 7, 20, 30);
    private int TitleFontSize => Math.Clamp(fontSize + 3, 16, 26);
    private int BodyFontSize => Math.Clamp(fontSize + 1, 14, 24);
    private int SubFontSize => Math.Clamp(fontSize - 1, 12, 20);

    public EnemyIntelPanel(Control parent) {
        Root.AddThemeStyleboxOverride("panel", CardNormal);
        parent.AddChild(Root);

        content.AddThemeConstantOverride("separation", 7);
        Root.AddChild(content);

        // Current turn hero intent bar: large official STS2 icons + prominent bold numbers + intent type + optional Killable chip
        currentIntentBox.AddThemeStyleboxOverride("panel", HeroNeutral);
        currentIntentRow.AddThemeConstantOverride("separation", 8);
        currentGlyphBox.AddThemeConstantOverride("separation", 8);
        currentIntentRow.AddChild(currentGlyphBox);

        currentKindLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        currentKindLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        currentKindLabel.ClipText = true;
        currentKindLabel.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        currentKindLabel.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.14f));
        currentIntentRow.AddChild(currentKindLabel);

        killChip.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        killChip.AddThemeStyleboxOverride("panel", KillChipStyle);
        var killRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        killRow.AddThemeConstantOverride("separation", 4);
        killRow.AddChild(killIcon);
        killTag.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        killTag.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.24f));
        killRow.AddChild(killTag);
        killChip.AddChild(killRow);
        currentIntentRow.AddChild(killChip);

        currentIntentBox.AddChild(currentIntentRow);
        content.AddChild(currentIntentBox);

        // Exact Buff / Debuff / Status / Heal / Summon effects of current intent
        effectsBox.AddThemeConstantOverride("separation", 5);
        content.AddChild(effectsBox);

        // Enemy's active powers (icon + name + stack)
        powersRow.AddThemeConstantOverride("h_separation", 5);
        powersRow.AddThemeConstantOverride("v_separation", 5);
        content.AddChild(powersRow);

        // Pattern forecast section (STS2 icon timeline for cycles, or compact rows for branches)
        var goldSep = new StyleBoxLine { Color = new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.32f), Thickness = 1 };
        nextSep.AddThemeStyleboxOverride("separator", goldSep);
        content.AddChild(nextSep);

        nextBox.AddThemeConstantOverride("separation", 6);
        nextHeading.AddThemeColorOverride("font_color", HudStyle.Muted.Lightened(.12f));
        nextBox.AddChild(nextHeading);

        cycleStrip.AddThemeConstantOverride("h_separation", 5);
        cycleStrip.AddThemeConstantOverride("v_separation", 6);
        nextBox.AddChild(cycleStrip);

        cycleNextEffectsRow.AddThemeConstantOverride("h_separation", 5);
        cycleNextEffectsRow.AddThemeConstantOverride("v_separation", 4);
        nextBox.AddChild(cycleNextEffectsRow);

        nextRowsBox.AddThemeConstantOverride("separation", 5);
        nextBox.AddChild(nextRowsBox);

        expandedLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        expandedLabel.AddThemeColorOverride("font_color", HudStyle.Ink.Darkened(.1f));
        nextBox.AddChild(expandedLabel);

        altHintRow.AddThemeConstantOverride("separation", 5);
        altKeyCap.AddThemeStyleboxOverride("normal", KeycapStyle);
        altKeyCap.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.14f));
        altKeyCap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        HudStyle.SetText(altKeyCap, "Alt");
        altHintRow.AddChild(altKeyCap);

        altHintLabel.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        altHintLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
        altHintRow.AddChild(altHintLabel);
        nextBox.AddChild(altHintRow);
        content.AddChild(nextBox);

        SetFontSize(fontSize);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        ApplyFontSizes();
        if (Root.Visible) RefreshCard();
    }

    private void ApplyFontSizes() {
        int hero = HeroFontSize;
        int title = TitleFontSize;
        int body = BodyFontSize;
        int sub = SubFontSize;
        int hint = Math.Max(11, sub - 1);

        killTag.AddThemeFontSizeOverride("font_size", sub);
        currentKindLabel.AddThemeFontSizeOverride("font_size", body);
        nextHeading.AddThemeFontSizeOverride("font_size", sub);
        expandedLabel.AddThemeFontSizeOverride("font_size", sub);
        altKeyCap.AddThemeFontSizeOverride("font_size", hint);
        altHintLabel.AddThemeFontSizeOverride("font_size", hint);

        foreach (var g in currentGlyphs) g.SetScale(28, hero);
        foreach (var e in effectRows) {
            e.Name.AddThemeFontSizeOverride("font_size", body);
            e.Target.AddThemeFontSizeOverride("font_size", sub);
            e.Desc.AddThemeFontSizeOverride("normal_font_size", sub);
            e.Desc.AddThemeFontSizeOverride("bold_font_size", sub);
        }
        foreach (var pc in powerChips) pc.Label.AddThemeFontSizeOverride("font_size", sub);
        foreach (var cc in cycleNextEffectChips) cc.Label.AddThemeFontSizeOverride("font_size", body);
        foreach (var nr in nextRows) {
            nr.ProbTag.AddThemeFontSizeOverride("font_size", sub);
            nr.DetailText.AddThemeFontSizeOverride("font_size", body);
            foreach (var g in nr.Glyphs) g.SetScale(22, title);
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

        int hero = HeroFontSize;
        int title = TitleFontSize;
        int body = BodyFontSize;
        int sub = SubFontSize;

        bool killable = latestKillable?.Contains(snap.EnemyId) == true;
        bool highDanger = (snap.NextGuaranteedAttack && snap.NextMaxDamage >= 16) || snap.NextHeavyDebuff;
        int nextStyle = highDanger ? 1 : 0;
        if (appliedStyle != nextStyle) {
            appliedStyle = nextStyle;
            Root.AddThemeStyleboxOverride("panel", nextStyle == 1 ? CardDanger : CardNormal);
        }

        killChip.Visible = killable;
        if (killable) {
            killIcon.Visible = HudIcons.SetTexture(killIcon, HudIcons.LethalEmblem);
            HudStyle.SetText(killTag, ko ? "처치 가능" : "KILL");
        }

        // 1) Current turn hero intent row
        var intents = snap.CurrentIntents ?? Array.Empty<EnemyIntentGlyph>();
        SyncGlyphList(currentGlyphBox, currentGlyphs, intents, iconSize: 28, hero);

        var kindLabels = intents.Select(g => {
            var (k, e) = MonsterPatternReader.IntentLabel(g.Type, g.CardCount);
            return ko ? k : e;
        }).Distinct().ToArray();
        string kindText = kindLabels.Length > 0 ? string.Join(" · ", kindLabels) : (ko ? snap.CurrentMoveKo : snap.CurrentMoveEn);
        // Append total damage in parentheses for multi-hit attacks (e.g. "공격 (=18)").
        var multiAtk = intents.FirstOrDefault(g => g.Type == IntentType.Attack && g.Damage is > 0 && g.Hits > 1);
        if (multiAtk is { Damage: int mDmg })
            kindText = $"{kindText} (={mDmg * multiAtk.Hits})";
        HudStyle.SetText(currentKindLabel, kindText);

        bool hasAttack = intents.Any(g => g.Type is IntentType.Attack or IntentType.DeathBlow);
        bool hasDebuff = intents.Any(g => g.Type is IntentType.Debuff or IntentType.DebuffStrong or IntentType.CardDebuff or IntentType.StatusCard);
        bool hasDefend = intents.Any(g => g.Type == IntentType.Defend);
        bool hasBuff = intents.Any(g => g.Type is IntentType.Buff or IntentType.Heal);

        currentIntentBox.AddThemeStyleboxOverride("panel",
            hasAttack ? HeroAttack : hasDebuff ? HeroDebuff : hasDefend ? HeroDefend : hasBuff ? HeroBuff : HeroNeutral);
        currentKindLabel.AddThemeColorOverride("font_color",
            hasAttack ? HudStyle.Danger.Lightened(.22f)
            : hasDebuff ? HudStyle.Curse.Lightened(.18f)
            : hasDefend ? HudStyle.Block.Lightened(.2f)
            : hasBuff ? HudStyle.Positive.Lightened(.16f)
            : HudStyle.Gold.Lightened(.14f));

        // 2) Exact Buff/Debuff/Status/Heal/Summon effects of current intent
        // Skip trivial self-block row when the hero Defend glyph already displays the exact block number.
        var allEffects = snap.CurrentEffects ?? Array.Empty<EnemyMoveEffect>();
        var effects = allEffects.Where(eff => !(eff.Kind == "block"
            && eff.TargetEn == "Self"
            && intents.Any(g => g.Type == IntentType.Defend && g.Amount == eff.Amount))).ToArray();

        effectsBox.Visible = effects.Length > 0;
        while (effectRows.Count < effects.Length) {
            var er = new EffectRow();
            er.Name.AddThemeFontSizeOverride("font_size", body);
            er.Target.AddThemeFontSizeOverride("font_size", sub);
            er.Desc.AddThemeFontSizeOverride("normal_font_size", sub);
            er.Desc.AddThemeFontSizeOverride("bold_font_size", sub);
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
            er.Icon.Visible = HudIcons.SetTexture(er.Icon, eff.Icon);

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
                HudStyle.SetRichText(er.Desc, HudStyle.GameRichText(eff.DescriptionRich, Math.Max(13, sub)));
        }

        // 3) Currently active powers on the enemy
        var powers = snap.ActivePowers ?? Array.Empty<EnemyActivePower>();
        powersRow.Visible = powers.Length > 0;
        int shownPowers = Math.Min(powers.Length, 8);
        while (powerChips.Count < shownPowers) {
            var pc = new PowerChip();
            pc.Label.AddThemeFontSizeOverride("font_size", sub);
            powersRow.AddChild(pc.Box);
            powerChips.Add(pc);
        }
        for (int i = 0; i < powerChips.Count; i++) {
            var pc = powerChips[i];
            pc.Box.Visible = i < shownPowers;
            if (!pc.Box.Visible) continue;
            var p = powers[i];
            pc.Icon.Visible = HudIcons.SetTexture(pc.Icon, p.Icon);
            pc.Box.AddThemeStyleboxOverride("panel",
                p.Type == PowerType.Debuff ? PowerDebuff : p.Type == PowerType.Buff ? PowerBuff : PowerNeutral);
            string pText = p.Amount != 0 ? $"{p.Title} {p.Amount}" : p.Title;
            HudStyle.SetText(pc.Label, pText);
            pc.Label.AddThemeColorOverride("font_color",
                p.Type == PowerType.Debuff ? HudStyle.Danger.Lightened(.2f)
                : p.Type == PowerType.Buff ? HudStyle.Positive.Lightened(.14f)
                : HudStyle.Ink);
        }

        // 4) Pattern forecast:
        //    - Deterministic cycle: icon-first STS2 tile strip connected with STS2 arrow textures (no redundant "다음 턴 (확정)" / "[100%]")
        //    - Probabilistic / conditional / non-cycle: compact next-move rows with large STS2 icons & color-coded details
        var nextMoves = snap.Next ?? Array.Empty<EnemyMoveSummary>();
        var exp = ko ? snap.ExpandedLinesKo : snap.ExpandedLinesEn;
        var cycleSteps = snap.Cycle is { Deterministic: true, StepDetails: { Length: > 0 } sd } ? sd : null;
        bool hasPattern = cycleSteps != null || nextMoves.Length > 0;

        nextSep.Visible = hasPattern;
        nextBox.Visible = hasPattern;
        if (hasPattern) {
            if (cycleSteps != null) {
                nextHeading.Visible = false;
                nextRowsBox.Visible = false;
                RenderCycleStrip(cycleSteps, highDanger, ko, title, body);
            } else {
                cycleStrip.Visible = false;
                cycleNextEffectsRow.Visible = false;
                RenderBranchNextMoves(nextMoves, snap.HistoryGap, highDanger, ko, title, body, sub);
            }

            expandedLabel.Visible = altHeld && exp.Length > 0;
            if (expandedLabel.Visible)
                HudStyle.SetText(expandedLabel, string.Join("\n", exp));

            altHintRow.Visible = !altHeld && exp.Length > 0;
            if (altHintRow.Visible)
                HudStyle.SetText(altHintLabel, ko ? "전체 패턴" : "Full pattern");
        }
    }

    private void RenderCycleStrip(EnemyCycleStep[] steps, bool highDanger, bool ko, int titleSize, int bodySize) {
        cycleStrip.Visible = true;
        // For a 1-step cycle (enemy repeats the same move every turn), display [Current] -> [Next (repeat)].
        int tileCount = steps.Length == 1 ? 2 : steps.Length;
        EnsureCyclePool(tileCount);

        var arrowTex = HudIcons.PatternArrow;
        for (int i = 0; i < cycleTiles.Count; i++) {
            var tile = cycleTiles[i];
            bool visible = i < tileCount;
            tile.Box.Visible = visible;
            if (i > 0) {
                var arrow = cycleArrows[i - 1];
                arrow.Visible = visible;
                if (visible) {
                    HudIcons.SetTexture(arrow, arrowTex);
                    arrow.SelfModulate = i == 1 ? HudStyle.Gold.Lightened(.14f) : new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.72f);
                }
            }
            if (!visible) continue;

            var step = steps[i % steps.Length];
            bool isCurrent = i == 0;
            bool isNext = i == 1;

            int iconPx = isNext ? 25 : isCurrent ? 20 : 21;
            int numPx = isNext ? titleSize + 1 : isCurrent ? bodySize : titleSize - 1;
            tile.Box.AddThemeStyleboxOverride("panel",
                isNext ? (highDanger ? TileNextDanger : TileNext) : isCurrent ? TileCurrent : TileFuture);
            tile.Box.Modulate = isCurrent ? new Color(1f, 1f, 1f, 0.72f) : isNext ? Colors.White : new Color(1f, 1f, 1f, 0.9f);

            var stepGlyphs = step.Intents.Length > 0
                ? step.Intents
                : new[] { new EnemyIntentGlyph(IntentType.Unknown, HudIcons.Intent(IntentType.Unknown), null, 1, null) };
            SyncGlyphList(tile.GlyphsBox, tile.Glyphs, stepGlyphs, iconPx, numPx);
        }

        // Surface concrete non-block effect chips for the upcoming (next) turn when an icon alone doesn't name the buff/debuff/card.
        var nextStep = steps[steps.Length > 1 ? 1 : 0];
        var nextHighlights = nextStep.Effects
            .Where(e => !(e.Kind == "block" && nextStep.Intents.Any(g => g.Type == IntentType.Defend && g.Amount == e.Amount)))
            .Where(e => !(e.Kind == "heal" && nextStep.Intents.Any(g => g.Type == IntentType.Heal && g.Amount == e.Amount)))
            .Take(3)
            .ToArray();

        cycleNextEffectsRow.Visible = nextHighlights.Length > 0;
        while (cycleNextEffectChips.Count < nextHighlights.Length) {
            var chip = new PowerChip();
            chip.Label.AddThemeFontSizeOverride("font_size", bodySize);
            cycleNextEffectsRow.AddChild(chip.Box);
            cycleNextEffectChips.Add(chip);
        }
        for (int i = 0; i < cycleNextEffectChips.Count; i++) {
            var chip = cycleNextEffectChips[i];
            chip.Box.Visible = i < nextHighlights.Length;
            if (!chip.Box.Visible) continue;
            var eff = nextHighlights[i];
            var (bg, _, nameColor) = EffectPalette(eff.Kind);
            chip.Box.AddThemeStyleboxOverride("panel", bg);
            chip.Icon.Visible = HudIcons.SetTexture(chip.Icon, eff.Icon);
            string baseName = ko ? eff.NameKo : eff.NameEn;
            string amtStr = eff.Amount is int amt && amt != 0
                ? (eff.Kind == "card" ? $" ×{amt}" : eff.Kind is "block" or "heal" ? $" +{amt}" : $" {amt}")
                : "";
            HudStyle.SetText(chip.Label, baseName + amtStr);
            chip.Label.AddThemeColorOverride("font_color", nameColor);
            chip.Label.AddThemeFontSizeOverride("font_size", bodySize);
        }
    }

    private void EnsureCyclePool(int tileCount) {
        while (cycleTiles.Count < tileCount) {
            if (cycleTiles.Count > 0) {
                var arrow = HudIcons.MakeIcon(HudIcons.PatternArrow, 15);
                arrow.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
                cycleStrip.AddChild(arrow);
                cycleArrows.Add(arrow);
            }
            var tile = new CycleStepTile();
            cycleStrip.AddChild(tile.Box);
            cycleTiles.Add(tile);
        }
    }

    private void RenderBranchNextMoves(
        EnemyMoveSummary[] nextMoves, bool historyGap, bool highDanger, bool ko, int titleSize, int bodySize, int subSize) {
        nextRowsBox.Visible = true;
        nextHeading.Visible = historyGap;
        if (historyGap) HudStyle.SetText(nextHeading, ko ? "다음 후보" : "Next candidates");

        int shownNext = Math.Min(nextMoves.Length, 3);
        while (nextRows.Count < shownNext) {
            var nr = new NextMoveRow();
            nr.ProbTag.AddThemeFontSizeOverride("font_size", subSize);
            nr.DetailText.AddThemeFontSizeOverride("font_size", bodySize);
            nextRowsBox.AddChild(nr.Row);
            nextRows.Add(nr);
        }

        bool singleDeterministic = shownNext == 1 && !historyGap && nextMoves[0].ConditionEn == null && (nextMoves[0].Prob == null || nextMoves[0].Prob >= 100);
        var arrowTex = HudIcons.PatternArrow;

        for (int i = 0; i < nextRows.Count; i++) {
            var nr = nextRows[i];
            nr.Row.Visible = i < shownNext;
            if (!nr.Row.Visible) continue;

            var nm = nextMoves[i];
            if (singleDeterministic) {
                nr.LeadArrow.Visible = HudIcons.SetTexture(nr.LeadArrow, arrowTex);
                nr.LeadArrow.SelfModulate = HudStyle.Gold.Lightened(.14f);
                nr.ProbTag.Visible = false;
                nr.Tile.AddThemeStyleboxOverride("panel", highDanger ? TileNextDanger : TileNext);
            } else {
                nr.LeadArrow.Visible = false;
                nr.ProbTag.Visible = true;
                string tag = nm.ConditionEn != null
                    ? (ko ? nm.ConditionKo! : nm.ConditionEn!)
                    : nm.Prob is int prob ? $"{prob}%" : "?";
                HudStyle.SetText(nr.ProbTag, tag);
                nr.ProbTag.AddThemeColorOverride("font_color", nm.Prob >= 60 ? HudStyle.Gold.Lightened(.16f) : HudStyle.Ink.Darkened(.12f));
                nr.Tile.AddThemeStyleboxOverride("panel", nm.Prob >= 60 ? TileNext : TileFuture);
            }

            var nGlyphs = nm.Intents ?? Array.Empty<EnemyIntentGlyph>();
            SyncGlyphList(nr.IconsBox, nr.Glyphs, nGlyphs, iconSize: singleDeterministic ? 24 : 22, singleDeterministic ? titleSize + 1 : titleSize);

            var nmEffects = nm.Effects ?? Array.Empty<EnemyMoveEffect>();
            var filteredEffects = nmEffects
                .Where(e => !(e.Kind == "block" && nGlyphs.Any(g => g.Type == IntentType.Defend && g.Amount == e.Amount)))
                .Where(e => !(e.Kind == "heal" && nGlyphs.Any(g => g.Type == IntentType.Heal && g.Amount == e.Amount)))
                .ToArray();

            string detailStr;
            Color detailColor = HudStyle.Ink.Darkened(.08f);
            if (filteredEffects.Length > 0) {
                detailStr = string.Join(", ", filteredEffects.Take(2).Select(e => {
                    string name = ko ? e.NameKo : e.NameEn;
                    return e.Amount is int amt && amt != 0
                        ? (e.Kind == "card" ? $"{name}×{amt}" : $"{name} {amt}")
                        : name;
                }));
                detailColor = EffectPalette(filteredEffects[0].Kind).NameColor;
            } else {
                var extraLabels = nGlyphs
                    .Where(g => g.Type is not IntentType.Attack and not IntentType.Defend and not IntentType.Heal)
                    .Select(g => ko ? MonsterPatternReader.IntentLabel(g.Type, g.CardCount).Ko : MonsterPatternReader.IntentLabel(g.Type, g.CardCount).En)
                    .Distinct()
                    .ToArray();
                detailStr = string.Join(" · ", extraLabels);
                if (nGlyphs.Any(g => g.Type is IntentType.Debuff or IntentType.DebuffStrong or IntentType.CardDebuff or IntentType.StatusCard))
                    detailColor = HudStyle.Curse.Lightened(.18f);
                else if (nGlyphs.Any(g => g.Type == IntentType.Buff))
                    detailColor = HudStyle.Positive.Lightened(.16f);
            }

            string rule = ko ? (nm.RuleKo ?? "") : (nm.RuleEn ?? "");
            if (rule.Length > 0) detailStr = detailStr.Length > 0 ? $"{detailStr} ({rule})" : $"({rule})";
            nr.DetailText.Visible = detailStr.Length > 0;
            if (nr.DetailText.Visible) {
                HudStyle.SetText(nr.DetailText, detailStr);
                nr.DetailText.AddThemeColorOverride("font_color", detailColor);
            }
        }
    }

    private static void SyncGlyphList(HBoxContainer host, List<IntentGlyphChip> pool, EnemyIntentGlyph[] glyphs, int iconSize, int textSize) {
        while (pool.Count < glyphs.Length) {
            var chip = new IntentGlyphChip(iconSize);
            chip.SetScale(iconSize, textSize);
            host.AddChild(chip.Row);
            pool.Add(chip);
        }
        for (int i = 0; i < pool.Count; i++) {
            var chip = pool[i];
            chip.Row.Visible = i < glyphs.Length;
            if (!chip.Row.Visible) continue;
            chip.SetScale(iconSize, textSize);
            var g = glyphs[i];
            chip.Icon.Visible = HudIcons.SetTexture(chip.Icon, g.Icon);
            if (g.Damage is int dmg) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, g.Hits > 1 ? $"{dmg}×{g.Hits}" : dmg.ToString());
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Danger.Lightened(.24f));
            } else if (g.Type == IntentType.Defend && g.Amount is int blk && blk > 0) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, blk.ToString());
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Block.Lightened(.22f));
            } else if (g.Type == IntentType.Heal && g.Amount is int heal && heal > 0) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, $"+{heal}");
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Positive.Lightened(.18f));
            } else if (g.CardCount is int cc && cc > 0) {
                chip.Value.Visible = true;
                HudStyle.SetText(chip.Value, $"×{cc}");
                chip.Value.AddThemeColorOverride("font_color", HudStyle.Curse.Lightened(.2f));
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
        slotWidth = Math.Max(220f, width);
        slotMaxHeight = Math.Max(140f, maxTotalHeight);
        hasSlot = true;
        ApplyBounds();
    }

    private void ApplyBounds() {
        if (!Root.Visible) return;
        float innerW = Math.Max(180f, slotWidth - 24f);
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
