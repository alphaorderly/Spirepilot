using System;
using System.IO;
using System.Text.RegularExpressions;
using Godot;

namespace SpirepilotBridge;

internal static class HudStyle {
    public static readonly Color Ink = new("#ede7df"), Muted = new("#a6abba"), Gold = new("#e8b25c"),
        Iron = new("#747a89"), Slate = new("#1e2028"), Warm = new("#382c1d"),
        Shadow = new("#14151a"), Bronze = new("#634a2b"),
        Danger = new("#ef8585"), Positive = new("#73d8a4"),
        Attack = new("#e6675e"), Skill = new("#63b6ed"), Power = new("#f0c15a"), Curse = new("#b784e0"),
        Block = new("#6fc2eb"), Star = new("#f4cf6a"),
        StsTeal = new("#182730e0"), StsTealDeep = new("#101b22ec"), StsBorder = new("#0a1014"),
        StsRim = new("#3c5b69"), StsCream = new("#fff6e2"), EnergyRim = new("#f2b650");
    private static FontFile? regular, bold;
    public static FontFile Regular => regular ??= Load("Regular");
    public static FontFile Bold => bold ??= Load("Bold");
    private static FontFile Load(string weight) {
        using var stream = typeof(HudStyle).Assembly.GetManifestResourceStream($"GyeonggiBatang-{weight}.otf")
            ?? throw new InvalidDataException("Missing embedded HUD font: " + weight);
        using var bytes = new MemoryStream();
        stream.CopyTo(bytes);
        return new FontFile { Data = bytes.ToArray(), Fallbacks = new() { ThemeDB.FallbackFont } };
    }
    public static StyleBoxFlat Box(Color fill, Color edge, int horizontal = 12, int vertical = 6) {
        var style = new StyleBoxFlat { BgColor = fill, BorderColor = edge, CornerDetail = 1 };
        style.SetBorderWidthAll(1);
        style.SetCornerRadiusAll(5);
        style.ContentMarginLeft = style.ContentMarginRight = horizontal;
        style.ContentMarginTop = style.ContentMarginBottom = vertical;
        return style;
    }
    public static StyleBoxFlat Chip(Color fill, Color edge, int horizontal = 5, int vertical = 2, int radius = 4, int border = 1) {
        var style = new StyleBoxFlat { BgColor = fill, BorderColor = edge, CornerDetail = 1 };
        style.SetBorderWidthAll(border);
        style.SetCornerRadiusAll(radius);
        style.ContentMarginLeft = style.ContentMarginRight = horizontal;
        style.ContentMarginTop = style.ContentMarginBottom = vertical;
        return style;
    }
    public static Color CardTypeColor(MegaCrit.Sts2.Core.Entities.Cards.CardType type) => type switch {
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Power => Power,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Attack => Attack,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Skill => Skill,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Curse or MegaCrit.Sts2.Core.Entities.Cards.CardType.Status => Curse,
        _ => Muted
    };
    public static int CardTypeGroupIndex(MegaCrit.Sts2.Core.Entities.Cards.CardType type) => type switch {
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Power => 0,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Attack => 1,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Skill => 2,
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Curse or MegaCrit.Sts2.Core.Entities.Cards.CardType.Status => 3,
        _ => 4
    };
    public static Color CardTypeGroupColor(int index) => index switch {
        0 => Power,
        1 => Attack,
        2 => Skill,
        3 => Curse,
        _ => Muted
    };
    public static string CardTypeGroupLabel(int index, bool ko) => index switch {
        0 => ko ? "파워" : "Power",
        1 => ko ? "공격" : "Attack",
        2 => ko ? "스킬" : "Skill",
        3 => ko ? "저주·상태" : "Curse / Status",
        _ => ko ? "기타" : "Other"
    };
    public static string CardTypeLabel(MegaCrit.Sts2.Core.Entities.Cards.CardType type, bool ko) => type switch {
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Power => ko ? "파워" : "Power",
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Attack => ko ? "공격" : "Attack",
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Skill => ko ? "스킬" : "Skill",
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Curse or MegaCrit.Sts2.Core.Entities.Cards.CardType.Status => ko ? "저주·상태" : "Curse / Status",
        MegaCrit.Sts2.Core.Entities.Cards.CardType.Quest => ko ? "퀘스트" : "Quest",
        _ => ko ? "기타" : "Other"
    };
    public static string RoleTag(string role, bool ko) => role switch {
        "opener" => ko ? "선행" : "OPEN",
        "core" => ko ? "핵심" : "CORE",
        "finisher" => ko ? "마무리" : "KILL",
        "defend" => ko ? "방어" : "BLOCK",
        "hold" => ko ? "보류" : "HOLD",
        _ => ko ? "선택" : "OPT"
    };
    public static void DisableMouseRecursive(Node node) {
        if (!GodotObject.IsInstanceValid(node)) return;
        if (node is Control c) c.MouseFilter = Control.MouseFilterEnum.Ignore;
        for (int i = 0; i < node.GetChildCount(); i++) DisableMouseRecursive(node.GetChild(i));
    }
    public static Color TierColor(string tier) => tier.Trim().ToUpperInvariant() switch {
        "S+" or "S" => Gold.Lightened(.12f),
        "A+" or "A" => Positive,
        "B+" or "B" => Skill,
        "C+" or "C" => Ink,
        "D" or "D-" => Muted,
        "F" => Danger,
        _ => Gold
    };
    public static Color DeltaColor(string value) {
        var s = value.Trim().TrimStart('(');
        if (s.StartsWith('+')) return Positive;
        if (s.StartsWith('-') || s.StartsWith('−')) return Danger;
        return Ink;
    }
    public static Theme Theme() {
        var t = new Theme { DefaultFont = Regular };
        t.SetStylebox("normal", "Button", HudSkins.ButtonNormal(10, 5));
        t.SetStylebox("disabled", "Button", HudSkins.ButtonDisabled(10, 5));
        t.SetStylebox("hover", "Button", HudSkins.ButtonHover(10, 5));
        t.SetStylebox("pressed", "Button", HudSkins.ButtonActive(10, 5));
        var focus = new StyleBoxEmpty();
        t.SetStylebox("focus", "Button", focus);
        t.SetColor("font_color", "Button", StsCream);
        t.SetColor("font_hover_color", "Button", Gold.Lightened(.18f));
        t.SetColor("font_pressed_color", "Button", Gold.Lightened(.20f));
        t.SetColor("font_disabled_color", "Button", Muted);
        t.SetColor("font_outline_color", "Button", StsBorder);
        t.SetConstant("outline_size", "Button", 2);
        t.SetColor("font_color", "Label", Ink);
        t.SetStylebox("panel", "PanelContainer", HudSkins.Panel(18, 14));
        var sep = new StyleBoxLine { Color = new Color(Gold.R, Gold.G, Gold.B, 0.26f), Thickness = 1 };
        t.SetStylebox("separator", "HSeparator", sep);
        var vsep = new StyleBoxLine { Color = new Color(StsRim.R, StsRim.G, StsRim.B, 0.35f), Thickness = 1, Vertical = true };
        t.SetStylebox("separator", "VSeparator", vsep);

        // Sleek weathered slate scrollbars (replaces default flat gray Godot bars)
        var scrollTrack = Chip(new Color("#0a121888"), Colors.Transparent, 2, 2, 4, 0);
        var grabber = Chip(new Color("#365361cc"), new Color("#557c8ecc"), 2, 2, 4, 1);
        var grabberHover = Chip(new Color("#4c7080ee"), Gold.Darkened(.1f), 2, 2, 4, 1);
        var grabberPress = Chip(new Color("#7b6236ee"), Gold, 2, 2, 4, 1);
        foreach (var barType in new[] { "VScrollBar", "HScrollBar" }) {
            t.SetStylebox("scroll", barType, scrollTrack);
            t.SetStylebox("scroll_focus", barType, scrollTrack);
            t.SetStylebox("grabber", barType, grabber);
            t.SetStylebox("grabber_highlight", barType, grabberHover);
            t.SetStylebox("grabber_pressed", barType, grabberPress);
        }
        return t;
    }
    public static Label Label(bool strong = false) {
        var label = new Label { MouseFilter = Control.MouseFilterEnum.Ignore };
        if (strong) label.AddThemeFontOverride("font", Bold);
        return label;
    }
    public static Label OutlinedLabel(bool strong = false, int outline = 3) {
        var label = Label(strong);
        label.AddThemeColorOverride("font_outline_color", new Color("#090d11"));
        label.AddThemeConstantOverride("outline_size", outline);
        return label;
    }
    public static RichTextLabel RichLabel(bool strong = false) {
        var rtl = new RichTextLabel {
            BbcodeEnabled = true,
            FitContent = true,
            ScrollActive = false,
            AutowrapMode = TextServer.AutowrapMode.WordSmart,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        rtl.AddThemeFontOverride("normal_font", strong ? Bold : Regular);
        rtl.AddThemeFontOverride("bold_font", Bold);
        rtl.AddThemeColorOverride("default_color", Ink);
        rtl.AddThemeColorOverride("font_outline_color", new Color("#090d11"));
        rtl.AddThemeConstantOverride("outline_size", 2);
        return rtl;
    }
    public static void SetRichText(RichTextLabel rtl, string bbcode) {
        if (rtl.Text != bbcode) rtl.Text = bbcode;
    }
    public static StyleBoxFlat StsCard(Color fill, Color border, int horizontal = 9, int vertical = 7, int radius = 7, int borderWidth = 2) {
        var style = new StyleBoxFlat { BgColor = fill, BorderColor = border, CornerDetail = 3 };
        style.SetBorderWidthAll(borderWidth);
        style.SetCornerRadiusAll(radius);
        style.ContentMarginLeft = style.ContentMarginRight = horizontal;
        style.ContentMarginTop = style.ContentMarginBottom = vertical;
        style.ShadowColor = new Color(0, 0, 0, 0.35f);
        style.ShadowSize = 4;
        style.ShadowOffset = new Vector2(0, 2);
        return style;
    }
    public static void SetText(Label label, string text) {
        if (label.Text != text) label.Text = text;
    }
    // Game descriptions use BBCode and inline resource paths for energy and star pips.
    private static readonly Regex markup = new(@"\[img(?:\s*=[^\]]*)?\](?<icon>[^\[]*)\[/img\]|\[(?<tag>[^\]\n]+)\]");
    public static string GameText(string value) => value.Contains('[') ? markup.Replace(value, m => {
        var icon = m.Groups["icon"].Value;
        var tag = m.Groups["tag"].Value;
        if (tag == "E" || icon.Contains("energy", StringComparison.OrdinalIgnoreCase)) return "[E]";
        if (tag == "STAR" || icon.Contains("star", StringComparison.OrdinalIgnoreCase)) return "[S]";
        return "";
    }) : value;

    // Converts STS2 BBCode tags ([gold], [blue], [red], [green], [img]...[/img]) into Godot RichTextLabel BBCode
    // preserving official inline energy/star textures and keyword highlights.
    public static string GameRichText(string value, int iconSize = 15) {
        if (string.IsNullOrEmpty(value)) return "";
        if (!value.Contains('[')) return value;
        string s = markup.Replace(value, m => {
            var icon = m.Groups["icon"].Value;
            if (icon.Length > 0) {
                string res = icon.Trim();
                if (res.StartsWith("res://", StringComparison.OrdinalIgnoreCase))
                    return $"[img={iconSize}x{iconSize}]{res}[/img]";
                if (res.Contains("star", StringComparison.OrdinalIgnoreCase))
                    return $"[img={iconSize}x{iconSize}]res://images/packed/sprite_fonts/star_icon.png[/img]";
                if (res.Contains("energy", StringComparison.OrdinalIgnoreCase))
                    return $"[img={iconSize}x{iconSize}]res://images/packed/sprite_fonts/colorless_energy_icon.png[/img]";
                return "";
            }
            var tag = m.Groups["tag"].Value.Trim();
            return tag.ToLowerInvariant() switch {
                "gold" or "yellow" => "[color=#f0c869]",
                "/gold" or "/yellow" => "[/color]",
                "blue" or "aqua" or "cyan" => "[color=#76c8f5]",
                "/blue" or "/aqua" or "/cyan" => "[/color]",
                "red" or "crimson" => "[color=#f27a72]",
                "/red" or "/crimson" => "[/color]",
                "green" => "[color=#73d8a4]",
                "/green" => "[/color]",
                "purple" or "violet" => "[color=#c596eb]",
                "/purple" or "/violet" => "[/color]",
                "orange" => "[color=#f2a65a]",
                "/orange" => "[/color]",
                "b" => "[b]",
                "/b" => "[/b]",
                "i" => "[i]",
                "/i" => "[/i]",
                "e" => $"[img={iconSize}x{iconSize}]res://images/packed/sprite_fonts/colorless_energy_icon.png[/img]",
                "star" => $"[img={iconSize}x{iconSize}]res://images/packed/sprite_fonts/star_icon.png[/img]",
                _ when tag.StartsWith("color=", StringComparison.OrdinalIgnoreCase) => $"[{tag}]",
                "/color" => "[/color]",
                _ => ""
            };
        });
        return s;
    }
}
