using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using Godot;
using MegaCrit.Sts2.Core.Nodes.Combat;

namespace SpirepilotBridge;

// Store game controls only on the game thread. Reproject on draw, including
// while cards tween or the map scrolls between the bridge's semantic samples.
internal sealed class HudMarks {
    internal record Mark(Control? Node, string Text, bool Selected, string? Note = null, bool Target = false, bool Skip = false,
        string? Row = null, string? Tier = null, string? HoverTitle = null, string? HoverBody = null, string? OptionKey = null);
    internal sealed record HoveredOption(Control Anchor, string Title, string Badge, string Body, Color Accent, string? OptionKey);

    private sealed record PillToken(string Text, Color Color, bool Bold, bool IsTier, bool IsStarIcon = false);
    private sealed record PillLayout(PillToken[] Tokens, float[] Widths, Vector2 Size);
    private sealed record PlacedBadge(Mark Mark, Rect2 Hit, Rect2 Rect, PillLayout Pill, bool Beside);

    private readonly Control layer = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<PlacedBadge> badges = new();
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
    private readonly List<(Vector2 From, Vector2 To, float Width, bool Dashed)> lines = new();
    private readonly List<(Vector2 Center, float Radius)> waypoints = new();
    private List<Mark> marks = new();
    private List<Control> obstacles = new();
    private List<Control> protectedNodes = new();
    private readonly List<Rect2> protectedRects = new();
    private Dictionary<(int,int),Control> map = new();
    private HudRoute? route;
    private (int,int)? current;
    private (Vector2 Center, float Radius)? ring;
    private string screen = "";
    private int fontSize;
    private float mapTopY;
    private readonly Dictionary<(string, string?, bool, int, bool), PillLayout> pillCache = new();
    private bool alternative, dirty = true;
    private int lastLayoutHash;

    public IReadOnlyList<Rect2> ProtectedRects => protectedRects;

    private readonly StyleBoxFlat pillNormal = HudStyle.StsCard(HudStyle.StsTealDeep, HudStyle.StsBorder, 0, 0, 6, 2),
        pillSelected = HudStyle.StsCard(new Color("#1f2820f0"), HudStyle.Gold, 0, 0, 6, 2),
        pillSkip = HudStyle.StsCard(new Color("#141d23d8"), HudStyle.StsRim.Darkened(.25f), 0, 0, 6, 1),
        pillThreatDanger = HudStyle.StsCard(new Color("#2b1514eb"), HudStyle.Danger.Lightened(.08f), 0, 0, 5, 1),
        pillThreatWarn = HudStyle.StsCard(new Color("#241e12e6"), HudStyle.Gold.Lightened(.05f), 0, 0, 5, 1);

    private static readonly Regex TrailingDelta = new(@"^(?<head>.+?)\s*(?<delta>\([+\-−][^)]+\))$", RegexOptions.Compiled);
    private static readonly HashSet<string> TierLetters = new(StringComparer.OrdinalIgnoreCase) {
        "S+", "S", "A+", "A", "B+", "B", "C+", "C", "D", "D-", "F"
    };

    // Panel rows for marks that found no place beside their control.
    public string ListRows { get; private set; } = "";

