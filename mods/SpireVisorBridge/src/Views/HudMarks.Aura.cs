using System;
using System.Collections.Generic;
using Godot;

namespace SpireVisorBridge;

internal sealed partial class HudMarks {
    private readonly Control auraClip = new() { MouseFilter = Control.MouseFilterEnum.Ignore, Visible = false };
    private readonly List<(ColorRect Rect, ShaderMaterial Mat, Vector2 CardSize)> auraPool = new();
    private readonly List<Rect2> auraTargets = new();

    private static Shader? cardAuraShader;
    private static bool cardAuraShaderAttempted;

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
        } catch (Exception ex) {
            Diagnostics.Warn("hud.cardAuraShader", ex);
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
            if (i >= auraPool.Count || !GodotObject.IsInstanceValid(auraPool[i].Rect)
                || !GodotObject.IsInstanceValid(auraPool[i].Mat)) {
                var mat = new ShaderMaterial { Shader = shader };
                var rect = new ColorRect {
                    MouseFilter = Control.MouseFilterEnum.Ignore,
                    Color = Colors.White,
                    Material = mat
                };
                auraClip.AddChild(rect);
                if (i == auraPool.Count) auraPool.Add((rect, mat, Vector2.Zero));
                else {
                    var old = auraPool[i].Rect;
                    if (GodotObject.IsInstanceValid(old)) old.QueueFree();
                    auraPool[i] = (rect, mat, Vector2.Zero);
                }
            }
            var (node, matRef, previousSize) = auraPool[i];
            var card = auraTargets[i];
            float pad = card.Size.Y >= 120f ? 22f : 14f;
            node.Position = card.Position - new Vector2(pad, pad) - auraClip.Position;
            if (previousSize != card.Size) {
                float radius = Math.Clamp(Math.Min(card.Size.X, card.Size.Y) * 0.065f, 6f, 16f);
                node.Size = card.Size + new Vector2(pad * 2f, pad * 2f);
                matRef.SetShaderParameter("rect_size", card.Size);
                matRef.SetShaderParameter("pad", pad);
                matRef.SetShaderParameter("corner_radius", radius);
                auraPool[i] = (node, matRef, card.Size);
            }
            node.Visible = true;
        }
        for (int i = auraTargets.Count; i < auraPool.Count; i++) {
            if (GodotObject.IsInstanceValid(auraPool[i].Rect)) auraPool[i].Rect.Visible = false;
        }
    }
}
