using System;
using System.Collections.Generic;
using System.Linq;
using MegaCrit.Sts2.Core.Nodes.Combat;
using Godot;

namespace SpireVisorBridge;

internal sealed partial class HudMarks {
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

    // Only shared within a layout pass. Hover checks always use live coordinates.
    private readonly Dictionary<Control, Rect2?> layoutBounds = new(ReferenceEqualityComparer.Instance);
    private readonly List<Rect2> reserved = new();

    private Rect2? LayoutBounds(Control? node) {
        if (node == null) return null;
        if (!layoutBounds.TryGetValue(node, out var rect))
            layoutBounds[node] = rect = Bounds(node);
        return rect;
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
            AddRect(ref hash, LayoutBounds(allyHighlightNode));
            hash.Add(allyHighlightName);
        }
        if (!details || screen == "combat") {
            foreach (var mark in marks) AddRect(ref hash, LayoutBounds(mark.Node));
            if (marks.Count > 0) {
                foreach (var obs in obstacles) AddRect(ref hash, LayoutBounds(obs));
                foreach (var p in protectedNodes) AddRect(ref hash, LayoutBounds(p));
            }
        }
        if (route != null) {
            if (current.HasValue) AddRect(ref hash, LayoutBounds(map.GetValueOrDefault(current.Value)));
            foreach (var id in route.Nodes)
                AddRect(ref hash, id.Length == 2 ? LayoutBounds(map.GetValueOrDefault((id[0], id[1]))) : null);
        }
        return hash.ToHashCode();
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
        try {
            LayoutPass(panel, drawer, details);
        } finally {
            layoutBounds.Clear();
        }
    }

    private void LayoutPass(Rect2 panel, Rect2 drawer, bool details) {
        int layoutHash = ComputeLayoutHash(panel, drawer, details);
        if (!dirty && layoutHash == lastLayoutHash) return;
        lastLayoutHash = layoutHash;
        dirty = false;
        badges.Clear();
        crests.Clear();
        auraTargets.Clear();
        combatCards.Clear();
        enemyThreatBadges.Clear();
        protectedRects.Clear();
        combatTarget = combatFocus = previewTarget = guardEndTurn = allyHighlight = null;
        combatArc = previewArc = null;
        lines.Clear();
        waypoints.Clear();
        ring = null;
        float topClip = screen is "map" or "shop" or "upgrade" or "selection" ? mapTopY : 0f;
        var area = new Rect2(4f, Math.Max(4f, topClip + 2f), Math.Max(0f, layer.Size.X - 8f), Math.Max(0f, layer.Size.Y - Math.Max(4f, topClip + 2f) - 4f));
        if (screen == "combat") {
            SyncAuras(0f);
            LayoutCombat(area);
            ListRows = "";
            layer.QueueRedraw();
            return;
        }
        LayoutBadges(area, panel, drawer, details);
        SyncAuras(topClip);
        LayoutRoute(topClip);
        layer.QueueRedraw();
    }

    private void LayoutBadges(Rect2 area, Rect2 panel, Rect2 drawer, bool details) {
        var unplaced = new List<string>();
        foreach (var p in protectedNodes) {
            if (LayoutBounds(p) is not Rect2 r || r.Size.X <= 0f || r.Size.Y <= 0f) continue;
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
                if (LayoutBounds(obs) is Rect2 r && r.Size.X > 0f && r.Size.Y > 0f) slotHitboxes.Add((obs, r));
            }
            foreach (var mark in marks) {
                if (mark.Node == null || protectedSet.Contains(mark.Node) || !seenSlots.Add(mark.Node)) continue;
                if (LayoutBounds(mark.Node) is Rect2 r && r.Size.X > 0f && r.Size.Y > 0f) slotHitboxes.Add((mark.Node, r));
            }
            // Fallback guard: if a shop slot lacked a readable price node, still reserve the price band beneath it.
            foreach (var (_, sr) in slotHitboxes) {
                var probe = new Rect2(sr.Position.X - 8f, sr.End.Y - 24f, sr.Size.X + 16f, 64f);
                if (!protectedRects.Any(pr => pr.Intersects(probe)))
                    protectedRects.Add(new Rect2(sr.Position.X - 4f, sr.End.Y - 4f, sr.Size.X + 8f, 42f));
            }
        }

        reserved.Clear();
        if (!details && marks.Count > 0) {
            foreach (var obstacle in obstacles)
                if (LayoutBounds(obstacle) is Rect2 rect) reserved.Add(rect);
        }
        if (!details) foreach (var mark in marks) {
            // Hover-only anchor marks (empty badge text) participate in hover checks without painting a pill.
            if (string.IsNullOrWhiteSpace(mark.Text)) continue;
            var hit = LayoutBounds(mark.Node);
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
                    if (rect != corner && rect != straddle && Blocked(rect)) continue;
                    placed = rect;
                    break;
                }
            }
            if (placed.HasValue) {
                var placedBadge = new PlacedBadge(mark, h, placed.Value, pill, beside);
                badges.Add(placedBadge);
            }
            else if (mark.Row != null) unplaced.Add(mark.Row);
        }
        // Place optional decorations last so they cannot hide prices or later badges.
        foreach (var badge in badges) {
            var card = badge.Hit;
            if (!badge.Mark.Selected || screen == "map" || badge.Beside || card.Size.X <= 12f || card.Size.Y <= 12f) continue;
            auraTargets.Add(card);
            PlaceCrest(badge.Mark, card, area, panel, drawer);
        }
        ListRows = string.Join("\n", unplaced);
    }

    private void PlaceCrest(Mark mark, Rect2 h, Rect2 area, Rect2 panel, Rect2 drawer) {
        if (mark.Skip || string.IsNullOrWhiteSpace(mark.Crest) || h.Size.Y < 120f) return;
        int crestPx = Math.Max(12, fontSize - 1);
        bool hasStar = HudIcons.Safe(HudIcons.PickStar) != null;
        var textDim = HudStyle.Bold.GetStringSize(mark.Crest!, HorizontalAlignment.Left, -1, crestPx);
        float contentW = textDim.X + (hasStar ? crestPx + 6f : 0f);
        if (!RibbonLayout.TryWidth(h.Size.X, contentW, out float cw)) return;
        float ch = Math.Clamp(cw / 4.8f, 28f, 38f);
        float cx = Math.Clamp(h.GetCenter().X - cw * 0.5f, area.Position.X, Math.Max(area.Position.X, area.End.X - cw));
        float cy = h.Position.Y - ch * 0.78f;
        var crestRect = new Rect2(cx, cy, cw, ch);
        if (area.Encloses(crestRect) && !crestRect.Intersects(panel) && !crestRect.Intersects(drawer)
            && !protectedRects.Any(r => r.Intersects(crestRect))
            && !badges.Any(b => b.Rect.Intersects(crestRect))
            && !crests.Any(c => c.Rect.Grow(2f).Intersects(crestRect))) {
            crests.Add(new PlacedCrest(crestRect, mark.Crest!, hasStar));
        }
    }

    private bool Blocked(Rect2 rect) {
        float covered = 0f;
        foreach (var obstacle in reserved) {
            covered += rect.Intersection(obstacle).Area;
            if (covered > rect.Area * .35f) return true;
        }
        return false;
    }
}