    public HudMarks(Control root) {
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

    /// <summary>Map node controls along the shown route in travel order, starting at the current node when known.</summary>
    public List<Control> RouteNodes() {
        var nodes = new List<Control>();
        if (route == null) return nodes;
        if (current is { } start && map.TryGetValue(start, out var from) && GodotObject.IsInstanceValid(from)) nodes.Add(from);
        foreach (var id in route.Nodes) {
            if (id.Length == 2 && map.TryGetValue((id[0], id[1]), out var node) && GodotObject.IsInstanceValid(node)) nodes.Add(node);
        }
        return nodes;
    }

    public void SetRoute(HudRoute? path, bool preview) {
        if (ReferenceEquals(route, path) && alternative == preview) return;
        route = path;
        alternative = preview;
        dirty = true;
    }

    public void SetAllyHighlight(Control? node, string name) {
        if (ReferenceEquals(allyHighlightNode, node) && allyHighlightName == name) return;
        allyHighlightNode = node;
        allyHighlightName = name;
        dirty = true;
    }

    internal Rect2? Bounds(Control? node) {
        if (node == null || !GodotObject.IsInstanceValid(node) || !node.IsInsideTree() || !node.IsVisibleInTree()) return null;
        var viewport = node.GetViewport();
        var destination = layer.GetViewport();
        var transform = node.GetGlobalTransformWithCanvas();
        while (viewport != destination) {
            if (viewport is not SubViewport sub || sub.GetParent() is not SubViewportContainer host
                || sub.Size.X <= 0 || sub.Size.Y <= 0) return null;
            var scale = host.Stretch ? host.Size / (Vector2)sub.Size : Vector2.One;
            transform = host.GetGlobalTransformWithCanvas() * Transform2D.Identity.Scaled(scale) * sub.GetFinalTransform() * transform;
            viewport = host.GetViewport();
        }
        return layer.GetGlobalTransformWithCanvas().AffineInverse() * transform * new Rect2(Vector2.Zero, node.Size);
    }

    // Zero-hook hover check against laid-out option controls & pills for InfoHoverTooltip.
    public HoveredOption? FindHovered(Vector2 mousePos) {
        if (screen == "combat" || marks.Count == 0) return null;
        if (screen == "map" && mousePos.Y < mapTopY) return null;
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

    private static void AddRect(ref HashCode hash, Rect2? rect) {
        if (rect is not Rect2 r) { hash.Add(-1); return; }
        hash.Add((int)MathF.Round(r.Position.X));
        hash.Add((int)MathF.Round(r.Position.Y));
        hash.Add((int)MathF.Round(r.Size.X));
        hash.Add((int)MathF.Round(r.Size.Y));
    }
    private static bool IsDraggingCard() {
        try {
            var hand = NPlayerHand.Instance;
            return hand != null && GodotObject.IsInstanceValid(hand) && hand.InCardPlay;
        } catch (Exception) { return false; }
    }
    private int ComputeLayoutHash(Rect2 panel, Rect2 drawer, bool details) {
        var hash = new HashCode();
        AddRect(ref hash, new Rect2(Vector2.Zero, layer.Size));
        AddRect(ref hash, panel);
        AddRect(ref hash, drawer);
        hash.Add(details);
        if (screen == "combat") {
            hash.Add(IsDraggingCard());
            AddRect(ref hash, Bounds(allyHighlightNode));
            hash.Add(allyHighlightName);
        }
        if (!details || screen == "combat") {
            foreach (var mark in marks) AddRect(ref hash, Bounds(mark.Node));
            if (marks.Count > 0) {
                foreach (var obs in obstacles) AddRect(ref hash, Bounds(obs));
                foreach (var p in protectedNodes) AddRect(ref hash, Bounds(p));
            }
        }
        if (route != null) {
            if (current.HasValue) AddRect(ref hash, Bounds(map.GetValueOrDefault(current.Value)));
            foreach (var id in route.Nodes)
                AddRect(ref hash, id.Length == 2 ? Bounds(map.GetValueOrDefault((id[0], id[1]))) : null);
        }
        return hash.ToHashCode();
    }

    private static bool ClipSegment(ref Vector2 a, ref Vector2 b, Rect2 clip) {
        float t0 = 0f, t1 = 1f;
        var d = b - a;
        bool Check(float p, float q) {
            if (MathF.Abs(p) < 1e-6f) return q >= 0f;
            float r = q / p;
            if (p < 0f) {
                if (r > t1) return false;
                if (r > t0) t0 = r;
            } else {
                if (r < t0) return false;
                if (r < t1) t1 = r;
            }
            return true;
        }
        if (!Check(-d.X, a.X - clip.Position.X)) return false;
        if (!Check(d.X, clip.End.X - a.X)) return false;
        if (!Check(-d.Y, a.Y - clip.Position.Y)) return false;
        if (!Check(d.Y, clip.End.Y - a.Y)) return false;
        if (t1 < 1f) b = a + d * t1;
        if (t0 > 0f) a = a + d * t0;
        return true;
    }

    public void Layout(Rect2 panel, Rect2 drawer, bool details) {
        if (marks.Count == 0 && route == null && badges.Count == 0 && combatCards.Count == 0 && enemyThreatBadges.Count == 0
            && combatTarget == null && combatFocus == null && combatArc == null && previewTarget == null && previewArc == null && guardEndTurn == null
            && allyHighlight == null && allyHighlightNode == null
            && lines.Count == 0 && waypoints.Count == 0 && ring == null) {
            ListRows = "";
            dirty = false;
            return;
        }
        int layoutHash = ComputeLayoutHash(panel, drawer, details);
        if (!dirty && layoutHash == lastLayoutHash) return;
        lastLayoutHash = layoutHash;
        dirty = false;
        badges.Clear(); combatCards.Clear(); enemyThreatBadges.Clear(); protectedRects.Clear(); combatTarget = null; combatFocus = null; combatArc = null;
        previewTarget = null; previewArc = null; guardEndTurn = null; allyHighlight = null;
        lines.Clear(); waypoints.Clear(); ring = null;
        var unplaced = new List<string>();
        float topClip = screen is "map" or "shop" ? mapTopY : 0f;
        var area = new Rect2(4f, Math.Max(4f, topClip + 2f), Math.Max(0f, layer.Size.X - 8f), Math.Max(0f, layer.Size.Y - Math.Max(4f, topClip + 2f) - 4f));
        if (screen == "combat") {
            LayoutCombat(area);
            ListRows = "";
            layer.QueueRedraw();
            return;
        }

        foreach (var p in protectedNodes) {
            if (Bounds(p) is not Rect2 r || r.Size.X <= 0f || r.Size.Y <= 0f) continue;
            // Bare price labels (without a wrapping cost container) sit right beside a coin icon on their left.
            float padLeft = r.Size.X < 68f ? 22f : 6f;
            protectedRects.Add(new Rect2(r.Position.X - padLeft, r.Position.Y - 5f, r.Size.X + padLeft + 6f, r.Size.Y + 10f));
        }
        var slotHitboxes = new List<(Control Node, Rect2 Rect)>();
        if (screen == "shop") {
            var protectedSet = new HashSet<Control>(protectedNodes);
            var seenSlots = new HashSet<Control>();
            foreach (var obs in obstacles) {
                if (protectedSet.Contains(obs) || !seenSlots.Add(obs)) continue;
                if (Bounds(obs) is Rect2 r && r.Size.X > 0f && r.Size.Y > 0f) slotHitboxes.Add((obs, r));
            }
            foreach (var mark in marks) {
                if (mark.Node == null || protectedSet.Contains(mark.Node) || !seenSlots.Add(mark.Node)) continue;
                if (Bounds(mark.Node) is Rect2 r && r.Size.X > 0f && r.Size.Y > 0f) slotHitboxes.Add((mark.Node, r));
            }
            // Fallback guard: if a shop slot lacked a readable price node, still reserve the price band beneath it.
            foreach (var (_, sr) in slotHitboxes) {
                var probe = new Rect2(sr.Position.X - 8f, sr.End.Y - 24f, sr.Size.X + 16f, 64f);
                if (!protectedRects.Any(pr => pr.Intersects(probe)))
                    protectedRects.Add(new Rect2(sr.Position.X - 4f, sr.End.Y - 4f, sr.Size.X + 8f, 42f));
            }
        }

        var reserved = marks.Count > 0 && !details ? obstacles.Select(Bounds).OfType<Rect2>().ToList() : new List<Rect2>();
        if (!details) foreach (var mark in marks) {
            // Hover-only anchor marks (empty badge text) participate in hover checks without painting a pill.
            if (string.IsNullOrWhiteSpace(mark.Text)) continue;
            var hit = Bounds(mark.Node);
            if (hit == null || !hit.Value.Intersects(area)) {
                if (mark.Row != null) unplaced.Add(mark.Row);
                continue;
            }
            var h = hit.Value;
            var pill = MeasurePill(mark);
            var size = pill.Size;
            bool beside = screen is "event" or "ancient" or "rewards";
            float x = beside ? h.End.X - size.X - 10f : h.GetCenter().X - size.X * 0.5f;
            x = Math.Clamp(x, area.Position.X, Math.Max(area.Position.X, area.End.X - size.X));

            float gap = 8f;
            var below = new Rect2(x, h.End.Y + gap, size.X, size.Y);
            var above = new Rect2(x, h.Position.Y - size.Y - gap, size.X, size.Y);
            float cornerX = Math.Clamp(h.End.X - size.X - 14f, area.Position.X, Math.Max(area.Position.X, area.End.X - size.X));
            var corner = new Rect2(cornerX, h.GetCenter().Y - size.Y * 0.5f, size.X, size.Y);
            var straddle = new Rect2(x, h.Position.Y - size.Y * 0.5f, size.X, size.Y);

            Rect2? placed = null;
            if (screen == "reward") {
                // Keep all reward cards cleanly aligned on the SAME side (below) so the row never zig-zags.
                if (area.Encloses(below) && !badges.Any(b => b.Rect.Grow(2).Intersects(below))) placed = below;
                else if (area.Encloses(above) && !badges.Any(b => b.Rect.Grow(2).Intersects(above))) placed = above;
                else placed = below;
            } else if (screen == "shop") {
                // Never cover any shop price tag: prefer above / top-edge of the slot, and reject any price intersection strictly.
                float ownPriceEndY = h.End.Y;
                foreach (var pr in protectedRects) {
                    if (pr.Position.X < h.End.X && pr.End.X > h.Position.X && pr.Position.Y >= h.GetCenter().Y && pr.Position.Y <= h.End.Y + 56f)
                        ownPriceEndY = Math.Max(ownPriceEndY, pr.End.Y);
                }
                var shopAbove = new Rect2(x, h.Position.Y - size.Y - 5f, size.X, size.Y);
                var shopAboveTight = new Rect2(x, h.Position.Y - size.Y - 1f, size.X, size.Y);
                var shopTopStraddle = new Rect2(x, h.Position.Y - size.Y * 0.5f, size.X, size.Y);
                var shopTopInside = new Rect2(x, h.Position.Y + 2f, size.X, size.Y);
                var shopBelowClear = new Rect2(x, ownPriceEndY + 6f, size.X, size.Y);

                bool OverlapsPrice(Rect2 r) => protectedRects.Any(pr => pr.Intersects(r));
                bool OverlapsOtherSlot(Rect2 r) => slotHitboxes.Any(s => s.Node != mark.Node && r.Intersection(s.Rect).Area > r.Area * 0.15f);

                var shopCandidates = new (Rect2 Rect, bool AvoidOther)[] {
                    (shopAbove, true),
                    (shopAboveTight, true),
                    (shopTopStraddle, true),
                    (shopTopInside, true),
                    (shopTopStraddle, false),
                    (shopTopInside, false),
                    (shopBelowClear, true),
                };
                foreach (var (rect, avoidOther) in shopCandidates) {
                    if (!area.Encloses(rect) || rect.Intersects(panel) || rect.Intersects(drawer)
                        || badges.Any(b => b.Rect.Grow(2f).Intersects(rect))
                        || OverlapsPrice(rect)) continue;
                    if (avoidOther && OverlapsOtherSlot(rect)) continue;
                    placed = rect;
                    break;
                }
            } else {
                var candidates = beside ? new[] { corner, above, below } : new[] { below, above, straddle };
                foreach (var rect in candidates) {
                    if (!area.Encloses(rect) || rect.Intersects(panel) || rect.Intersects(drawer) ||
                        badges.Any(b => b.Rect.Grow(3).Intersects(rect))) continue;
                    if (rect != corner && rect != straddle && Blocked(rect, reserved)) continue;
                    placed = rect;
                    break;
                }
            }
            if (placed.HasValue) badges.Add(new PlacedBadge(mark, h, placed.Value, pill, beside));
            else if (mark.Row != null) unplaced.Add(mark.Row);
        }
        ListRows = string.Join("\n", unplaced);

        if (route != null) {
            var mapClip = new Rect2(0f, topClip, layer.Size.X, Math.Max(0f, layer.Size.Y - topClip));
            bool bootsJump = route.Stats?.UsesBoots == true;
            Rect2? previous = current.HasValue ? Bounds(map.GetValueOrDefault(current.Value)) : null;
            for (int i = 0; i < route.Nodes.Length; i++) {
                var id = route.Nodes[i];
                Rect2? next = id.Length == 2 ? Bounds(map.GetValueOrDefault((id[0], id[1]))) : null;
                if (next is Rect2 b) {
                    float radius = Radius(b);
                    var center = b.GetCenter();
                    bool centerVisible = mapClip.HasPoint(center);
                    if (i == 0 && centerVisible) ring = (center, radius);
                    else if (i > 0 && centerVisible) waypoints.Add((center, radius));
                    if (previous is Rect2 a) {
                        var span = center - a.GetCenter();
                        if (span.Length() > Radius(a) + radius) {
                            var dir = span.Normalized();
                            var from = a.GetCenter() + dir * Radius(a);
                            var to = center - dir * radius;
                            if (ClipSegment(ref from, ref to, mapClip)) {
                                lines.Add((from, to, i == 0 ? 4f : 2.8f, i == 0 && bootsJump));
                            }
                        }
                    }
                }
                previous = next;
            }
        }
        layer.QueueRedraw();
    }

    private PillLayout MeasurePill(Mark mark) {
        bool shopCompact = screen == "shop";
        int sizePx = shopCompact ? Math.Max(11, fontSize - 2) : Math.Max(12, fontSize - 1);
        var key = (mark.Text, mark.Tier, mark.Selected, sizePx, shopCompact);
        if (pillCache.TryGetValue(key, out var cached)) return cached;

        var tokens = TokenizePill(mark);
        var widths = new float[tokens.Length];
        float padX = shopCompact ? 12f : 16f;
        float tokenGap = shopCompact ? 6f : 7f;
        float tierPad = shopCompact ? 10f : 12f;
        float padY = shopCompact ? 6f : 9f;
        float totalW = padX;
        for (int i = 0; i < tokens.Length; i++) {
            var tok = tokens[i];
            float w;
            if (tok.IsStarIcon) {
                w = sizePx + 2f;
            } else {
                var font = tok.Bold ? HudStyle.Bold : HudStyle.Regular;
                w = font.GetStringSize(tok.Text, HorizontalAlignment.Left, -1, sizePx).X;
                if (tok.IsTier) w += tierPad;
            }
            widths[i] = w;
            totalW += w + (i > 0 ? tokenGap : 0f);
        }
        float lineH = HudStyle.Bold.GetHeight(sizePx);
        var layout = new PillLayout(tokens, widths, new Vector2(MathF.Ceiling(totalW), MathF.Ceiling(lineH + padY)));
        if (pillCache.Count >= 256) pillCache.Clear();
        return pillCache[key] = layout;
    }

    private static PillToken[] TokenizePill(Mark mark) {
        var tokens = new List<PillToken>();
        string raw = mark.Text.Trim();
        if (raw.StartsWith("★", StringComparison.Ordinal)) raw = raw[1..].TrimStart();
        var parts = raw.Split(" · ", StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        bool hasBundlePrefix = parts.Length > 0 && parts[0] is "세트" or "Bundle";
        if (mark.Selected && !hasBundlePrefix)
            tokens.Add(new PillToken("", HudStyle.Gold.Lightened(.15f), true, false, IsStarIcon: true));

        int start = 0;
        if (hasBundlePrefix) {
            tokens.Add(new PillToken(parts[0], HudStyle.Gold, true, false));
            start = 1;
        }
        string? tier = !string.IsNullOrWhiteSpace(mark.Tier) ? mark.Tier!.Trim() : null;
        if (start < parts.Length && (TierLetters.Contains(parts[start])
            || (!string.IsNullOrEmpty(tier) && string.Equals(parts[start], tier, StringComparison.OrdinalIgnoreCase)))) {
            tier ??= parts[start];
            start++;
        }
        if (!string.IsNullOrEmpty(tier))
            tokens.Add(new PillToken(tier.ToUpperInvariant(), HudStyle.TierColor(tier), true, true));

        for (int i = start; i < parts.Length; i++) {
            string p = parts[i];
            if (p.Length == 0) continue;
            var m = TrailingDelta.Match(p);
            if (m.Success) {
                string head = m.Groups["head"].Value.Trim();
                string delta = m.Groups["delta"].Value.Trim().Trim('(', ')');
                if (head.Length > 0) tokens.Add(new PillToken(head, ClassifyMetricColor(head), false, false));
                if (delta.Length > 0) tokens.Add(new PillToken(delta, HudStyle.DeltaColor(delta), true, false));
                continue;
            }
            bool isSigned = p.StartsWith('+') || p.StartsWith('-') || p.StartsWith('−');
            bool isBundle = p is "세트" or "Bundle";
            Color color = isSigned ? HudStyle.DeltaColor(p) : isBundle ? HudStyle.Gold : ClassifyMetricColor(p);
            tokens.Add(new PillToken(p, color, isSigned || isBundle, false));
        }
        if (tokens.Count == 0 && raw.Length > 0)
            tokens.Add(new PillToken(raw, HudStyle.Ink, false, false));
        return tokens.ToArray();
    }

    private static Color ClassifyMetricColor(string text) {
        if (text.StartsWith("승", StringComparison.Ordinal) || text.StartsWith("W ", StringComparison.Ordinal))
            return HudStyle.Ink;
        if (text.StartsWith("사망", StringComparison.Ordinal) || text.StartsWith("Fatal", StringComparison.Ordinal))
            return HudStyle.Danger;
        if (text.StartsWith("선택", StringComparison.Ordinal) || text.StartsWith("구매", StringComparison.Ordinal)
            || text.StartsWith("Pick", StringComparison.Ordinal) || text.StartsWith("Buy", StringComparison.Ordinal))
            return HudStyle.Muted.Lightened(.16f);
        return HudStyle.Ink;
    }

    private bool Blocked(Rect2 rect, List<Rect2> reserved) {
        if (screen == "combat") return reserved.Any(r => r.Intersects(rect));
        float covered = reserved.Sum(r => rect.Intersection(r).Area);
        return covered > rect.Area * .35f;
    }
    private static float Radius(Rect2 r) => Math.Clamp(Math.Min(r.Size.X, r.Size.Y) * .45f, 7, 64);

    private void LayoutCombat(Rect2 area) {
        Rect2? activeCard = null;
        string activeKind = "";
        Rect2? previewCard = null;
        string previewKind = "";
        foreach (var mark in marks) {
            var hit = Bounds(mark.Node);
            if (hit == null || !hit.Value.Intersects(area)) continue;
            if (mark.Note == "PREVIEW_TARGET") {
                previewTarget = hit.Value;
                continue;
            }
            if (mark.Note == "PREVIEW_CARD") {
                previewCard = hit.Value;
                previewKind = mark.Text;
                continue;
            }
            if (mark.Note == "GUARD") {
                guardEndTurn = hit.Value;
                continue;
            }
            if (mark.Note == "ENEMY_PATTERN") {
                if (!string.IsNullOrEmpty(mark.Text) && !IsDraggingCard()) {
                    int px = Math.Max(11, fontSize - 2);
                    var dim = HudStyle.Bold.GetStringSize(mark.Text, HorizontalAlignment.Left, -1, px);
                    float lineH = HudStyle.Bold.GetHeight(px);
                    float w = MathF.Ceiling(dim.X + 14f);
                    float h = MathF.Ceiling(lineH + 6f);
                    var r = hit.Value;
                    float bx = Math.Clamp(r.End.X - w * 0.45f, area.Position.X + 4f, Math.Max(area.Position.X + 4f, area.End.X - w - 4f));
                    float by = Math.Max(area.Position.Y + 4f, r.Position.Y - h - 8f);
                    var badgeRect = new Rect2(bx, by, w, h);
                    while (enemyThreatBadges.Any(existing => existing.Rect.Grow(2f).Intersects(badgeRect)) && by > area.Position.Y + 4f) {
                        by = Math.Max(area.Position.Y + 4f, by - h - 3f);
                        badgeRect = new Rect2(bx, by, w, h);
                    }
                    enemyThreatBadges.Add((badgeRect, mark.Text, mark.Selected, mark.Row ?? ""));
                }
                continue;
            }
            if (mark.Note == "FOCUS") {
                combatFocus = hit.Value;
                combatFocusText = mark.Text;
                continue;
            }
            if (mark.Target) {
                combatTarget = hit.Value;
                continue;
            }
            string kind = mark.Note ?? "";
            combatCards.Add((hit.Value, mark.Text, mark.Selected, kind));
            if (mark.Selected) {
                activeCard = hit.Value;
                activeKind = kind;
            }
        }
        if (activeCard is Rect2 card && activeKind != "END_TURN" && combatTarget is Rect2 target && !IsDraggingCard()) {
            var start = activeKind == "POTION"
                ? new Vector2(card.GetCenter().X, Math.Min(area.End.Y - 18f, card.End.Y + 26f))
                : new Vector2(card.GetCenter().X, Math.Max(area.Position.Y + 18f, card.Position.Y - 46f));
            var end = new Vector2(target.GetCenter().X, target.GetCenter().Y);
            var dir = (end - start).Normalized();
            var radius = Math.Min(target.Size.X, target.Size.Y) * 0.42f;
            combatArc = (start, end - dir * Math.Clamp(radius, 24f, 62f));
        }
        if (previewCard is Rect2 pCard && previewTarget is Rect2 pTarget && !IsDraggingCard()) {
            var start = previewKind == "POTION"
                ? new Vector2(pCard.GetCenter().X, Math.Min(area.End.Y - 18f, pCard.End.Y + 26f))
                : new Vector2(pCard.GetCenter().X, Math.Max(area.Position.Y + 18f, pCard.Position.Y - 46f));
            var end = new Vector2(pTarget.GetCenter().X, pTarget.GetCenter().Y);
            var dir = (end - start).Normalized();
            var radius = Math.Min(pTarget.Size.X, pTarget.Size.Y) * 0.42f;
            previewArc = (start, end - dir * Math.Clamp(radius, 24f, 62f));
        }
        if (allyHighlightNode != null && Bounds(allyHighlightNode) is Rect2 ah && ah.Intersects(area))
            allyHighlight = ah;
    }

    private void DrawCornerBrackets(Rect2 bounds, Color color, float grow = 6f) {
        var r = bounds.Grow(grow);
        float leg = Math.Clamp(Math.Min(r.Size.X, r.Size.Y) * 0.22f, 13f, 24f);
        var corners = new (Vector2 Corner, Vector2 A, Vector2 B)[] {
            (r.Position, r.Position + new Vector2(leg, 0), r.Position + new Vector2(0, leg)),
            (new(r.End.X, r.Position.Y), new(r.End.X - leg, r.Position.Y), new(r.End.X, r.Position.Y + leg)),
            (new(r.Position.X, r.End.Y), new(r.Position.X + leg, r.End.Y), new(r.Position.X, r.End.Y - leg)),
            (r.End, r.End + new Vector2(-leg, 0), r.End + new Vector2(0, -leg))
        };
        var shadow = new Color(0f, 0f, 0f, 0.72f);
        foreach (var (c, a, b) in corners) {
            var poly = new[] { a, c, b };
            layer.DrawPolyline(poly, shadow, 5f, true);
            layer.DrawPolyline(poly, color, 2.3f, true);
        }
    }

    private void PaintArc((Vector2 Start, Vector2 End) arc, Color lineColor, Color tipColor) {
        var p0 = arc.Start;
        var p2 = arc.End;
        var mid = (p0 + p2) * 0.5f;
        float lift = Math.Clamp(p0.DistanceTo(p2) * 0.24f, 55f, 160f);
        var p1 = new Vector2(mid.X, Math.Min(p0.Y, p2.Y) - lift);
        const int segments = 24;
        var dashShadow = new Color(0f, 0f, 0f, 0.42f);
        Vector2 Quad(float u) {
            float inv = 1f - u;
            return inv * inv * p0 + 2f * inv * u * p1 + u * u * p2;
        }
        for (int i = 0; i < segments; i += 2) {
            var a = Quad(i / (float)segments);
            var b = Quad(Math.Min(1f, (i + 1.15f) / segments));
            layer.DrawLine(a, b, dashShadow, 4.5f, true);
            layer.DrawLine(a, b, lineColor, 2.2f, true);
        }
        var tipDir = (p2 - Quad(0.92f)).Normalized();
        var perp = new Vector2(-tipDir.Y, tipDir.X);
        var tip = p2 + tipDir * 4f;
        var leftWing = tip - tipDir * 13f + perp * 7f;
        var rightWing = tip - tipDir * 13f - perp * 7f;
        layer.DrawColoredPolygon(new[] { tip + tipDir * 1.5f, leftWing - tipDir * 1.5f, rightWing - tipDir * 1.5f }, dashShadow);
        layer.DrawColoredPolygon(new[] { tip, leftWing, rightWing }, tipColor);
    }

    private void PaintCombat() {
        if (guardEndTurn is Rect2 g) {
            var amber = new Color("#e8a545cc");
            var halo = g.Grow(4f);
            layer.DrawRect(halo, new Color(0f, 0f, 0f, 0.52f), false, 4f);
            layer.DrawRect(halo, amber, false, 2f);
        }

        if (allyHighlight is Rect2 ah) {
            var gold = HudStyle.Gold.Lightened(.18f);
            DrawCornerBrackets(ah, gold, 7f);
            var footCenter = new Vector2(ah.GetCenter().X, ah.End.Y + 4f);
            float rx = Math.Clamp(ah.Size.X * 0.44f, 26f, 68f);
            float ry = Math.Clamp(rx * 0.22f, 6f, 14f);
            var oval = new Vector2[25];
            for (int i = 0; i <= 24; i++) {
                float ang = i / 24f * Mathf.Tau;
                oval[i] = footCenter + new Vector2(MathF.Cos(ang) * rx, MathF.Sin(ang) * ry);
            }
            layer.DrawPolyline(oval, new Color(gold.R, gold.G, gold.B, 0.72f), 2.4f, true);
            if (!string.IsNullOrEmpty(allyHighlightName)) {
                int nameSize = Math.Max(13, fontSize);
                var textDim = HudStyle.Bold.GetStringSize(allyHighlightName, HorizontalAlignment.Left, -1, nameSize);
                float lineH = HudStyle.Bold.GetHeight(nameSize);
                float ascent = HudStyle.Bold.GetAscent(nameSize);
                float pillW = MathF.Ceiling(textDim.X + 20f);
                float pillH = MathF.Ceiling(lineH + 10f);
                var boundsArea = new Rect2(Vector2.Zero, layer.Size).Grow(-8f);
                float px = Math.Clamp(ah.GetCenter().X - pillW * 0.5f, boundsArea.Position.X, Math.Max(boundsArea.Position.X, boundsArea.End.X - pillW));
                float py = ah.Position.Y - pillH - 12f;
                if (py < boundsArea.Position.Y) py = Math.Min(boundsArea.End.Y - pillH, ah.End.Y + 12f);
                var pillRect = new Rect2(px, py, pillW, pillH);
                layer.DrawStyleBox(pillSelected, pillRect);
                layer.DrawLine(
                    new Vector2(pillRect.Position.X + 7f, pillRect.Position.Y + 1.5f),
                    new Vector2(pillRect.End.X - 7f, pillRect.Position.Y + 1.5f),
                    HudStyle.Gold.Lightened(.3f), 1.2f, true);
                float baseY = pillRect.Position.Y + (pillH - lineH) * 0.5f + ascent;
                var pos = new Vector2(pillRect.Position.X + 10f, baseY);
                layer.DrawString(HudStyle.Bold, pos + new Vector2(1f, 1f), allyHighlightName, HorizontalAlignment.Left, -1, nameSize, new Color(0f, 0f, 0f, 0.85f));
                layer.DrawString(HudStyle.Bold, pos, allyHighlightName, HorizontalAlignment.Left, -1, nameSize, gold);
            }
        }

        if (previewTarget is Rect2 pt) {
            var cyan = HudStyle.Skill.Lightened(.18f);
            DrawCornerBrackets(pt, cyan, 6f);
        }
        if (previewArc is { } pArc) {
            var cyan = HudStyle.Skill.Lightened(.18f);
            PaintArc(pArc, new Color(cyan.R, cyan.G, cyan.B, 0.72f), cyan.Lightened(.12f));
        }

        if (combatTarget is Rect2 t) {
            var gold = HudStyle.Gold.Lightened(.12f);
            DrawCornerBrackets(t, gold, 7f);
            var footCenter = new Vector2(t.GetCenter().X, t.End.Y + 4f);
            float rx = Math.Clamp(t.Size.X * 0.44f, 26f, 68f);
            float ry = Math.Clamp(rx * 0.22f, 6f, 14f);
            var oval = new Vector2[25];
            for (int i = 0; i <= 24; i++) {
                float ang = i / 24f * Mathf.Tau;
                oval[i] = footCenter + new Vector2(MathF.Cos(ang) * rx, MathF.Sin(ang) * ry);
            }
            layer.DrawPolyline(oval, new Color(gold.R, gold.G, gold.B, 0.45f), 2f, true);
        }

        if (combatFocus is Rect2 f && combatTarget != f) {
            var tone = HudStyle.Skill.Lightened(.2f);
            // Keep the focus label beside the creature, clear of its health bar and intent.
            if (combatFocusText.Length > 0) {
                int px = Math.Max(10, fontSize - 3);
                var size = HudStyle.Bold.GetStringSize(combatFocusText, HorizontalAlignment.Left, -1, px);
                var x = f.Position.X - size.X - 6f;
                if (x < 0f) x = f.End.X + 6f;
                var pos = new Vector2(x, f.GetCenter().Y + HudStyle.Bold.GetAscent(px) / 2f);
                layer.DrawString(HudStyle.Bold, pos + new Vector2(1f, 1f), combatFocusText, HorizontalAlignment.Left, -1, px, new Color(0f, 0f, 0f, 0.85f));
                layer.DrawString(HudStyle.Bold, pos, combatFocusText, HorizontalAlignment.Left, -1, px, tone);
            }
        }

        if (combatArc is { } arc) {
            PaintArc(arc, new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.68f), HudStyle.Gold.Lightened(.12f));
        }

        if (enemyThreatBadges.Count > 0) {
            int px = Math.Max(11, fontSize - 2);
            float lineH = HudStyle.Bold.GetHeight(px);
            float ascent = HudStyle.Bold.GetAscent(px);
            var shadow = new Color(0f, 0f, 0f, 0.85f);
            foreach (var (rect, text, highDanger, _) in enemyThreatBadges) {
                var rim = highDanger ? HudStyle.Danger.Lightened(.08f) : HudStyle.Gold.Lightened(.05f);
                layer.DrawStyleBox(highDanger ? pillThreatDanger : pillThreatWarn, rect);
                float baseY = rect.Position.Y + (rect.Size.Y - lineH) * 0.5f + ascent;
                var pos = new Vector2(rect.Position.X + 7f, baseY);
                layer.DrawString(HudStyle.Bold, pos + new Vector2(1f, 1f), text, HorizontalAlignment.Left, -1, px, shadow);
                layer.DrawString(HudStyle.Bold, pos, text, HorizontalAlignment.Left, -1, px, highDanger ? rim.Lightened(.22f) : HudStyle.Ink);
            }
        }

        // Pre-layout hand role pills with horizontal collision avoidance so 8-10 card hands stay legible
        var rolePills = new List<(Rect2 Card, string Label, bool Active, string Kind, bool Potion, Rect2 PillRect, Color Fill, Color Rim, Color Ink, int TextSize, float LineH, float Ascent, bool HasStar)>();
        foreach (var (card, label, active, kind) in combatCards) {
            bool endTurn = kind == "END_TURN";
            bool potion = kind == "POTION" || card.Position.Y < 96f;
            float cx = card.GetCenter().X;
            if (endTurn || potion) {
                var halo = card.Grow(5f);
                layer.DrawRect(halo, new Color(0f, 0f, 0f, 0.65f), false, 4.5f);
                layer.DrawRect(halo, active ? HudStyle.Gold.Lightened(.12f) : HudStyle.Gold.Darkened(.15f), false, active ? 2.2f : 1.6f);
            } else if (active) {
                float barW = Math.Clamp(card.Size.X * 0.62f, 34f, 92f);
                var yBar = card.Position.Y - 3f;
                layer.DrawLine(new Vector2(cx - barW * 0.5f, yBar), new Vector2(cx + barW * 0.5f, yBar),
                    new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.85f), 3f, true);
            }

            if (label.Length > 1 && !endTurn && !int.TryParse(label, out _)) {
                bool isHold = kind == "ROLE_HOLD";
                bool isDefend = kind == "ROLE_DEFEND";
                bool isOpener = kind == "ROLE_OPENER";
                bool isFinisher = kind == "ROLE_FINISHER";
                Color rim = active ? HudStyle.Gold.Lightened(.15f)
                    : isOpener ? HudStyle.Skill.Lightened(.12f)
                    : isDefend ? HudStyle.Block.Lightened(.12f)
                    : isFinisher ? HudStyle.Danger.Lightened(.22f)
                    : isHold ? HudStyle.StsRim.Darkened(.2f)
                    : new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.68f);
                Color fill = active ? new Color("#2b2114f2")
                    : isHold ? new Color("#101a21cc")
                    : new Color("#14222be8");
                Color ink = active ? HudStyle.Gold.Lightened(.22f)
                    : isHold ? HudStyle.Muted
                    : isOpener ? HudStyle.Skill.Lightened(.25f)
                    : isDefend ? HudStyle.Block.Lightened(.22f)
                    : isFinisher ? HudStyle.Gold.Lightened(.12f)
                    : HudStyle.Ink;

                int textSize = active ? Math.Max(12, fontSize - 1) : Math.Max(11, fontSize - 2);
                var textDim = HudStyle.Bold.GetStringSize(label, HorizontalAlignment.Left, -1, textSize);
                float lineH = HudStyle.Bold.GetHeight(textSize);
                float ascent = HudStyle.Bold.GetAscent(textSize);
                bool hasStar = active && HudIcons.PickStar != null;
                float starW = hasStar ? textSize + 4f : 0f;
                float pillW = MathF.Ceiling(textDim.X + starW + 16f);
                float pillH = MathF.Ceiling(lineH + 7f);
                float py = potion
                    ? card.End.Y + 10f
                    : Math.Max(8f, card.Position.Y - (active ? 16f : 10f) - pillH);
                var pillRect = new Rect2(cx - pillW * 0.5f, py, pillW, pillH);
                rolePills.Add((card, label, active, kind, potion, pillRect, fill, rim, ink, textSize, lineH, ascent, hasStar));
                continue;
            }

            float radius = active ? 14f : 11f;
            Vector2 center;
            if (potion) {
                center = new Vector2(cx, card.End.Y + radius + 10f);
            } else if (endTurn) {
                // Place the End Turn recommendation marker to the LEFT of the relocated button so the
                // discard/exhaust tracker directly above it does not need extra vertical headroom.
                center = new Vector2(Math.Max(radius + 6f, card.Position.X - radius - 12f), card.GetCenter().Y);
            } else {
                center = new Vector2(cx, Math.Max(radius + 6f, card.Position.Y - radius - (active ? 14f : 8f)));
            }
            var cFill = active ? new Color("#2b2114eb") : new Color("#14222bcc");
            var cRim = active ? HudStyle.Gold.Lightened(.15f) : new Color(HudStyle.Gold.R, HudStyle.Gold.G, HudStyle.Gold.B, 0.62f);
            var cInk = active ? HudStyle.Gold.Lightened(.25f) : new Color(HudStyle.Ink.R, HudStyle.Ink.G, HudStyle.Ink.B, 0.82f);

            if (active) {
                var tri = potion
                    ? new[] {
                        center + new Vector2(-6f, -(radius - 1f)),
                        center + new Vector2(6f, -(radius - 1f)),
                        center + new Vector2(0f, -(radius + 9f))
                    }
                    : endTurn
                    ? new[] {
                        center + new Vector2(radius - 1f, -6f),
                        center + new Vector2(radius - 1f, 6f),
                        center + new Vector2(radius + 9f, 0f)
                    }
                    : new[] {
                        center + new Vector2(-6f, radius - 1f),
                        center + new Vector2(6f, radius - 1f),
                        center + new Vector2(0f, radius + 9f)
                    };
                var shadowTri = endTurn
                    ? new[] { tri[0] + new Vector2(0, -1.5f), tri[1] + new Vector2(0, 1.5f), tri[2] + new Vector2(2f, 0) }
                    : new[] { tri[0] + new Vector2(-1.5f, 0), tri[1] + new Vector2(1.5f, 0), tri[2] + new Vector2(0, potion ? -2f : 2f) };
                layer.DrawColoredPolygon(shadowTri, new Color(0, 0, 0, 0.72f));
                layer.DrawColoredPolygon(tri, cRim);
            }

            layer.DrawCircle(center, radius + 2f, new Color(0, 0, 0, 0.72f));
            layer.DrawCircle(center, radius, cFill);
            layer.DrawArc(center, radius, 0, Mathf.Tau, 28, cRim, active ? 2.2f : 1.5f, true);

            int cTextSize = active ? Math.Max(13, fontSize) : Math.Max(11, fontSize - 2);
            var cTextDim = HudStyle.Bold.GetStringSize(label, HorizontalAlignment.Center, -1, cTextSize);
            var cBaseline = center + new Vector2(-cTextDim.X * 0.5f, cTextDim.Y * 0.28f);
            layer.DrawString(HudStyle.Bold, cBaseline + new Vector2(1, 1), label, HorizontalAlignment.Left, -1, cTextSize, new Color(0, 0, 0, 0.8f));
            layer.DrawString(HudStyle.Bold, cBaseline, label, HorizontalAlignment.Left, -1, cTextSize, cInk);
        }

        // Resolve horizontal overlaps between adjacent hand role pills
        rolePills.Sort((a, b) => a.PillRect.Position.X.CompareTo(b.PillRect.Position.X));
        for (int pass = 0; pass < 3; pass++) {
            for (int i = 1; i < rolePills.Count; i++) {
                var prev = rolePills[i - 1];
                var cur = rolePills[i];
                if (prev.Potion != cur.Potion || Math.Abs(prev.PillRect.Position.Y - cur.PillRect.Position.Y) > 22f) continue;
                float overlap = prev.PillRect.End.X + 4f - cur.PillRect.Position.X;
                if (overlap > 0f) {
                    float shift = overlap * 0.5f;
                    rolePills[i - 1] = prev with { PillRect = new Rect2(prev.PillRect.Position.X - shift, prev.PillRect.Position.Y, prev.PillRect.Size.X, prev.PillRect.Size.Y) };
                    rolePills[i] = cur with { PillRect = new Rect2(cur.PillRect.Position.X + shift, cur.PillRect.Position.Y, cur.PillRect.Size.X, cur.PillRect.Size.Y) };
                }
            }
        }
        foreach (var rp in rolePills) {
            float cx = rp.Card.GetCenter().X;
            var pillRect = rp.PillRect;
            if (rp.Active) {
                float triX = Math.Clamp(cx, pillRect.Position.X + 10f, pillRect.End.X - 10f);
                var tri = rp.Potion
                    ? new[] { new Vector2(triX - 5f, pillRect.Position.Y), new Vector2(triX + 5f, pillRect.Position.Y), new Vector2(triX, pillRect.Position.Y - 7f) }
                    : new[] { new Vector2(triX - 5f, pillRect.End.Y), new Vector2(triX + 5f, pillRect.End.Y), new Vector2(triX, pillRect.End.Y + 7f) };
                layer.DrawColoredPolygon(tri, rp.Rim);
            }
            var boxStyle = HudStyle.StsCard(rp.Fill, rp.Rim, 0, 0, 5, rp.Active ? 2 : 1);
            layer.DrawStyleBox(boxStyle, pillRect);
            float tx = pillRect.Position.X + 8f;
            if (rp.HasStar && HudIcons.Safe(HudIcons.PickStar) is { } starTex) {
                float isz = rp.TextSize;
                float iy = pillRect.Position.Y + (pillRect.Size.Y - isz) * 0.5f;
                try { layer.DrawTextureRect(starTex, new Rect2(tx, iy, isz, isz), false); } catch (ObjectDisposedException) { }
                tx += isz + 4f;
            }
            float baseY = pillRect.Position.Y + (pillRect.Size.Y - rp.LineH) * 0.5f + rp.Ascent;
            var pos = new Vector2(tx, baseY);
            layer.DrawString(HudStyle.Bold, pos + new Vector2(1, 1), rp.Label, HorizontalAlignment.Left, -1, rp.TextSize, new Color(0, 0, 0, 0.82f));
            layer.DrawString(HudStyle.Bold, pos, rp.Label, HorizontalAlignment.Left, -1, rp.TextSize, rp.Ink);
        }
    }

