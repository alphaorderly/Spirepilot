using System;
using System.IO;
using System.Text.RegularExpressions;
using Godot;

namespace SpirepilotBridge;

internal static class HudStyle {
    public static readonly Color Ink = new("#ede7df"), Muted = new("#a6abba"), Gold = new("#e8b25c"),
        Iron = new("#747a89"), Slate = new("#1e2028"), Raised = new("#2c303a"), Warm = new("#382c1d"),
        Shadow = new("#14151a"), Bronze = new("#634a2b"), Skip = new("#d68e88"), SkipFill = new("#32252a"),
        Danger = new("#ef8585"), Positive = new("#73d8a4"),
        Attack = new("#e6675e"), Skill = new("#63b6ed"), Power = new("#f0c15a"), Curse = new("#b784e0"),
        Block = new("#6fc2eb"), Star = new("#f4cf6a"), Arrow = new("#8fd4a8"),
        PanelDark = new("#16232be6"), ChipBg = new("#1d2e38d8"),
        StsTeal = new("#182730e0"), StsTealDeep = new("#101b22ec"), StsBorder = new("#0a1014"),
        StsRim = new("#3c5b69"), EnergyCore = new("#c95a24"), EnergyRim = new("#f2b650");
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
        foreach (var (state, fill, edge) in new[] {
            ("normal", StsTealDeep, StsRim),
            ("disabled", StsTealDeep, StsBorder),
            ("hover", new Color("#213844ee"), Gold),
            ("pressed", Warm, Gold)
        })
            t.SetStylebox(state, "Button", StsCard(fill, edge, 10, 5, 5, 1));
        var focus = Box(Colors.Transparent, Gold);
        focus.DrawCenter = false;
        focus.SetBorderWidthAll(2);
        t.SetStylebox("focus", "Button", focus);
        t.SetColor("font_color", "Button", Ink);
        t.SetColor("font_disabled_color", "Button", Muted);
        t.SetColor("font_color", "Label", Ink);
        t.SetStylebox("panel", "PanelContainer", StsCard(StsTeal, StsBorder, 12, 9, 7, 2));
        var sep = new StyleBoxLine { Color = new Color(StsRim.R, StsRim.G, StsRim.B, 0.35f), Thickness = 1 };
        t.SetStylebox("separator", "HSeparator", sep);
        return t;
    }
    public static void Frame(PanelContainer panel, Func<bool> selected) {
        panel.Draw += () => {
            var size = panel.Size;
            if (size.X < 30 || size.Y < 22) return;
            bool warm = selected();
            var rim = warm ? Gold : Iron;
            float w = size.X, h = size.Y;
            var face = new Vector2[]{new(4,10),new(10,4),new(w-10,4),new(w-4,10),
                new(w-4,h-10),new(w-10,h-4),new(10,h-4),new(4,h-10)};
            var top = warm ? Warm : Raised;
            var bottom = warm ? new Color("#25211d") : Slate;
            panel.DrawPolygon(face,new[]{top,top,top,top,bottom,bottom,bottom,bottom});
            for (int i=0; i<face.Length; i++) panel.DrawLine(face[i],face[(i+1)%face.Length],rim.Darkened(.28f),1,true);
            panel.DrawLine(new Vector2(10,1),new Vector2(w-10,1),rim.Lightened(.22f),2,true);
            foreach (float x in new[] { 8f, w - 8 })
                foreach (float y in new[] { 8f, h - 8 }) {
                    panel.DrawCircle(new Vector2(x,y),2,Shadow);
                    panel.DrawCircle(new Vector2(x,y-0.5f),1.2f,rim);
                }
        };
    }
    public static void Ribbon(PanelContainer plate, Func<bool> selected) {
        plate.AddThemeStyleboxOverride("panel", new StyleBoxEmpty {
            ContentMarginLeft = 18, ContentMarginRight = 9, ContentMarginTop = 3, ContentMarginBottom = 4 });
        plate.Draw += () => {
            float w = plate.Size.X, h = plate.Size.Y;
            var pts = new Vector2[]{new(0,1),new(w-5,1),new(w-1,5),new(w-1,h-1),new(13,h-1)};
            var rim = selected() ? Gold : Iron;
            plate.DrawColoredPolygon(pts,selected() ? Bronze : Raised);
            plate.DrawPolyline(new[]{pts[0],pts[1],pts[2],pts[3],pts[4],pts[0]},rim,1,true);
            plate.DrawLine(new Vector2(4,3),new Vector2(w-6,3),rim.Lightened(.12f),1,true);
        };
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
