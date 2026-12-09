using System;
using System.Collections.Generic;
using Godot;

namespace SpireVisorBridge;

// Rows are kept alive across bridge samples so scrolling and focus remain stable.
internal sealed class HudEvidence {
    public readonly VBoxContainer List = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<Row> rows = new();
    private readonly StyleBoxFlat track = HudStyle.Chip(HudStyle.StsTealDeep, HudStyle.StsBorder, 0, 0, 3, 1),
        pick = HudStyle.Chip(HudStyle.Gold, HudStyle.Gold, 0, 0, 3, 0),
        win = HudStyle.Chip(HudStyle.Positive, HudStyle.Positive, 0, 0, 3, 0);

    private sealed class Row {
        public readonly VBoxContainer Root = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly Label Name = HudStyle.Label(), Value = HudStyle.Label();
        public readonly HSeparator Rule = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
        public readonly ProgressBar Bar = new() { ShowPercentage = false, CustomMinimumSize = new Vector2(0, 6),
            MouseFilter = Control.MouseFilterEnum.Ignore };
        public HudStat? Content;
        public Row() {
            Root.AddThemeConstantOverride("separation", 3);
            var line = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            Name.SizeFlagsHorizontal = Value.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
            Name.AutowrapMode = Value.AutowrapMode = TextServer.AutowrapMode.WordSmart;
            Root.AddChild(Rule);
            Root.AddChild(line);
            line.AddChild(Name);
            line.AddChild(Value);
            Root.AddChild(Bar);
        }
    }
    public void Set(IReadOnlyList<HudStat> content) {
        List.Visible = content.Count > 0;
        while (rows.Count < content.Count) {
            var row = new Row();
            row.Bar.AddThemeStyleboxOverride("background", track);
            List.AddChild(row.Root);
            rows.Add(row);
        }
        for (int i = 0; i < rows.Count; i++) {
            var row = rows[i];
            row.Root.Visible = i < content.Count;
            if (!row.Root.Visible || row.Content == content[i]) continue;
            var item = content[i];
            row.Content = item;
            bool heading = item.Kind is "heading" or "recommended";
            bool evidence = item.Kind == "evidence";
            row.Rule.Visible = heading && i > 0;
            row.Name.Text = item.Label;
            row.Name.AddThemeFontOverride("font", heading ? HudStyle.Bold : HudStyle.Regular);
            row.Name.AddThemeColorOverride("font_color", item.Kind == "recommended" ? HudStyle.Gold
                : heading || item.Kind == "note" ? HudStyle.Ink : HudStyle.Muted);
            row.Name.SizeFlagsStretchRatio = evidence ? .7f : 1;
            row.Value.Visible = item.Value.Length > 0;
            row.Value.Text = item.Value;
            row.Value.HorizontalAlignment = evidence ? HorizontalAlignment.Left : HorizontalAlignment.Right;
            Color valueColor = item.Kind == "win" ? HudStyle.Positive
                : item.Kind == "delta" ? HudStyle.DeltaColor(item.Value)
                : HudStyle.Ink;
            row.Value.AddThemeColorOverride("font_color", valueColor);
            row.Bar.Visible = item.Percent.HasValue;
            if (item.Percent is double amount) {
                row.Bar.AddThemeStyleboxOverride("fill", item.Kind == "win" ? win : pick);
                row.Bar.Value = Math.Clamp(amount, 0, 100);
            }
        }
    }
}
