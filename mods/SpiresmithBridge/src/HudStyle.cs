using System;
using System.IO;
using System.Text.RegularExpressions;
using Godot;

namespace SpiresmithBridge;

internal static class HudStyle {
    public static readonly Color Ink = new("#ede7df"), Muted = new("#a6abba"), Gold = new("#e8b25c"),
        Iron = new("#747a89"), Slate = new("#1e2028"), Raised = new("#2c303a"), Warm = new("#382c1d"),
        Shadow = new("#14151a"), Bronze = new("#634a2b"), Skip = new("#d68e88"), SkipFill = new("#32252a"),
        Danger = new("#ef8585"), Positive = new("#73d8a4");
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
    public static Theme Theme() {
        var t = new Theme { DefaultFont = Regular };
        foreach (var (state, fill, edge) in new[] { ("normal", Slate, Iron), ("disabled", Slate, Iron),
                 ("hover", Raised, Gold), ("pressed", Warm, Gold) })
            t.SetStylebox(state, "Button", Box(fill, edge));
        var focus = Box(Colors.Transparent, Gold);
        focus.DrawCenter = false;
        focus.SetBorderWidthAll(2);
        t.SetStylebox("focus", "Button", focus);
        t.SetColor("font_color", "Button", Ink);
        t.SetColor("font_disabled_color", "Button", Muted);
        t.SetColor("font_color", "Label", Ink);
        t.SetStylebox("panel", "PanelContainer", Box(Slate, Iron, 15, 11));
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
    public static void SetText(Label label, string text) {
        if (label.Text != text) label.Text = text;
    }
    // Game descriptions use BBCode and inline resource paths for energy and star pips.
    private static readonly Regex markup = new(@"\[img\](?<icon>[^\[]*)\[/img\]|\[(?<tag>[^\]\n]+)\]");
    public static string GameText(string value) => value.Contains('[') ? markup.Replace(value, m => {
        var icon = m.Groups["icon"].Value;
        var tag = m.Groups["tag"].Value;
        if (tag == "E" || icon.Contains("energy", StringComparison.OrdinalIgnoreCase)) return "⚡";
        if (tag == "STAR" || icon.Contains("star", StringComparison.OrdinalIgnoreCase)) return "★";
        return "";
    }) : value;
}
