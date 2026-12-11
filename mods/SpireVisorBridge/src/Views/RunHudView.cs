using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Nodes;

namespace SpireVisorBridge;

// Unified STS2 deep-teal/ink slim HUD for all non-combat screens (reward, shop, map, event, ancient, rest, upgrade, selection).
internal sealed class RunHudView : IDisposable {
    public readonly Control Root = new() { Name = "SpireVisorHud", TopLevel = true, MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly Theme theme = HudStyle.Theme();
    private readonly PanelContainer panel = new() { MouseFilter = Control.MouseFilterEnum.Stop };
    private readonly ScrollContainer dockScroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly VBoxContainer dock = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    private readonly HudSkins.HexPlaqueBar headerBar = new(15, 4);
    private readonly HBoxContainer headingRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly TextureRect headerStar = HudIcons.MakeIcon(HudIcons.PickStar, 14);
    private readonly Label source = HudStyle.OutlinedLabel(false, 2);
    private readonly Label tabBadge = HudStyle.OutlinedLabel(true, 2);

    private readonly PanelContainer artFrame = new() {
        MouseFilter = Control.MouseFilterEnum.Ignore,
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter
    };
    private readonly TextureRect portrait = new() {
        CustomMinimumSize = new Vector2(54, 54),
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
        StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    private readonly Label title = HudStyle.OutlinedLabel(true, 3);
    private readonly HBoxContainer costWrap = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly TextureRect costIcon = HudIcons.MakeIcon(HudIcons.Energy(), 16);
    private readonly Label cost = HudStyle.OutlinedLabel(true, 2);
    private readonly Label summary = HudStyle.Label();

    private readonly Control metricRule = HudSkins.MakeDivider(9f, 0.78f);
    private readonly PanelContainer metricsTray = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly HFlowContainer metrics = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<(HBoxContainer Row, Label Name, Label Value)> cells = new();

    private readonly ScrollContainer comparison = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly Label comparisonText = HudStyle.Label();

    private static readonly StyleBox ToggleOffStyle = HudSkins.ButtonNormal(9, 4);
    private static readonly StyleBox ToggleHoverStyle = HudSkins.ButtonHover(9, 4);
    private static readonly StyleBox ToggleOnStyle = HudSkins.ButtonActive(9, 4);

    public readonly Button RouteCycle = new();
    private readonly HBoxContainer actionRow = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    public readonly Button RlToggleBtn = new() {
        FocusMode = Control.FocusModeEnum.None,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };
    public readonly Button ExplainBtn = new() {
        FocusMode = Control.FocusModeEnum.None,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };
    public readonly Button Guide = new();
    public readonly Button DeckBtn = new() {
        FocusMode = Control.FocusModeEnum.None,
        Visible = false,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };
    // Map only: draw the shown route with the game's pen or erase lines.
    private readonly HBoxContainer drawRow = new() { Visible = false };
    public readonly Button DrawRoute = new() { FocusMode = Control.FocusModeEnum.None, SizeFlagsHorizontal = Control.SizeFlags.ExpandFill };
    public readonly Button ClearDrawing = new() { FocusMode = Control.FocusModeEnum.None };

    // Right-side details drawer
    private readonly PanelContainer drawer = new();
    private readonly Label heading = HudStyle.OutlinedLabel(true, 3), text = HudStyle.Label();
    private readonly Button close = new(), cycle = new();
    private readonly ScrollContainer scroll = new() { HorizontalScrollMode = ScrollContainer.ScrollMode.Disabled };
    private readonly HudEvidence evidence = new();

    private string? page;
    private int fontSize;
    private float lastCompareWidth;
    private bool selected;

    private readonly StyleBox coachPanel = HudSkins.CoachPanel(20, 16, 0.97f),
        socketNormal = HudSkins.Socket(4, 4),
        socketGold = HudSkins.Socket(4, 4, new Color(1.24f, 1.08f, 0.78f, 1f));

    public Rect2 PanelRect => panel.GetRect();
    public Rect2 DrawerRect => drawer.Visible ? drawer.GetRect() : default;
    public bool DrawerOpen => drawer.Visible;
    public HudMarks Marks { get; }
    public CardHoverPreview HoverPreview { get; }
    public InfoHoverTooltip InfoTooltip { get; }
    public DeckInspectorModal DeckInspector { get; }
    public bool Alive => GodotObject.IsInstanceValid(Root) && Root.IsInsideTree() && !Root.IsQueuedForDeletion();

    public RunHudView(Control owner, Action rlToggleClick, Action explainClick, Action guideClick, Action closeClick, Action routeClick) {
        Root.Theme = theme;
        owner.AddChild(Root);
        Marks = new HudMarks(Root);
        HoverPreview = new CardHoverPreview(Root);
        InfoTooltip = new InfoHoverTooltip(Root);
        DeckInspector = new DeckInspectorModal(Root, HoverPreview, InfoTooltip);

        Root.AddChild(panel);
        panel.AddThemeStyleboxOverride("panel", coachPanel);
        panel.AddChild(dockScroll);
        dockScroll.AddChild(dock);
        dock.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        dock.AddThemeConstantOverride("separation", 9);

        // Header crest bar: sculpted hexagonal bronze-gold plaque when recommending, quiet slate otherwise
        headerBar.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        headerBar.AddChild(headingRow);
        headingRow.AddThemeConstantOverride("separation", 6);
        headerStar.Visible = false;
        headingRow.AddChild(headerStar);
        tabBadge.AddThemeColorOverride("font_color", HudStyle.StsCream);
        tabBadge.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        headingRow.AddChild(tabBadge);
        source.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        source.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        source.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        source.AddThemeColorOverride("font_color", HudStyle.Muted);
        headingRow.AddChild(source);
        dock.AddChild(headerBar);

        // Hero block: optional portrait + title + cost badge + 2-line concise summary
        var hero = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        hero.AddThemeConstantOverride("separation", 9);
        artFrame.AddThemeStyleboxOverride("panel", socketNormal);
        artFrame.AddChild(portrait);
        hero.AddChild(artFrame);

        var copy = new VBoxContainer { SizeFlagsHorizontal = Control.SizeFlags.ExpandFill, MouseFilter = Control.MouseFilterEnum.Ignore };
        copy.AddThemeConstantOverride("separation", 3);
        hero.AddChild(copy);

        var titleRow = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        titleRow.AddThemeConstantOverride("separation", 6);
        copy.AddChild(titleRow);
        title.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        title.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        title.AddThemeColorOverride("font_color", HudStyle.Ink);
        titleRow.AddChild(title);

        costWrap.AddThemeConstantOverride("separation", 3);
        costWrap.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        costWrap.AddChild(costIcon);
        cost.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.2f));
        cost.HorizontalAlignment = HorizontalAlignment.Center;
        cost.SizeFlagsVertical = Control.SizeFlags.ShrinkCenter;
        costWrap.AddChild(cost);
        titleRow.AddChild(costWrap);

        summary.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        summary.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        summary.MaxLinesVisible = 4;
        summary.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        summary.AddThemeColorOverride("font_color", HudStyle.Ink.Darkened(.10f));
        copy.AddChild(summary);
        dock.AddChild(hero);

        dock.AddChild(metricRule);
        metricsTray.AddThemeStyleboxOverride("panel", HudSkins.RecessedTray(10, 6));
        metricsTray.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        metrics.AddThemeConstantOverride("h_separation", 12);
        metrics.AddThemeConstantOverride("v_separation", 4);
        metricsTray.AddChild(metrics);
        dock.AddChild(metricsTray);

        dock.AddChild(comparison);
        comparison.AddChild(comparisonText);
        comparisonText.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        comparisonText.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        comparisonText.AddThemeColorOverride("font_color", HudStyle.Ink.Darkened(.08f));
        comparison.Hide();

        RouteCycle.Pressed += routeClick;
        RouteCycle.Hide();
        dock.AddChild(RouteCycle);

        drawRow.AddThemeConstantOverride("separation", 5);
        drawRow.AddChild(DrawRoute);
        drawRow.AddChild(ClearDrawing);
        dock.AddChild(drawRow);

        actionRow.AddThemeConstantOverride("separation", 6);
        RlToggleBtn.CustomMinimumSize = new Vector2(56, 28);
        RlToggleBtn.AddThemeStyleboxOverride("normal", ToggleOnStyle);
        RlToggleBtn.AddThemeStyleboxOverride("hover", ToggleHoverStyle);
        RlToggleBtn.AddThemeStyleboxOverride("pressed", ToggleOnStyle);
        RlToggleBtn.AddThemeColorOverride("font_outline_color", HudStyle.StsBorder);
        RlToggleBtn.AddThemeConstantOverride("outline_size", 2);
        RlToggleBtn.Pressed += rlToggleClick;
        actionRow.AddChild(RlToggleBtn);

        HudSkins.StyleButton(ExplainBtn, 9, 4);
        ExplainBtn.CustomMinimumSize = new Vector2(0, 28);
        ExplainBtn.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        ExplainBtn.Pressed += explainClick;
        actionRow.AddChild(ExplainBtn);

        HudSkins.StyleButton(Guide, 9, 4);
        Guide.CustomMinimumSize = new Vector2(52, 28);
        Guide.SizeFlagsHorizontal = Control.SizeFlags.ShrinkCenter;
        Guide.FocusMode = Control.FocusModeEnum.None;
        Guide.Pressed += guideClick;
        actionRow.AddChild(Guide);

        HudSkins.StyleButton(DeckBtn, 9, 4);
        DeckBtn.CustomMinimumSize = new Vector2(64, 28);
        HudIcons.SetButtonIcon(DeckBtn, HudIcons.DeckIcon, 14);
        DeckBtn.Pressed += () => DeckInspector.ToggleSelf();
        actionRow.AddChild(DeckBtn);
        dock.AddChild(actionRow);

        // Unified STS2 chiseled stone details drawer
        Root.AddChild(drawer);
        drawer.AddThemeStyleboxOverride("panel", HudSkins.CoachPanel(18, 15, 0.98f));
        var column = new VBoxContainer();
        column.AddThemeConstantOverride("separation", 6);
        drawer.AddChild(column);
        var header = new HBoxContainer();
        header.AddThemeConstantOverride("separation", 8);
        column.AddChild(header);
        heading.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        heading.TextOverrunBehavior = TextServer.OverrunBehavior.TrimEllipsis;
        heading.AddThemeColorOverride("font_color", HudStyle.Gold.Lightened(.12f));
        header.AddChild(heading);
        header.AddChild(close);
        close.Pressed += closeClick;
        column.AddChild(HudSkins.MakeDivider(8f, 0.72f));
        column.AddChild(cycle);
        cycle.Pressed += routeClick;
        column.AddChild(scroll);
        scroll.SizeFlagsVertical = Control.SizeFlags.ExpandFill;
        var detailContent = new VBoxContainer {
            SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        detailContent.AddThemeConstantOverride("separation", 6);
        var inset = new MarginContainer {
            SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
            MouseFilter = Control.MouseFilterEnum.Ignore
        };
        inset.AddThemeConstantOverride("margin_right", 7);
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
        theme.DefaultFontSize = desired + 1;
        foreach (var type in new[] { "Button", "Label" }) theme.SetFontSize("font_size", type, desired + 1);
        tabBadge.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 2));
        cost.AddThemeFontSizeOverride("font_size", desired);
        cost.CustomMinimumSize = new Vector2(desired + 10, desired + 10);
        source.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        title.AddThemeFontSizeOverride("font_size", desired + 4);
        heading.AddThemeFontSizeOverride("font_size", desired + 3);
        summary.AddThemeFontSizeOverride("font_size", desired);
        foreach (var cell in cells) StyleMetric(cell.Name, cell.Value);
        DeckBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        ExplainBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, desired - 1));
        RlToggleBtn.AddThemeFontSizeOverride("font_size", Math.Max(10, desired - 2));
        HoverPreview.SetFontSize(desired);
        InfoTooltip.SetFontSize(desired);
        DeckInspector.SetFontSize(desired);
    }

    public void SetPanelVisible(bool visible) => panel.Visible = visible;

    public void SyncRlToggle(bool enabled, bool interactive, bool ko) {
        RlToggleBtn.Visible = interactive;
        if (!interactive) return;
        string label = enabled ? (ko ? "AI 켬" : "AI On") : (ko ? "AI 끔" : "AI Off");
        if (RlToggleBtn.Text != label) RlToggleBtn.Text = label;
        RlToggleBtn.TooltipText = ko
            ? "클릭해서 AI 추천 켜기/끄기"
            : "Click to toggle AI recommendations on/off";
        RlToggleBtn.AddThemeStyleboxOverride("normal", enabled ? ToggleOnStyle : ToggleOffStyle);
        RlToggleBtn.AddThemeColorOverride("font_color", enabled ? HudStyle.Gold.Lightened(.36f) : HudStyle.Muted);
    }

    public void SyncDeckButton(int cardCount, bool ko) {
        DeckBtn.Visible = cardCount > 0;
        if (!DeckBtn.Visible) return;
        string label = ko ? $"덱 {cardCount}" : $"Deck {cardCount}";
        if (DeckBtn.Text != label) DeckBtn.Text = label;
        string mods = OperatingSystem.IsMacOS() ? "⌥⇧V" : "Alt+Shift+V";
        DeckBtn.TooltipText = ko
            ? $"내 덱·유물 상세 보기 ({mods})"
            : $"Inspect my deck & relics ({mods})";
    }

    public void Shortcuts(bool ko, bool waiting, bool retry, string model, bool hasRoutes = false) {
        string mods = OperatingSystem.IsMacOS() ? "⌥⇧ " : "Alt+Shift ";
        string action = waiting ? (ko ? "R 취소 · " : "R Cancel · ") : retry ? (ko ? "R 재시도 · " : "R Retry · ") : (ko ? "R AI 설명 · " : "R AI Explain · ");
        string routeKey = hasRoutes ? (ko ? "T 경로 전환 · " : "T Next route · ") : "";
        string keys = mods + action + routeKey + (ko ? "V 덱 · D 상세 · G 숨김" : "V Deck · D Details · G Hide");
        Guide.TooltipText = model.Length > 0 ? model + "\n" + keys : keys;
        ExplainBtn.TooltipText = keys;
    }

    public void SetMapDrawing(bool visible, bool canDraw, bool ko) {
        drawRow.Visible = visible;
        if (!visible) return;
        DrawRoute.Disabled = !canDraw;
        HudIcons.SetButtonIcon(DrawRoute, HudIcons.Quill, 15);
        string draw = ko ? "경로 그리기" : "Draw route";
        string clear = ko ? "지우기" : "Clear";
        if (DrawRoute.Text != draw) DrawRoute.Text = draw;
        if (ClearDrawing.Text != clear) ClearDrawing.Text = clear;
        DrawRoute.TooltipText = ko ? "표시된 경로를 지도에 펜으로 그립니다" : "Draw the shown route on the map with the pen";
        ClearDrawing.TooltipText = ko ? "지도에 그린 내 선을 모두 지웁니다" : "Erase all of your lines on the map";
    }

    public void SetRouteSwitcher(bool visible, int index, int total, bool ko) {
        RouteCycle.Visible = visible && total > 1;
        HudIcons.SetButtonIcon(RouteCycle, HudIcons.ChevronRight, 12);
        HudIcons.SetButtonIcon(cycle, HudIcons.ChevronRight, 12);
        string label = total > 1
            ? (ko ? $"다른 경로 보기 ({index + 1}/{total})" : $"Next route ({index + 1}/{total})")
            : (ko ? "다른 출발점 보기" : "Preview next start");
        if (RouteCycle.Visible && RouteCycle.Text != label) RouteCycle.Text = label;
        if (cycle.Text != label) cycle.Text = label;
    }

    public float TopBarBottom => MeasureTopBarBottom(Root.GetViewportRect().Size);

    public void Portrait(Texture2D? texture, string energyCost, string? characterId = null) {
        artFrame.Visible = HudIcons.SetTexture(portrait, texture);
        costWrap.Visible = energyCost.Length > 0;
        if (costWrap.Visible) {
            HudIcons.SetTexture(costIcon, HudIcons.Energy(characterId));
            HudStyle.SetText(cost, energyCost);
        }
    }

    public void Header(string origin, string ribbon, string hero, string note, bool picked) {
        if (picked != selected) {
            selected = picked;
            artFrame.AddThemeStyleboxOverride("panel", picked ? socketGold : socketNormal);
        }
        // Hide generic "비교" / "COMPARE" noise; show only meaningful tags (e.g. 추천, 대안 경로, 세트)
        bool showTab = ribbon.Length > 0
            && !ribbon.Equals("비교", StringComparison.OrdinalIgnoreCase)
            && !ribbon.Equals("COMPARE", StringComparison.OrdinalIgnoreCase);
        bool showCrest = picked || showTab;
        headerBar.Visible = origin.Length > 0 || showTab;
        headerBar.SetMode(isGold: picked, showFrame: showCrest);
        headerBar.AddThemeConstantOverride("margin_left", showCrest ? 15 : 2);
        headerBar.AddThemeConstantOverride("margin_right", showCrest ? 15 : 2);
        headerBar.AddThemeConstantOverride("margin_top", showCrest ? 4 : 0);
        headerBar.AddThemeConstantOverride("margin_bottom", showCrest ? 4 : 0);

        headerStar.Visible = picked && HudIcons.Safe(HudIcons.PickStar) != null;
        tabBadge.Visible = showTab;
        if (showTab) {
            HudStyle.SetText(tabBadge, ribbon);
            tabBadge.AddThemeColorOverride("font_color", picked ? HudStyle.StsCream : HudStyle.Gold.Lightened(.14f));
        }
        source.Visible = origin.Length > 0;
        source.HorizontalAlignment = showTab ? HorizontalAlignment.Right : HorizontalAlignment.Left;
        source.AddThemeColorOverride("font_color", picked ? HudStyle.StsCream.Darkened(.14f) : HudStyle.Muted);
        HudStyle.SetText(source, origin);
        title.Visible = hero.Length > 0;
        HudStyle.SetText(title, hero);
        title.AddThemeColorOverride("font_color", picked ? HudStyle.Gold.Lightened(.14f) : HudStyle.Ink);
        summary.Visible = note.Length > 0;
        HudStyle.SetText(summary, note);
    }

    private void StyleMetric(Label name, Label value) {
        name.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 1));
        name.AddThemeColorOverride("font_color", HudStyle.Muted);
        value.AddThemeFontSizeOverride("font_size", fontSize + 2);
    }

    public void Metrics(List<(string Name, string Value, Color Tone)> values) {
        while (cells.Count < values.Count) {
            var row = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
            row.AddThemeConstantOverride("separation", 5);
            var name = HudStyle.Label();
            var value = HudStyle.OutlinedLabel(true, 2);
            value.HorizontalAlignment = HorizontalAlignment.Right;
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
            cell.Value.AddThemeColorOverride("font_color", entry.Tone);
        }
        metricRule.Visible = metricsTray.Visible = metrics.Visible = values.Count > 0;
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
    }

    public bool NextPage() {
        var bar = scroll.GetVScrollBar();
        if (!drawer.Visible || bar.Value + bar.Page >= bar.MaxValue - 1) return false;
        scroll.ScrollVertical += Math.Max(1, (int)bar.Page - fontSize * 2);
        return true;
    }

    public void Compare(string rows) {
        bool textChanged = rows != comparisonText.Text;
        if (!textChanged && (!comparison.Visible || Math.Abs(panel.Size.X - lastCompareWidth) < 1f)) return;
        if (textChanged) { comparisonText.Text = rows; comparison.ScrollVertical = 0; }
        comparison.Visible = rows.Length > 0;
        if (comparison.Visible) {
            lastCompareWidth = panel.Size.X;
            float height = HudStyle.Regular.GetMultilineStringSize(rows, HorizontalAlignment.Left,
                Math.Max(70, panel.Size.X - 48), fontSize + 1).Y + 10;
            float maxHeight = Root.Size.Y * .20f;
            comparison.CustomMinimumSize = new Vector2(0, Math.Min(maxHeight, height));
            comparison.MouseFilter = height > maxHeight ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;
        }
    }

    public void Place(string? position, List<Control> anchors, bool map = false) {
        var size = Root.GetViewportRect().Size;
        Root.Size = size;
        bool right = position is "top-right" or "bottom-right";
        bool bottom = position is "bottom-left" or "bottom-right";
        const float margin = 12f, gap = 10f;
        float topY = MeasureTopBarBottom(size) + 8f;
        if (map) {
            // On the map the panel sits right under the relic row and never covers the pen / eraser tools.
            topY = Math.Max(topY, MeasureRelicBottom(size) + 8f);
            anchors = anchors.Concat(MapRouteDrawer.ToolControls()).ToList();
        }
        float minRowWidth = actionRow.Visible ? actionRow.GetCombinedMinimumSize().X + 52f : 280f;
        float width = Math.Min(Math.Max(Math.Clamp(size.X * .235f + (fontSize - 14) * 5f, 320f, 404f), minRowWidth), size.X * .40f);
        float baseline = size.Y - margin;

        // Let Godot's real CJK/Latin text shaper wrap summary cleanly instead of clamping to a non-CJK font estimate
        summary.CustomMinimumSize = Vector2.Zero;
        float maxHeight = Math.Max(48, baseline - topY - 24);
        panel.Size = new Vector2(width, 0);
        float contents = dock.GetCombinedMinimumSize().Y;
        dockScroll.CustomMinimumSize = new Vector2(0, Math.Min(contents, maxHeight));
        dockScroll.MouseFilter = contents > maxHeight ? Control.MouseFilterEnum.Stop : Control.MouseFilterEnum.Ignore;

        panel.Size = new Vector2(width, 0);
        float x = right ? size.X - panel.Size.X - margin : margin;
        // Default cleanly right under NTopBar so center/bottom reward cards and skip buttons stay clear.
        float preferred = bottom ? Math.Max(topY, baseline - panel.Size.Y) : topY;
        var column = new Rect2(x, topY, panel.Size.X, Math.Max(0f, baseline - topY));
        var blocked = anchors
            .Where(a => !IsInsideScrollContainer(a))
            .Select(Marks.Bounds).OfType<Rect2>()
            .Select(r => r.Grow(5))
            .Where(r => r.Intersects(column))
            .ToList();
        var ys = blocked.SelectMany(r => new[] { r.Position.Y - panel.Size.Y, r.End.Y })
            .Prepend(preferred).Where(v => v >= topY && v + panel.Size.Y <= baseline + 1);
        float loss(float y) {
            var rect = new Rect2(new Vector2(x, y), panel.Size);
            return blocked.Sum(obstacle => rect.Intersection(obstacle).Area);
        }
        float best = preferred;
        if (blocked.Count > 0 && loss(preferred) > 0)
            best = ys.OrderBy(loss).ThenBy(v => Math.Abs(preferred - v)).FirstOrDefault(preferred);
        panel.Position = new Vector2(x, best);

        if (drawer.Visible && GodotObject.IsInstanceValid(drawer)) {
            float w = Math.Max(180f, Math.Min(440f, size.X - panel.Size.X - margin * 2 - gap));
            float h = Math.Max(120f, Math.Min(440f, baseline - topY));
            drawer.Size = new Vector2(w, h);
            float dx = right ? panel.Position.X - drawer.Size.X - gap : panel.Position.X + panel.Size.X + gap;
            drawer.Position = LayoutMath.ClampToViewport(new Vector2(dx, panel.Position.Y), drawer.Size, new Vector2(size.X, baseline), margin);
        }
        DeckInspector.Place();
        HoverPreview.RefreshPosition();
        InfoTooltip.RefreshPosition();
    }

    private static float MeasureRelicBottom(Vector2 viewport) {
        try {
            if (NRun.Instance?.GlobalUi?.RelicInventory is { } relics && GodotObject.IsInstanceValid(relics) && relics.IsVisibleInTree()) {
                var rect = relics.GetGlobalRect();
                if (rect.Size.Y > 4f && rect.End.Y < viewport.Y * .4f) return rect.End.Y;
            }
        } catch (Exception) { }
        return 0f;
    }

    private static bool IsInsideScrollContainer(Control? control) {
        if (control == null || !GodotObject.IsInstanceValid(control)) return false;
        for (Node? cur = control.GetParent(); cur != null && GodotObject.IsInstanceValid(cur); cur = cur.GetParent()) {
            if (cur is ScrollContainer) return true;
        }
        return false;
    }

    private float MeasureTopBarBottom(Vector2 viewport) => LayoutMath.MeasureTopBarBottom(viewport);

    public void Dispose() {
        DeckInspector.Dispose();
        HoverPreview.Dispose();
        InfoTooltip.Dispose();
        if (GodotObject.IsInstanceValid(Root)) { Root.Hide(); Root.QueueFree(); }
    }
}