    private void Paint() {
        if (screen == "combat") {
            PaintCombat();
            return;
        }

        // Map route lines + directional chevrons + waypoint halos + starting ring
        var pathColor = alternative ? HudStyle.Skill : HudStyle.Gold.Lightened(.1f);
        var pathShadow = new Color(0f, 0f, 0f, 0.72f);
        foreach (var l in lines) {
            if (l.Dashed) {
                float dist = l.From.DistanceTo(l.To);
                int dashes = Math.Max(3, (int)(dist / 16f));
                for (int d = 0; d < dashes; d += 2) {
                    float t0 = d / (float)dashes;
                    float t1 = Math.Min(1f, (d + 1.15f) / dashes);
                    var a = l.From.Lerp(l.To, t0);
                    var b = l.From.Lerp(l.To, t1);
                    layer.DrawLine(a, b, pathShadow, l.Width + 2.8f, true);
                    layer.DrawLine(a, b, pathColor, l.Width, true);
                }
            } else {
                layer.DrawLine(l.From, l.To, pathShadow, l.Width + 3f, true);
                layer.DrawLine(l.From, l.To, pathColor, l.Width, true);
            }
            if (l.From.DistanceTo(l.To) > 28f) {
                var mid = (l.From + l.To) * 0.5f;
                var dir = (l.To - l.From).Normalized();
                var perp = new Vector2(-dir.Y, dir.X);
                var tip = mid + dir * 5f;
                var a = mid - dir * 4f + perp * 5.5f;
                var b = mid - dir * 4f - perp * 5.5f;
                layer.DrawPolyline(new[] { a, tip, b }, pathShadow, 4.2f, true);
                layer.DrawPolyline(new[] { a, tip, b }, pathColor, 2f, true);
            }
        }
        var waypointColor = new Color(pathColor.R, pathColor.G, pathColor.B, 0.72f);
        var waypointShadow = new Color(0f, 0f, 0f, 0.52f);
        foreach (var wp in waypoints) {
            layer.DrawArc(wp.Center, wp.Radius + 1f, 0, Mathf.Tau, 36, waypointShadow, 4f, true);
            layer.DrawArc(wp.Center, wp.Radius + 1f, 0, Mathf.Tau, 36, waypointColor, 2f, true);
        }
        if (ring is { } r) {
            layer.DrawArc(r.Center, r.Radius + 1f, 0, Mathf.Tau, 48, pathShadow, 6f, true);
            layer.DrawArc(r.Center, r.Radius + 1f, 0, Mathf.Tau, 48, pathColor, 3f, true);
        }

        bool shopCompact = screen == "shop";
        int sizePx = shopCompact ? Math.Max(11, fontSize - 2) : Math.Max(12, fontSize - 1);
        float padHalf = shopCompact ? 6f : 8f;
        float tokenGap = shopCompact ? 6f : 7f;
        float tierHalf = shopCompact ? 5f : 6f;
        float ascent = HudStyle.Bold.GetAscent(sizePx);
        float textH = HudStyle.Bold.GetHeight(sizePx);
        foreach (var b in badges) {
            // Recommended highlight: gold corner brackets on card/slot/rest screens, gold left bar on stacked buttons.
            // On map screens, the circular route ring already highlights the start cleanly without square brackets clashing.
            if (b.Mark.Selected && screen != "map") {
                var gold = HudStyle.Gold.Lightened(.12f);
                if (b.Beside) {
                    var leftBar = new Rect2(b.Hit.Position.X - 2f, b.Hit.Position.Y + 3f, 4f, Math.Max(8f, b.Hit.Size.Y - 6f));
                    layer.DrawRect(leftBar.Grow(1f), new Color(0, 0, 0, 0.65f));
                    layer.DrawRect(leftBar, gold);
                } else {
                    DrawCornerBrackets(b.Hit, gold, 5f);
                }
            }

            var style = b.Mark.Selected ? pillSelected : b.Mark.Skip ? pillSkip : pillNormal;
            layer.DrawStyleBox(style, b.Rect);

            // Subtle gold top rim sheen on recommended pill
            if (b.Mark.Selected) {
                layer.DrawLine(
                    new Vector2(b.Rect.Position.X + 7f, b.Rect.Position.Y + 1.5f),
                    new Vector2(b.Rect.End.X - 7f, b.Rect.Position.Y + 1.5f),
                    HudStyle.Gold.Lightened(.3f), 1.2f, true);
            }

            float x = b.Rect.Position.X + padHalf;
            float baseY = b.Rect.Position.Y + (b.Rect.Size.Y - textH) * 0.5f + ascent;
            var shadow = new Color(0f, 0f, 0f, 0.85f);
            for (int i = 0; i < b.Pill.Tokens.Length; i++) {
                var tok = b.Pill.Tokens[i];
                float w = b.Pill.Widths[i];
                var font = tok.Bold ? HudStyle.Bold : HudStyle.Regular;
                if (tok.IsStarIcon && HudIcons.Safe(HudIcons.PickStar) is { } starTex) {
                    float isz = sizePx + 1f;
                    float iy = b.Rect.Position.Y + (b.Rect.Size.Y - isz) * 0.5f;
                    try { layer.DrawTextureRect(starTex, new Rect2(x, iy, isz, isz), false); } catch (ObjectDisposedException) { }
                } else if (tok.IsTier) {
                    var tagRect = new Rect2(x, b.Rect.Position.Y + 3f, w, b.Rect.Size.Y - 6f);
                    var tagFill = new Color(tok.Color.R, tok.Color.G, tok.Color.B, 0.22f);
                    layer.DrawRect(tagRect, tagFill);
                    layer.DrawRect(tagRect, tok.Color.Darkened(.12f), false, 1.2f);
                    float tx = x + tierHalf;
                    layer.DrawString(font, new Vector2(tx + 1f, baseY + 1f), tok.Text, HorizontalAlignment.Left, -1, sizePx, shadow);
                    layer.DrawString(font, new Vector2(tx, baseY), tok.Text, HorizontalAlignment.Left, -1, sizePx, tok.Color);
                } else {
                    layer.DrawString(font, new Vector2(x + 1f, baseY + 1f), tok.Text, HorizontalAlignment.Left, -1, sizePx, shadow);
                    layer.DrawString(font, new Vector2(x, baseY), tok.Text, HorizontalAlignment.Left, -1, sizePx, tok.Color);
                }
                x += w + tokenGap;
            }
        }
    }
}
