using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using Godot;
using MegaCrit.Sts2.Core.Nodes.Combat;

namespace SpireVisorBridge;

internal sealed partial class HudMarks {
    private void LayoutCombat(Rect2 area) {
        Rect2? activeCard = null;
        string activeKind = "";
        Rect2? previewCard = null;
        string previewKind = "";
        foreach (var mark in marks) {
            var hit = LayoutBounds(mark.Node);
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
        if (allyHighlightNode != null && LayoutBounds(allyHighlightNode) is Rect2 ah && ah.Intersects(area))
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

    private void DrawHexHalo(Rect2 rect, Color color, float width) {
        var r = rect.Grow(3f);
        float tip = Math.Clamp(r.Size.Y * 0.44f, 12f, 24f);
        float midY = r.GetCenter().Y;
        var pts = new[] {
            new Vector2(r.Position.X + tip, r.Position.Y),
            new Vector2(r.End.X - tip, r.Position.Y),
            new Vector2(r.End.X, midY),
            new Vector2(r.End.X - tip, r.End.Y),
            new Vector2(r.Position.X + tip, r.End.Y),
            new Vector2(r.Position.X, midY),
            new Vector2(r.Position.X + tip, r.Position.Y)
        };
        layer.DrawPolyline(pts, new Color(0f, 0f, 0f, 0.55f), width + 2.2f, true);
        layer.DrawPolyline(pts, color, width, true);
    }

    private void PaintCombat() {
        if (guardEndTurn is Rect2 g) {
            DrawHexHalo(g, new Color("#e8a545cc"), 2f);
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
            if (endTurn) {
                DrawHexHalo(card, active ? HudStyle.Gold.Lightened(.18f) : HudStyle.Gold.Darkened(.15f), active ? 2.2f : 1.5f);
            } else if (potion) {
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
            var boxStyle = GetPillStyle(rp.Fill, rp.Rim, rp.Active ? 2 : 1);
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

}
