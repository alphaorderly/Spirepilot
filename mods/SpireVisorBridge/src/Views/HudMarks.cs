using System;
using System.Collections.Generic;
using System.Linq;
using Godot;

namespace SpireVisorBridge;

// Store game controls only on the game thread. Reproject on draw, including
// while cards tween or the map scrolls between the bridge's semantic samples.
internal sealed partial class HudMarks {
    internal record Mark(Control? Node, string Text, bool Selected, string? Note = null, bool Target = false, bool Skip = false,
        string? Row = null, string? Tier = null, string? HoverTitle = null, string? HoverBody = null, string? OptionKey = null,
        string? Crest = null);
    internal sealed record HoveredOption(Control Anchor, string Title, string Badge, string Body, Color Accent, string? OptionKey);

    private readonly Control layer = new() { MouseFilter = Control.MouseFilterEnum.Ignore };

    private readonly List<(Rect2 Card, string Label, bool Active, string Kind)> combatCards = new();
    private readonly List<(Rect2 Rect, string Text, bool HighDanger, string EnemyId)> enemyThreatBadges = new();
    private Rect2? combatTarget;
    // The briefing's focus enemy: shown apart from the play target so untargeted cards never look aimed.
    private Rect2? combatFocus;
    private string combatFocusText = "";
    private (Vector2 Start, Vector2 End)? combatArc;
    private Rect2? previewTarget;
    private (Vector2 Start, Vector2 End)? previewArc;
    private Rect2? guardEndTurn;
    private Control? allyHighlightNode;
    private string allyHighlightName = "";
    private Rect2? allyHighlight;

    private List<Mark> marks = new();
    private List<Control> obstacles = new();
    private List<Control> protectedNodes = new();
    private readonly List<Rect2> protectedRects = new();

    private string screen = "";
    private int fontSize;
    private float mapTopY;

    private bool alternative, dirty = true;
    private int lastLayoutHash;

    public IReadOnlyList<Rect2> ProtectedRects => protectedRects;

    // Panel rows for marks that found no place beside their control.
    public string ListRows { get; private set; } = "";

    public HudMarks(Control root) {
        root.AddChild(auraClip);
        root.AddChild(layer);
        layer.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        layer.Draw += Paint;
    }

    public void Set(string scene, List<Mark> labels, List<Control> blocked, int size,
                    Dictionary<(int,int),Control> nodes, (int,int)? start, HudRoute? path, bool preview,
                    float clipTopY = 0f, List<Control>? protectedAreas = null) {
        var nextProtected = protectedAreas ?? new List<Control>();
        bool same = screen == scene && fontSize == size && alternative == preview && current == start
            && Math.Abs(mapTopY - clipTopY) < 0.5f
            && ReferenceEquals(route, path) && marks.SequenceEqual(labels) && obstacles.SequenceEqual(blocked)
            && protectedNodes.SequenceEqual(nextProtected)
            && map.Count == nodes.Count && map.All(kv => nodes.TryGetValue(kv.Key, out var n) && n == kv.Value);
        if (same) return;
        screen = scene; marks = labels; obstacles = blocked; protectedNodes = nextProtected; fontSize = size; mapTopY = clipTopY;
        map = nodes; current = start; route = path; alternative = preview;
        dirty = true;
    }

    public void SetAllyHighlight(Control? node, string name) {
        if (ReferenceEquals(allyHighlightNode, node) && allyHighlightName == name) return;
        allyHighlightNode = node;
        allyHighlightName = name;
        dirty = true;
    }

