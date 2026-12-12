using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.RegularExpressions;
using Godot;

namespace SpireVisorBridge;

internal sealed partial class HudMarks {
    private sealed record PillToken(string Text, Color Color, bool Bold, bool IsTier, bool IsStarIcon = false);
    private sealed record PillLayout(PillToken[] Tokens, float[] Widths, Vector2 Size);
    private sealed record PlacedBadge(Mark Mark, Rect2 Hit, Rect2 Rect, PillLayout Pill, bool Beside);
    private sealed record PlacedCrest(Rect2 Rect, string Text, bool HasStar);

    private readonly List<PlacedCrest> crests = new();

    private readonly List<PlacedBadge> badges = new();

    private readonly Dictionary<(string, string?, bool, int, bool), PillLayout> pillCache = new();

    private readonly StyleBox pillNormal = HudSkins.PillSlate(0, 0, 0.96f),
        pillSelected = HudSkins.PillGold(0, 0, 0.98f),
        pillSkip = HudSkins.OctaChip(new Color("#141e25dd"), 0, 0),
        pillThreatDanger = HudSkins.PillDanger(0, 0, 0.96f),
        pillThreatWarn = HudSkins.PillGold(0, 0, 0.94f);

    private static readonly Regex TrailingDelta = new(@"^(?<head>.+?)\s*(?<delta>\([+\-−][^)]+\))$", RegexOptions.Compiled);
    private static readonly HashSet<string> TierLetters = new(StringComparer.OrdinalIgnoreCase) {
        "S+", "S", "A+", "A", "B+", "B", "C+", "C", "D", "D-", "F"
    };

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

    private (int Size, float Padding, float Gap, float TierPadding, float VerticalPadding) BadgeMetrics() =>
        screen == "shop"
            ? (Math.Max(11, fontSize - 2), 20f, 7f, 11f, 7f)
            : (Math.Max(12, fontSize - 1), 28f, 10f, 13f, 10f);

    private PillLayout MeasurePill(Mark mark) {
        bool shopCompact = screen == "shop";
        var (sizePx, padX, tokenGap, tierPad, padY) = BadgeMetrics();
        var key = (mark.Text, mark.Tier, mark.Selected, sizePx, shopCompact);
        if (pillCache.TryGetValue(key, out var cached)) return cached;

        var tokens = TokenizePill(mark);
        var widths = new float[tokens.Length];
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

    private void PaintBadges() {
        var (sizePx, padX, tokenGap, tierPad, _) = BadgeMetrics();
        float padHalf = padX * 0.5f;
        float tierHalf = tierPad * 0.5f;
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
