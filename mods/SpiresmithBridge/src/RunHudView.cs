using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Platform;
using MegaCrit.Sts2.Core.Runs;

namespace SpiresmithBridge;

// One scene-owned HUD. Transparent space, labels and map ink never claim game input.
internal sealed class RunHudView : IDisposable {
    public readonly Control Root = new() { Name = "SpiresmithHud", TopLevel = true, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Theme theme = HudStyle.Theme();
    private readonly PanelContainer panel = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ScrollContainer dockScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly VBoxContainer dock = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly PanelContainer artFrame = new() { MouseFilter = Control.MouseFilterEnum.Ignore,
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter };
    private readonly PanelContainer ribbonPlate = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Label cost = HudStyle.Label(true);
    private readonly HSeparator metricRule = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HudEvidence evidence = new();
    private readonly TextureRect portrait = new() { CustomMinimumSize = new Vector2(60,60),
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize, StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
        MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly PanelContainer drawer = new();
    private readonly Label source = HudStyle.Label(), tab = HudStyle.Label(true), title = HudStyle.Label(true), summary = HudStyle.Label();
    private readonly HBoxContainer headingRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ScrollContainer comparison = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly Label comparisonText = HudStyle.Label();
    private readonly Label footer = HudStyle.Label();
    private readonly Label heading = HudStyle.Label(true), text = HudStyle.Label();
    private readonly Button close = new(), cycle = new();
    private readonly ScrollContainer scroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    public readonly Button Draw = new() { ToggleMode = true }, Guide = new();
    private readonly VBoxContainer roster = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly ScrollContainer partyScroll = new() { FollowFocus = true, HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly HFlowContainer metrics = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<(HBoxContainer Row, Label Name, Label Value)> cells = new();
    private sealed record Member(Button Button, string Name);
    private readonly Dictionary<ulong, Member> members = new();
    private string? page;
    private int fontSize;
    private bool selected;
    private readonly StyleBoxFlat normal = HudStyle.Box(HudStyle.Slate, HudStyle.Iron, 15, 11),
        accent = HudStyle.Box(HudStyle.Warm, HudStyle.Gold, 15, 11);
    public Rect2 PanelRect => panel.GetRect();
    public Rect2 DrawerRect => drawer.Visible ? drawer.GetRect() : default;
    public bool DrawerOpen => drawer.Visible;
    public HudMarks Marks { get; }
    public bool Alive => GodotObject.IsInstanceValid(Root) && Root.IsInsideTree() && !Root.IsQueuedForDeletion();

    public RunHudView(Control owner, Action drawClick, Action guideClick, Action closeClick, Action routeClick) {
        Root.Theme = theme;
        owner.AddChild(Root);
        Marks = new HudMarks(Root);
        Root.AddChild(panel);
        panel.AddChild(dockScroll);
        dockScroll.AddChild(dock);
        dock.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        HudStyle.Frame(panel, () => selected);
        panel.AddThemeStyleboxOverride("panel", normal);
        HudStyle.Ribbon(ribbonPlate, () => selected);
        tab.AddThemeColorOverride("font_color", HudStyle.Muted);
        ribbonPlate.AddChild(tab);
        source.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        source.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        source.AddThemeColorOverride("font_color", HudStyle.Muted);
        headingRow.AddChild(source);
        headingRow.AddChild(ribbonPlate);
        dock.AddChild(headingRow);
        title.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        var hero = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        artFrame.AddThemeStyleboxOverride("panel",HudStyle.Box(HudStyle.Shadow,HudStyle.Iron,3,3));
        artFrame.AddChild(portrait);
        hero.AddChild(artFrame);
        var copy = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        hero.AddThemeConstantOverride("separation",10);
        hero.AddChild(copy);
        var titleRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        copy.AddChild(titleRow);
        title.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        titleRow.AddChild(title);
        var emblem = HudStyle.Box(HudStyle.Bronze,HudStyle.Gold,6,2);
        emblem.SetCornerRadiusAll(9);
        cost.AddThemeStyleboxOverride("normal",emblem);
        cost.HorizontalAlignment = HorizontalAlignment.Center;
        cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        titleRow.AddChild(cost);
        dock.AddChild(hero);
        summary.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        summary.MaxLinesVisible = 2;
        summary.AddThemeColorOverride("font_color", HudStyle.Ink.Darkened(.12f));
        copy.AddChild(summary);
        dock.AddChild(metricRule);
        metrics.AddThemeConstantOverride("h_separation",12);
        dock.AddChild(metrics);
        dock.AddChild(comparison);
        comparison.AddChild(comparisonText);
        comparisonText.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        comparisonText.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        comparison.Hide();
        dock.AddChild(Guide);
        dock.AddChild(Draw);
        dock.AddChild(partyScroll);
        footer.AddThemeColorOverride("font_color", HudStyle.Muted);
        footer.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        dock.AddChild(footer);
        partyScroll.AddChild(roster);
        roster.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        Draw.Pressed += drawClick;
        Guide.Pressed += guideClick;
        Root.AddChild(drawer);
        HudStyle.Frame(drawer, () => false);
        var column = new VBoxContainer();
        drawer.AddChild(column);
        var header = new HBoxContainer();
        column.AddChild(header);
        heading.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        heading.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        heading.AddThemeColorOverride("font_color", HudStyle.Gold);
        header.AddChild(heading);
        header.AddChild(close);
        close.Pressed += closeClick;
        column.AddChild(cycle);
        cycle.Pressed += routeClick;
        column.AddChild(scroll);
        scroll.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        var detailContent = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            MouseFilter = Control.MouseFilterEnum.Ignore };
        var inset = new MarginContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            MouseFilter = Control.MouseFilterEnum.Ignore };
        inset.AddThemeConstantOverride("margin_right",7);
        scroll.AddChild(inset);
        inset.AddChild(detailContent);
        detailContent.AddChild(text);
        detailContent.AddChild(evidence.List);
        text.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        text.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        drawer.Hide();
    }

    public void SetStyle(int size) {
        int desired = Math.Clamp(size, 12, 24);
        if (fontSize == desired) return;
        fontSize = desired;
        theme.DefaultFontSize = desired + 2;
        foreach (var type in new[] { "Button", "Label" }) theme.SetFontSize("font_size", type, desired + 2);
        tab.AddThemeFontSizeOverride("font_size", desired);
        cost.AddThemeFontSizeOverride("font_size", desired);
        cost.CustomMinimumSize = new Vector2(desired + 12, desired + 12);
        source.AddThemeFontSizeOverride("font_size", desired);
        title.AddThemeFontSizeOverride("font_size", desired + 7);
        heading.AddThemeFontSizeOverride("font_size", desired + 3);
        summary.AddThemeFontSizeOverride("font_size", desired + 1);
        footer.AddThemeFontSizeOverride("font_size", Math.Max(12, desired - 1));
        foreach (var cell in cells) StyleMetric(cell.Name, cell.Value);
    }
    public void Shortcuts(bool ko, bool ready, string model) {
        string mods = OperatingSystem.IsMacOS() ? "Opt+Shift+" : "Alt+Shift+";
        string keys = (ready ? mods + (ko ? "R 요청 · " : "R Request · ") : "") +
            mods + (ko ? "D 상세 · " : "D Details · ") + mods + (ko ? "G 숨김" : "G Hide");
        HudStyle.SetText(footer, model.Length > 0 ? model + "\n" + keys : keys);
    }
    public void Portrait(Texture2D? texture, string energyCost) {
        artFrame.Visible = texture != null;
        if (portrait.Texture != texture) portrait.Texture = texture;
        cost.Visible = energyCost.Length > 0;
        HudStyle.SetText(cost,energyCost);
    }
    public void Header(string origin, string ribbon, string hero, string note, bool picked) {
        if (picked != selected) {
            selected = picked;
            panel.AddThemeStyleboxOverride("panel", picked ? accent : normal);
            tab.AddThemeColorOverride("font_color",picked ? HudStyle.Gold.Lightened(.3f) : HudStyle.Muted);
            ribbonPlate.QueueRedraw();
            panel.QueueRedraw();
        }
        ribbonPlate.Visible = ribbon.Length > 0;
        headingRow.Visible = origin.Length > 0 || ribbonPlate.Visible;
        HudStyle.SetText(source, origin);
        source.TooltipText = origin;
        HudStyle.SetText(tab, ribbon);
        title.Visible = hero.Length > 0;
        HudStyle.SetText(title, hero);
        title.TooltipText = hero;
        summary.Visible = note.Length > 0;
        HudStyle.SetText(summary, note);
        summary.TooltipText = note;
    }
    private void StyleMetric(Label name, Label value) {
        name.AddThemeFontSizeOverride("font_size", fontSize);
        name.AddThemeColorOverride("font_color", HudStyle.Muted);
        value.AddThemeFontSizeOverride("font_size", fontSize + 3);
    }
    public void Metrics(List<(string Name, string Value, Color Tone)> values) {
        while (cells.Count < values.Count) {
            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            var name = HudStyle.Label();
            var value = HudStyle.Label(true);
            value.HorizontalAlignment = HorizontalAlignment.Right;
            value.CustomMinimumSize = new Vector2(23, 0);
            row.AddChild(name); row.AddChild(value);
            metrics.AddChild(row);
            StyleMetric(name, value);
            cells.Add((row, name, value));
        }
        for (int i = 0; i < cells.Count; i++) {
            var cell = cells[i];
            cell.Row.Visible = i < values.Count;
            if (!cell.Row.Visible) continue;
            var entry = values[i];
            HudStyle.SetText(cell.Name, entry.Name);
            HudStyle.SetText(cell.Value, entry.Value);
            cell.Value.AddThemeColorOverride("font_color",entry.Tone);
        }
        metricRule.Visible = metrics.Visible = values.Count > 0;
    }

    public string PartyName(Player player) => members[player.NetId].Name;
    public static string PowerText(Player player) => string.Join("  ·  ", player.Creature.Powers.Where(p => p.IsVisible)
        .Select(p => $"{RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry)} {p.Amount}"));

    public void SyncParty(Player[] players, Action<string> select, string? current, bool ko) {
        foreach (var id in members.Keys.Where(id => players.All(p => p.NetId != id)).ToArray()) {
            var old = members[id].Button;
            old.Hide(); old.QueueFree(); members.Remove(id);
        }
        partyScroll.Visible = players.Length > 0;
        foreach (var player in players) {
            if (!members.TryGetValue(player.NetId, out var member)) {
                string id = player.NetId.ToString();
                var button = new Button { Alignment = HorizontalAlignment.Left, ClipText = true, ToggleMode = true,
                    Icon = player.Character.IconTexture, ExpandIcon = true, CustomMinimumSize = new Vector2(0, 48) };
                button.AddThemeConstantOverride("icon_max_width", 32);
                button.Pressed += () => select(id);
                roster.AddChild(button);
                var name = RunReader.Text(() => PlatformUtil.GetPlayerNameRaw(RunManager.Instance.NetService.Platform,
                    player.NetId), player.Creature.Name);
                members[player.NetId] = member = new Member(button, name);
            }
            var c = player.Creature;
            string stats = $"HP {c.CurrentHp}/{c.MaxHp}  ·  {(ko ? "방어" : "Block")} {c.Block}";
            string powers = PowerText(player);
            member.Button.SetPressedNoSignal(current == player.NetId.ToString());
            member.Button.Text = $"{member.Name}\n{stats}" + (powers.Length > 0 ? "\n" + powers : "");
            member.Button.TooltipText = member.Button.Text;
        }
    }

    public void ShowDetails(string? id, string caption, string body, bool ko, bool routes, List<HudStat> rows) {
        drawer.Visible = id != null;
        if (id != page) scroll.ScrollVertical = 0;
        page = id;
        HudStyle.SetText(heading, caption);
        HudStyle.SetText(text, body);
        text.Visible = body.Length > 0;
        evidence.Set(rows);
        close.Text = ko ? "닫기" : "Close";
        cycle.Visible = routes;
        cycle.Text = ko ? "다른 출발점 보기" : "Preview next start";
    }
    public bool NextPage() {
        var bar = scroll.GetVScrollBar();
        if (!drawer.Visible || bar.Value + bar.Page >= bar.MaxValue - 1) return false;
        scroll.ScrollVertical += Math.Max(1, (int)bar.Page - fontSize * 2);
        return true;
    }

    public void Compare(string rows) {
        if (rows != comparisonText.Text) { comparisonText.Text = rows; comparison.ScrollVertical = 0; }
        comparison.Visible = rows.Length > 0;
        if (comparison.Visible) {
            float height = HudStyle.Regular.GetMultilineStringSize(rows, HorizontalAlignment.Left,
                Math.Max(70, panel.Size.X - 56), fontSize + 2).Y + 10;
            comparison.CustomMinimumSize = new Vector2(0, Math.Min(Root.Size.Y * .20f, height));
        }
    }
    public void Place(string? position, bool combat, List<Control> anchors) {
        var size = Root.GetViewportRect().Size;
        Root.Size = size;
        bool right = position is "top-right" or "bottom-right", top = position is "top-left" or "top-right";
        float margin = 16, gap = 10, inset = Math.Max(margin, size.Y * .09f);
        float width = Math.Min(Math.Clamp(size.X * .28f + (fontSize - 14) * 6, 300, 460), size.X * .46f);
        float baseline = combat ? size.Y * .70f : size.Y - margin;
        if (partyScroll.Visible) partyScroll.CustomMinimumSize = new Vector2(0, Math.Min(roster.GetCombinedMinimumSize().Y, size.Y * .16f));
        float innerWidth = Math.Max(64, width - 32);
        if (summary.Visible) {
            float line = HudStyle.Regular.GetHeight(fontSize + 1);
            float measured = HudStyle.Regular.GetMultilineStringSize(summary.Text, HorizontalAlignment.Left,
                Math.Max(48, innerWidth - (artFrame.Visible ? artFrame.GetCombinedMinimumSize().X + 10 : 0)), fontSize + 1).Y;
            summary.CustomMinimumSize = new Vector2(0, Math.Clamp(measured + 2, line, 2 * line + 2));
        }
        float maxHeight = Math.Max(48, baseline - inset - 24);
        float contents = dock.GetCombinedMinimumSize().Y;
        dockScroll.CustomMinimumSize = new Vector2(0, Math.Min(contents, maxHeight));
        dockScroll.MouseFilter = contents > maxHeight ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;
        panel.Size = new Vector2(width, 0);
        float x = right ? size.X - panel.Size.X - margin : margin;
        float preferred = top ? inset : Math.Max(inset, baseline - panel.Size.Y);
        var blocked = anchors.Select(Marks.Bounds).OfType<Rect2>().Select(r => r.Grow(5)).ToList();
        // Stay on the requested side. Move only when a game control would be obscured.
        var ys = blocked.SelectMany(r => new[] { r.Position.Y - panel.Size.Y, r.End.Y })
            .Prepend(preferred).Where(v => v >= inset && v + panel.Size.Y <= baseline + 1);
        float loss(float y) {
            var rect = new Rect2(new Vector2(x, y), panel.Size);
            return blocked.Sum(obstacle => rect.Intersection(obstacle).Area);
        }
        float best = preferred;
        if (blocked.Count > 0 && loss(preferred) > 0)
            best = ys.OrderBy(loss).ThenBy(v => Math.Abs(preferred - v)).FirstOrDefault(preferred);
        panel.Position = new Vector2(x,best);
        if (!drawer.Visible) return;
        float w = Math.Min(480, size.X - panel.Size.X - margin * 2 - gap);
        float h = Math.Min(420, baseline - inset);
        drawer.Size = new Vector2(w, h);
        drawer.Position = new Vector2(right ? panel.Position.X - drawer.Size.X - gap : panel.Position.X + panel.Size.X + gap,
            top ? inset : Math.Max(inset, baseline - drawer.Size.Y));
    }
    public void Dispose() {
        if (GodotObject.IsInstanceValid(Root)) { Root.Hide(); Root.QueueFree(); }
    }
}