    // Zero-hook hover check against laid-out option controls & pills for InfoHoverTooltip.
    public HoveredOption? FindHovered(Vector2 mousePos) {
        if (screen == "combat" || marks.Count == 0) return null;
        if (screen is "map" or "upgrade" or "selection" && mousePos.Y < mapTopY) return null;
        foreach (var mark in marks) {
            if ((string.IsNullOrWhiteSpace(mark.HoverBody) && string.IsNullOrWhiteSpace(mark.OptionKey)) || mark.Node == null) continue;
            var hit = Bounds(mark.Node);
            if (hit is Rect2 h && h.HasPoint(mousePos)) {
                return new HoveredOption(
                    mark.Node,
                    string.IsNullOrWhiteSpace(mark.HoverTitle) ? mark.Text : mark.HoverTitle!,
                    mark.Tier ?? "",
                    mark.HoverBody ?? "",
                    mark.Selected ? HudStyle.Gold : !string.IsNullOrEmpty(mark.Tier) ? HudStyle.TierColor(mark.Tier!) : HudStyle.StsRim.Lightened(.2f),
                    mark.OptionKey);
            }
        }
        foreach (var b in badges) {
            if ((string.IsNullOrWhiteSpace(b.Mark.HoverBody) && string.IsNullOrWhiteSpace(b.Mark.OptionKey)) || b.Mark.Node == null) continue;
            if (b.Rect.HasPoint(mousePos)) {
                return new HoveredOption(
                    b.Mark.Node,
                    string.IsNullOrWhiteSpace(b.Mark.HoverTitle) ? b.Mark.Text : b.Mark.HoverTitle!,
                    b.Mark.Tier ?? "",
                    b.Mark.HoverBody ?? "",
                    b.Mark.Selected ? HudStyle.Gold : !string.IsNullOrEmpty(b.Mark.Tier) ? HudStyle.TierColor(b.Mark.Tier!) : HudStyle.StsRim.Lightened(.2f),
                    b.Mark.OptionKey);
            }
        }
        return null;
    }

    // Zero-hook combat enemy hover check (covers threat micro-badge, creature hitbox, and intent area above it).
    // When multiple enemies stand close together, prefers exact badge/hitbox hits and picks the closest center.
    public (Control Anchor, string EnemyId)? FindCombatEnemyHover(Vector2 mousePos) {
        if (screen != "combat" || marks.Count == 0 || IsDraggingCard()) return null;

        (Control Anchor, string EnemyId)? best = null;
        int bestTier = int.MaxValue;
        float bestDistSq = float.MaxValue;

        foreach (var b in enemyThreatBadges) {
            if (!b.Rect.Grow(4f).HasPoint(mousePos)) continue;
            var m = marks.FirstOrDefault(x => x.Note == "ENEMY_PATTERN" && x.Row == b.EnemyId && x.Node != null);
            if (m?.Node == null) continue;
            float d2 = b.Rect.GetCenter().DistanceSquaredTo(mousePos);
            if (0 < bestTier || (bestTier == 0 && d2 < bestDistSq)) {
                bestTier = 0;
                bestDistSq = d2;
                best = (m.Node, b.EnemyId);
            }
        }
        if (best != null) return best;

        foreach (var mark in marks) {
            if (mark.Note != "ENEMY_PATTERN" || mark.Node == null || string.IsNullOrEmpty(mark.Row)) continue;
            var hit = Bounds(mark.Node);
            if (hit is not Rect2 h) continue;
            int tier;
            if (h.HasPoint(mousePos)) {
                tier = 1;
            } else {
                var expanded = new Rect2(h.Position.X - 6f, h.Position.Y - 40f, h.Size.X + 12f, h.Size.Y + 46f);
                if (!expanded.HasPoint(mousePos)) continue;
                tier = 2;
            }
            float d2 = h.GetCenter().DistanceSquaredTo(mousePos);
            if (tier < bestTier || (tier == bestTier && d2 < bestDistSq)) {
                bestTier = tier;
                bestDistSq = d2;
                best = (mark.Node, mark.Row!);
            }
        }
        return best;
    }

    private void Paint() {
        if (screen == "combat") {
            PaintCombat();
            return;
        }
        PaintRoute();
        PaintBadges();
    }
}
