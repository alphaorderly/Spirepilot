using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using Godot;
using MegaCrit.Sts2.Core.Nodes.Combat;

namespace SpireVisorBridge;

// Store game controls only on the game thread. Reproject on draw, including
// while cards tween or the map scrolls between the bridge's semantic samples.
internal sealed partial class HudMarks {
    internal record Mark(Control? Node, string Text, bool Selected, string? Note = null, bool Target = false, bool Skip = false,
        string? Row = null, string? Tier = null, string? HoverTitle = null, string? HoverBody = null, string? OptionKey = null,
        string? Crest = null);
    internal sealed record HoveredOption(Control Anchor, string Title, string Badge, string Body, Color Accent, string? OptionKey);

    private sealed record PillToken(string Text, Color Color, bool Bold, bool IsTier, bool IsStarIcon = false);
    private sealed record PillLayout(PillToken[] Tokens, float[] Widths, Vector2 Size);
    private sealed record PlacedBadge(Mark Mark, Rect2 Hit, Rect2 Rect, PillLayout Pill, bool Beside);
    private sealed record PlacedCrest(Rect2 Rect, string Text, bool HasStar);

    private readonly Control auraClip = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly List<(ColorRect Rect, ShaderMaterial Mat)> auraPool = new();
    private readonly List<Rect2> auraTargets = new();
    private readonly List<PlacedCrest> crests = new();
    private static Shader? cardAuraShader;
    private static bool cardAuraShaderAttempted;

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

    private readonly StyleBox pillNormal = HudSkins.PillSlate(0, 0, 0.96f),
        pillSelected = HudSkins.PillGold(0, 0, 0.98f),
        pillSkip = HudSkins.OctaChip(new Color("#141e25dd"), 0, 0),
        pillThreatDanger = HudSkins.PillDanger(0, 0, 0.96f),
        pillThreatWarn = HudSkins.PillGold(0, 0, 0.94f);

    private static readonly Regex TrailingDelta = new(@"^(?<head>.+?)\s*(?<delta>\([+\-−][^)]+\))$", RegexOptions.Compiled);
    private static readonly HashSet<string> TierLetters = new(StringComparer.OrdinalIgnoreCase) {
        "S+", "S", "A+", "A", "B+", "B", "C+", "C", "D", "D-", "F"
    };

    // Panel rows for marks that found no place beside their control.
    public string ListRows { get; private set; } = "";

    public HudMarks(Control root) {
        root.AddChild(auraClip);
        root.AddChild(layer);
        layer.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        layer.Draw += Paint;
    }

    private static Shader? GetCardAuraShader() {
        if (cardAuraShaderAttempted) return cardAuraShader;
        cardAuraShaderAttempted = true;
        try {
            cardAuraShader = new Shader {
                Code = """
shader_type canvas_item;

uniform vec2 rect_size = vec2(260.0, 360.0);
uniform float pad = 22.0;
uniform float corner_radius = 16.0;
uniform vec4 core_color : source_color = vec4(1.0, 0.90, 0.58, 1.0);
uniform vec4 glow_color : source_color = vec4(0.91, 0.65, 0.22, 1.0);
uniform float pulse_speed = 2.15;

float sd_round_box(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void fragment() {
    vec2 total = rect_size + vec2(pad * 2.0);
    vec2 px = UV * total - total * 0.5;
    vec2 half_box = rect_size * 0.5;
    float d = sd_round_box(px, half_box, corner_radius);

    if (d < -1.4) {
        COLOR = vec4(0.0);
    } else {
        float angle = atan(px.y, px.x);
        float pulse = 0.82 + 0.18 * sin(TIME * pulse_speed);
        float sheen = 0.5 + 0.5 * sin(angle * 2.0 - TIME * 1.35);
        float sheen2 = 0.5 + 0.5 * cos(angle * 3.0 + TIME * 0.85);

        float outer_t = max(d, 0.0);
        float halo = exp(-outer_t * (3.2 / max(pad, 1.0))) * (0.46 + 0.18 * sheen) * pulse;
        float edge_fade = 1.0 - smoothstep(pad * 0.66, pad, outer_t);
        halo *= edge_fade;

        float rim = (1.0 - smoothstep(0.0, 2.6, abs(d - 0.5))) * (0.85 + 0.15 * sheen2);
        float shadow = (1.0 - smoothstep(0.0, 3.0, abs(d - 2.5))) * 0.34;

        vec3 col = mix(glow_color.rgb, core_color.rgb, clamp(rim * 0.78 + sheen * 0.24, 0.0, 1.0));
        float alpha = clamp(halo + rim * 0.90, 0.0, 1.0);
        col = mix(vec3(0.05, 0.04, 0.03), col, clamp(alpha / max(alpha + shadow * (1.0 - rim), 0.001), 0.0, 1.0));
        float final_alpha = clamp(alpha + shadow * 0.42 * edge_fade, 0.0, 0.96);
        COLOR = vec4(col, final_alpha);
    }
}
"""
            };
        } catch (Exception) {
            cardAuraShader = null;
        }
        return cardAuraShader;
    }

