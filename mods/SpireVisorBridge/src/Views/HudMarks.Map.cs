using System;
using System.Collections.Generic;
using Godot;

namespace SpireVisorBridge;

internal sealed partial class HudMarks {
    private readonly List<(Vector2 From, Vector2 To, float Width, bool Dashed)> lines = new();
    private readonly List<(Vector2 Center, float Radius)> waypoints = new();

    private Dictionary<(int,int),Control> map = new();
    private HudRoute? route;
    private (int,int)? current;
    private (Vector2 Center, float Radius)? ring;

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

    private static float Radius(Rect2 r) => Math.Clamp(Math.Min(r.Size.X, r.Size.Y) * .45f, 7, 64);

    private void LayoutRoute(float topClip) {
        if (route == null) return;
        var mapClip = new Rect2(0f, topClip, layer.Size.X, Math.Max(0f, layer.Size.Y - topClip));
        bool bootsJump = route.Stats?.UsesBoots == true;
        Rect2? previous = current.HasValue ? LayoutBounds(map.GetValueOrDefault(current.Value)) : null;
        for (int i = 0; i < route.Nodes.Length; i++) {
            var id = route.Nodes[i];
            Rect2? next = id.Length == 2 ? LayoutBounds(map.GetValueOrDefault((id[0], id[1]))) : null;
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

    private void PaintRoute() {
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
    }
}