    private void SyncAuras(float clipTop) {
        if (!GodotObject.IsInstanceValid(auraClip)) return;
        var shader = auraTargets.Count > 0 ? GetCardAuraShader() : null;
        if (shader == null || auraTargets.Count == 0) {
            auraClip.Visible = false;
            for (int i = 0; i < auraPool.Count; i++) {
                if (GodotObject.IsInstanceValid(auraPool[i].Rect)) auraPool[i].Rect.Visible = false;
            }
            return;
        }

        bool clipped = screen is "upgrade" or "selection" && clipTop > 0f;
        auraClip.ClipContents = clipped;
        auraClip.Position = clipped ? new Vector2(0f, clipTop) : Vector2.Zero;
        auraClip.Size = clipped
            ? new Vector2(layer.Size.X, Math.Max(0f, layer.Size.Y - clipTop))
            : layer.Size;
        auraClip.Visible = true;

        for (int i = 0; i < auraTargets.Count; i++) {
            if (i >= auraPool.Count) {
                var mat = new ShaderMaterial { Shader = shader };
                var rect = new ColorRect {
                    MouseFilter = Control.MouseFilterEnum.Ignore,
                    Color = Colors.White,
                    Material = mat
                };
                auraClip.AddChild(rect);
                auraPool.Add((rect, mat));
            }
            var (node, matRef) = auraPool[i];
            if (!GodotObject.IsInstanceValid(node)) continue;
            var card = auraTargets[i];
            float pad = card.Size.Y >= 120f ? 22f : 14f;
            float radius = Math.Clamp(Math.Min(card.Size.X, card.Size.Y) * 0.065f, 6f, 16f);
            node.Position = card.Position - new Vector2(pad, pad) - auraClip.Position;
            node.Size = card.Size + new Vector2(pad * 2f, pad * 2f);
            matRef.SetShaderParameter("rect_size", card.Size);
            matRef.SetShaderParameter("pad", pad);
            matRef.SetShaderParameter("corner_radius", radius);
            node.Visible = true;
        }
        for (int i = auraTargets.Count; i < auraPool.Count; i++) {
            if (GodotObject.IsInstanceValid(auraPool[i].Rect)) auraPool[i].Rect.Visible = false;
        }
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

    private readonly Dictionary<(Color Fill, Color Rim, int Border), StyleBox> pillStyleCache = new();

    private StyleBox GetPillStyle(Color fill, Color rim, int border) {
        var key = (fill, rim, border);
        if (!pillStyleCache.TryGetValue(key, out var style)) {
            bool isGold = rim.R > 0.78f && rim.G > 0.60f;
            bool isDanger = rim.R > 0.78f && rim.G < 0.60f;
            style = isDanger ? HudSkins.PillDanger(0, 0, 0.96f)
                : isGold ? HudSkins.PillGold(0, 0, 0.98f)
                : HudSkins.PillSlate(0, 0, 0.95f);
            pillStyleCache[key] = style;
        }
        return style;
    }

    internal Rect2? Bounds(Control? node) {
        if (node == null || !GodotObject.IsInstanceValid(node) || !node.IsInsideTree() || !node.IsVisibleInTree()) return null;
        if (!GodotObject.IsInstanceValid(layer) || !layer.IsInsideTree()) return null;
        var viewport = node.GetViewport();
        var destination = layer.GetViewport();
        if (viewport == null || destination == null) return null;
        var transform = node.GetGlobalTransformWithCanvas();
        while (viewport != destination) {
            if (viewport is not SubViewport sub || sub.GetParent() is not SubViewportContainer host
                || sub.Size.X <= 0 || sub.Size.Y <= 0) return null;
            var scale = host.Stretch ? host.Size / (Vector2)sub.Size : Vector2.One;
            transform = host.GetGlobalTransformWithCanvas() * Transform2D.Identity.Scaled(scale) * sub.GetFinalTransform() * transform;
            viewport = host.GetViewport();
        }
        if (!LayoutMath.TryAffineInverse(layer.GetGlobalTransformWithCanvas(), out var layerInv)) return null;
        return layerInv * transform * new Rect2(Vector2.Zero, node.Size);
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
        if (marks.Count == 0 && route == null && badges.Count == 0 && crests.Count == 0 && auraTargets.Count == 0
            && combatCards.Count == 0 && enemyThreatBadges.Count == 0
            && combatTarget == null && combatFocus == null && combatArc == null && previewTarget == null && previewArc == null && guardEndTurn == null
            && allyHighlight == null && allyHighlightNode == null
            && lines.Count == 0 && waypoints.Count == 0 && ring == null) {
            ListRows = "";
            SyncAuras(0f);
            dirty = false;
            return;
        }
        int layoutHash = ComputeLayoutHash(panel, drawer, details);
        if (!dirty && layoutHash == lastLayoutHash) return;
        lastLayoutHash = layoutHash;
        dirty = false;
        badges.Clear(); crests.Clear(); auraTargets.Clear(); combatCards.Clear(); enemyThreatBadges.Clear(); protectedRects.Clear(); combatTarget = null; combatFocus = null; combatArc = null;
        previewTarget = null; previewArc = null; guardEndTurn = null; allyHighlight = null;
        lines.Clear(); waypoints.Clear(); ring = null;
        var unplaced = new List<string>();
        float topClip = screen is "map" or "shop" or "upgrade" or "selection" ? mapTopY : 0f;
        var area = new Rect2(4f, Math.Max(4f, topClip + 2f), Math.Max(0f, layer.Size.X - 8f), Math.Max(0f, layer.Size.Y - Math.Max(4f, topClip + 2f) - 4f));
        if (screen == "combat") {
            SyncAuras(0f);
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
            if (hit == null || !hit.Value.Intersects(area)
                || (screen is "upgrade" or "selection" && !area.HasPoint(hit.Value.GetCenter()))) {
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
            if (placed.HasValue) {
                var placedBadge = new PlacedBadge(mark, h, placed.Value, pill, beside);
                badges.Add(placedBadge);
                if (mark.Selected && screen != "map" && !beside && h.Size.X > 12f && h.Size.Y > 12f) {
                    auraTargets.Add(h);
                    if (!mark.Skip && !string.IsNullOrWhiteSpace(mark.Crest) && h.Size.Y >= 120f) {
                        int crestPx = Math.Max(12, fontSize - 1);
                        bool hasStar = HudIcons.Safe(HudIcons.PickStar) != null;
                        var textDim = HudStyle.Bold.GetStringSize(mark.Crest!, HorizontalAlignment.Left, -1, crestPx);
                        float contentW = textDim.X + (hasStar ? crestPx + 5f : 0f);
                        float cw = Math.Clamp(Math.Max(contentW + 64f, h.Size.X * 0.62f), 124f, Math.Min(212f, h.Size.X * 0.96f));
                        float ch = Math.Clamp(cw / 4.8f, 28f, 38f);
                        float cx = Math.Clamp(h.GetCenter().X - cw * 0.5f, area.Position.X, Math.Max(area.Position.X, area.End.X - cw));
                        float cy = h.Position.Y - ch * 0.78f;
                        var crestRect = new Rect2(cx, cy, cw, ch);
                        if (area.Encloses(crestRect) && !crestRect.Intersects(panel) && !crestRect.Intersects(drawer)
                            && !crestRect.Intersects(placed.Value) && !crests.Any(c => c.Rect.Grow(2f).Intersects(crestRect))) {
                            crests.Add(new PlacedCrest(crestRect, mark.Crest!, hasStar));
                        }
                    }
                }
            }
            else if (mark.Row != null) unplaced.Add(mark.Row);
        }
        ListRows = string.Join("\n", unplaced);
        SyncAuras(topClip);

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
        // Extra horizontal margin keeps text cleanly inside the 3-slice hexagonal plaque bevel tips.
        float padX = shopCompact ? 20f : 28f;
        float tokenGap = shopCompact ? 7f : 10f;
        float tierPad = shopCompact ? 11f : 13f;
        float padY = shopCompact ? 7f : 10f;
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
        float padHalf = shopCompact ? 10f : 14f;
        float tokenGap = shopCompact ? 7f : 10f;
        float tierHalf = shopCompact ? 5.5f : 6.5f;
        float ascent = HudStyle.Bold.GetAscent(sizePx);
        float textH = HudStyle.Bold.GetHeight(sizePx);
        bool shaderFallback = cardAuraShader == null;

        foreach (var b in badges) {
            if (b.Mark.Selected && screen != "map") {
                var gold = HudStyle.Gold.Lightened(.12f);
                if (b.Beside) {
                    DrawSideCrestBar(b.Hit, gold);
                } else if (shaderFallback) {
                    var hitRect = screen is "upgrade" or "selection" && mapTopY > 0f
                        ? b.Hit.Intersection(new Rect2(0f, mapTopY, layer.Size.X, Math.Max(0f, layer.Size.Y - mapTopY)))
                        : b.Hit;
                    if (hitRect.Size.X > 8f && hitRect.Size.Y > 8f)
                        DrawFallbackCardHalo(hitRect, gold);
                }
            }

            DrawStatPlaque(b.Rect, b.Mark.Selected, b.Mark.Skip);

            float x = b.Rect.Position.X + padHalf;
            float baseY = b.Rect.Position.Y + (b.Rect.Size.Y - textH) * 0.5f + ascent;
            float centerY = b.Rect.GetCenter().Y;
            var shadow = new Color(0f, 0f, 0f, 0.85f);
            for (int i = 0; i < b.Pill.Tokens.Length; i++) {
                var tok = b.Pill.Tokens[i];
                float w = b.Pill.Widths[i];
                if (i > 0 && !tok.IsStarIcon && !tok.IsTier && !b.Pill.Tokens[i - 1].IsStarIcon && !b.Pill.Tokens[i - 1].IsTier) {
                    DrawDiamondPip(new Vector2(x - tokenGap * 0.5f, centerY), 2.1f,
                        b.Mark.Selected ? HudStyle.Gold.Darkened(.12f) : HudStyle.StsRim.Lightened(.18f));
                }
                var font = tok.Bold ? HudStyle.Bold : HudStyle.Regular;
                if (tok.IsStarIcon && HudIcons.Safe(HudIcons.PickStar) is { } starTex) {
                    float isz = sizePx + 1f;
                    float iy = b.Rect.Position.Y + (b.Rect.Size.Y - isz) * 0.5f;
                    try { layer.DrawTextureRect(starTex, new Rect2(x, iy, isz, isz), false); } catch (ObjectDisposedException) { }
                } else if (tok.IsTier) {
                    var tagRect = new Rect2(x, b.Rect.Position.Y + 3.5f, w, b.Rect.Size.Y - 7f);
                    DrawTierMedallion(tagRect, tok.Color);
                    float tx = x + tierHalf;
                    layer.DrawString(font, new Vector2(tx + 1f, baseY + 1f), tok.Text, HorizontalAlignment.Left, -1, sizePx, shadow);
                    layer.DrawString(font, new Vector2(tx, baseY), tok.Text, HorizontalAlignment.Left, -1, sizePx, tok.Color.Lightened(.12f));
                } else {
                    layer.DrawString(font, new Vector2(x + 1f, baseY + 1f), tok.Text, HorizontalAlignment.Left, -1, sizePx, shadow);
                    layer.DrawString(font, new Vector2(x, baseY), tok.Text, HorizontalAlignment.Left, -1, sizePx, tok.Color);
                }
                x += w + tokenGap;
            }
        }

        foreach (var crest in crests) {
            DrawTopPickRibbon(crest);
        }
    }

    private void DrawStatPlaque(Rect2 rect, bool selected, bool skip) {
        var tex = selected ? HudSkins.CombatEndTurnGoldTex : HudSkins.CombatEndTurnSlateTex;
        if (HudIcons.Safe(tex) != null) {
            var shadowRect = new Rect2(rect.Position + new Vector2(0f, 2.2f), rect.Size);
            HudSkins.DrawHorizontal3Slice(layer, tex, shadowRect, 34f, 34f, new Color(0f, 0f, 0f, 0.50f));
            var tint = selected
                ? new Color(1.04f, 1.01f, 0.96f, 0.98f)
                : skip
                    ? new Color(0.76f, 0.80f, 0.84f, 0.88f)
                    : new Color(0.95f, 0.98f, 1.01f, 0.95f);
            HudSkins.DrawHorizontal3Slice(layer, tex, rect, 34f, 34f, tint);
            if (selected) {
                DrawDiamondPip(new Vector2(rect.GetCenter().X, rect.Position.Y + 1.5f), 2.8f, HudStyle.Gold.Lightened(.28f));
            }
            return;
        }
        var style = selected ? pillSelected : skip ? pillSkip : pillNormal;
        layer.DrawStyleBox(style, rect);
    }

    private void DrawTierMedallion(Rect2 rect, Color tierColor) {
        float c = Math.Min(4.5f, Math.Min(rect.Size.X, rect.Size.Y) * 0.28f);
        var pts = new[] {
            new Vector2(rect.Position.X + c, rect.Position.Y),
            new Vector2(rect.End.X - c, rect.Position.Y),
            new Vector2(rect.End.X, rect.Position.Y + c),
            new Vector2(rect.End.X, rect.End.Y - c),
            new Vector2(rect.End.X - c, rect.End.Y),
            new Vector2(rect.Position.X + c, rect.End.Y),
            new Vector2(rect.Position.X, rect.End.Y - c),
            new Vector2(rect.Position.X, rect.Position.Y + c),
            new Vector2(rect.Position.X + c, rect.Position.Y)
        };
        var poly = pts[..8];
        layer.DrawColoredPolygon(poly, new Color(0.05f, 0.09f, 0.11f, 0.90f));
        layer.DrawColoredPolygon(poly, new Color(tierColor.R, tierColor.G, tierColor.B, 0.24f));
        layer.DrawPolyline(pts, new Color(0f, 0f, 0f, 0.60f), 2.4f, true);
        layer.DrawPolyline(pts, tierColor.Lightened(.08f), 1.3f, true);
    }

    private void DrawDiamondPip(Vector2 center, float r, Color color) {
        var pts = new[] {
            center + new Vector2(0f, -r),
            center + new Vector2(r, 0f),
            center + new Vector2(0f, r),
            center + new Vector2(-r, 0f)
        };
        layer.DrawColoredPolygon(pts, color);
    }

    private void DrawSideCrestBar(Rect2 hit, Color gold) {
        float x = hit.Position.X - 3f;
        float top = hit.Position.Y + 4f;
        float bot = Math.Max(top + 12f, hit.End.Y - 4f);
        float mid = (top + bot) * 0.5f;
        // Soft warm outer glow along left edge
        layer.DrawRect(new Rect2(x - 4f, top - 2f, 12f, bot - top + 4f), new Color(gold.R, gold.G, gold.B, 0.18f));
        var pts = new[] {
            new Vector2(x + 2f, top),
            new Vector2(x + 5f, top + 4f),
            new Vector2(x + 5f, bot - 4f),
            new Vector2(x + 2f, bot),
            new Vector2(x - 1f, bot - 4f),
            new Vector2(x - 1f, top + 4f)
        };
        var loop = new[] { pts[0], pts[1], pts[2], pts[3], pts[4], pts[5], pts[0] };
        layer.DrawPolyline(loop, new Color(0f, 0f, 0f, 0.72f), 3.2f, true);
        layer.DrawColoredPolygon(pts, gold);
        DrawDiamondPip(new Vector2(x + 2f, mid), 3.6f, HudStyle.StsCream);
    }

    private void DrawFallbackCardHalo(Rect2 hit, Color gold) {
        for (int i = 3; i >= 1; i--) {
            var r = hit.Grow(i * 3.5f);
            layer.DrawRect(r, new Color(gold.R, gold.G, gold.B, 0.16f * (4 - i) / 3f), false, 3.5f);
        }
        layer.DrawRect(hit.Grow(1.5f), gold, false, 2.0f);
    }

    private void DrawTopPickRibbon(PlacedCrest crest) {
        var rect = crest.Rect;
        var banner = HudIcons.Safe(HudSkins.OfficialRewardBanner);
        if (banner != null) {
            try {
                layer.DrawTextureRect(banner, new Rect2(rect.Position + new Vector2(0f, 2.5f), rect.Size), false, new Color(0f, 0f, 0f, 0.45f));
                layer.DrawTextureRect(banner, rect, false, new Color(1.06f, 0.98f, 0.84f, 0.98f));
            } catch (ObjectDisposedException) { }
        } else if (HudIcons.Safe(HudSkins.CombatEndTurnGoldTex) is { } hexTex) {
            HudSkins.DrawHorizontal3Slice(layer, hexTex, new Rect2(rect.Position + new Vector2(0f, 2f), rect.Size), 34f, 34f, new Color(0f, 0f, 0f, 0.48f));
            HudSkins.DrawHorizontal3Slice(layer, hexTex, rect, 34f, 34f, new Color(1.06f, 1.02f, 0.95f, 0.99f));
        }

        int px = Math.Max(12, fontSize - 1);
        var textDim = HudStyle.Bold.GetStringSize(crest.Text, HorizontalAlignment.Left, -1, px);
        float textH = HudStyle.Bold.GetHeight(px);
        float ascent = HudStyle.Bold.GetAscent(px);
        var starTex = crest.HasStar ? HudIcons.Safe(HudIcons.PickStar) : null;
        float starSz = starTex != null ? px + 1f : 0f;
        float gap = starTex != null ? 5f : 0f;
        float totalW = starSz + gap + textDim.X;
        float startX = rect.GetCenter().X - totalW * 0.5f;
        // Official reward_banner scroll body sits slightly above geometric center because of curved lower ribbon tails.
        float bodyCenterY = banner != null ? rect.Position.Y + rect.Size.Y * 0.42f : rect.GetCenter().Y;

        if (starTex != null) {
            try {
                layer.DrawTextureRect(starTex, new Rect2(startX, bodyCenterY - starSz * 0.5f, starSz, starSz), false);
            } catch (ObjectDisposedException) { }
        }
        float tx = startX + starSz + gap;
        float baseY = bodyCenterY - textH * 0.5f + ascent;
        var outline = new Color("#2b1c0de6");
        foreach (var off in new[] { new Vector2(-1, 0), new Vector2(1, 0), new Vector2(0, -1), new Vector2(0, 1), new Vector2(1, 1.5f) }) {
            layer.DrawString(HudStyle.Bold, new Vector2(tx, baseY) + off, crest.Text, HorizontalAlignment.Left, -1, px, outline);
        }
        layer.DrawString(HudStyle.Bold, new Vector2(tx, baseY), crest.Text, HorizontalAlignment.Left, -1, px, HudStyle.StsCream);
    }
}
