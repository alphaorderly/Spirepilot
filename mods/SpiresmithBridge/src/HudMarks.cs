using System;
using System.Collections.Generic;
using System.Linq;
using Godot;

namespace SpiresmithBridge;

// Store game controls only on the game thread. Reproject on draw, including
// while cards tween or the map scrolls between the bridge's semantic samples.
internal sealed class HudMarks {
    internal record Mark(Control? Node, string Text, bool Selected, string? Note = null, bool Target = false, bool Skip = false,
        string? Row = null);
    private sealed record BadgeSize(Vector2 Total, Vector2 Plate);
    private readonly Control layer = new() { MouseFilter = Control.MouseFilterEnum.Ignore };
    private readonly List<(Mark Mark, Rect2 Rect, Vector2 Plate, bool Below)> badges = new();
    private readonly List<(Vector2 From, Vector2 To, float Width)> lines = new();
    private List<Mark> marks = new();
    private List<Control> obstacles = new();
    private Dictionary<(int,int),Control> map = new();
    private HudRoute? route;
    private (int,int)? current;
    private (Vector2 Center, float Radius)? ring;
    private string screen = "";
    private int fontSize;
    private readonly Dictionary<(string,string?,int,float),BadgeSize> sizes = new();
    private bool alternative;
    // Panel rows for the marks that found no place beside their control.
    public string ListRows { get; private set; } = "";

    public HudMarks(Control root) {
        root.AddChild(layer);
        layer.SetAnchorsAndOffsetsPreset(Control.LayoutPreset.FullRect);
        layer.Draw += Paint;
    }
    public void Set(string scene, List<Mark> labels, List<Control> blocked, int size,
                    Dictionary<(int,int),Control> nodes, (int,int)? start, HudRoute? path, bool preview) {
        screen = scene; marks = labels; obstacles = blocked; fontSize = size;
        map = nodes; current = start; route = path; alternative = preview;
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
    public void Layout(Rect2 panel, Rect2 drawer, bool details) {
        if (marks.Count == 0 && route == null && badges.Count == 0 && lines.Count == 0 && ring == null) {
            ListRows = "";
            return;
        }
        badges.Clear(); lines.Clear(); ring = null;
        var unplaced = new List<string>();
        var area = new Rect2(Vector2.Zero, layer.Size).Grow(-4);
        var reserved = marks.Count > 0 && (!details || screen == "combat") ? obstacles.Select(Bounds).OfType<Rect2>().ToList() : new List<Rect2>();
        if (!details || screen == "combat") foreach (var mark in marks) {
            var hit = Bounds(mark.Node);
            if (hit == null || !hit.Value.Intersects(area)) {
                if (screen != "combat" && mark.Row != null) unplaced.Add(mark.Row);
                continue;
            }
            var h = hit.Value;
            bool hasNote = !string.IsNullOrEmpty(mark.Note);
            // Event options stack without gaps, so their badges sit on the button's top-right corner.
            bool beside = screen is "event" or "ancient" or "rewards";
            float limit = Math.Min(area.Size.X - 28,Math.Clamp(h.Size.X * 1.22f, 140, 280));
            if (beside) limit = Math.Min(area.Size.X - 28, 360);
            else if (!hasNote) limit = Math.Max(limit,area.Size.X * .48f);
            var key = (mark.Text,mark.Note,fontSize,limit);
            if (!sizes.TryGetValue(key,out var measured)) {
                var header = Measure(mark.Text,HudStyle.Bold,fontSize,limit);
                var plate = header + new Vector2(28,8);
                var total = plate;
                if (hasNote) {
                    var note = Measure(mark.Note!,HudStyle.Regular,fontSize,limit);
                    total = new Vector2(Math.Max(plate.X,note.X+16),plate.Y+note.Y+12);
                }
                measured = new BadgeSize(total,plate);
                if (sizes.Count >= 256) sizes.Clear();
                sizes[key] = measured;
            }
            var size = measured.Total;
            float x = beside ? h.End.X - size.X - 5 : h.GetCenter().X - size.X / 2;
            x = Math.Clamp(x, area.Position.X, Math.Max(area.Position.X, area.End.X - size.X));
            float gap = screen == "combat" ? (mark.Target ? 42 : 28) : screen == "shop" ? 12 : 7;
            var above = new Rect2(x, h.Position.Y - size.Y - gap, size.X, size.Y);
            var below = new Rect2(x, h.End.Y + 6, size.X, size.Y);
            // The corner tab straddles the button's top edge, clear of its left title and wrapped description.
            // It overlays its own button by design, so only other badges and the HUD panels block it.
            float cornerX = Math.Clamp(h.End.X - size.X - 18, area.Position.X, Math.Max(area.Position.X, area.End.X - size.X));
            var corner = new Rect2(cornerX, h.Position.Y - size.Y / 2, size.X, size.Y);
            Rect2? placed = null;
            var candidates = beside ? new[]{corner,above,below} : hasNote ? new[]{below,above} : new[]{above,below};
            foreach (var rect in candidates) {
                if (!area.Encloses(rect) || rect.Intersects(panel) || rect.Intersects(drawer) ||
                    badges.Any(b => b.Rect.Grow(3).Intersects(rect))) continue;
                if (rect != corner && reserved.Any(r => r.Intersects(rect))) continue;
                placed = rect; break;
            }
            if (placed.HasValue) badges.Add((mark,placed.Value,measured.Plate,placed.Value == below));
            else if (screen != "combat" && mark.Row != null) unplaced.Add(mark.Row);
        }
        ListRows = string.Join("\n",unplaced);
        if (route != null) {
            Rect2? previous = current.HasValue ? Bounds(map.GetValueOrDefault(current.Value)) : null;
            for (int i = 0; i < route.Nodes.Length; i++) {
                var id = route.Nodes[i];
                Rect2? next = id.Length == 2 ? Bounds(map.GetValueOrDefault((id[0],id[1]))) : null;
                if (next is Rect2 b) {
                    float radius = Radius(b);
                    if (i == 0) ring = (b.GetCenter(),radius);
                    if (previous is Rect2 a) {
                        var span = b.GetCenter() - a.GetCenter();
                        if (span.Length() > Radius(a) + radius) {
                            var dir = span.Normalized();
                            lines.Add((a.GetCenter() + dir * Radius(a), b.GetCenter() - dir * radius, i == 0 ? 4 : 2.5f));
                        }
                    }
                }
                previous = next;
            }
        }
        layer.QueueRedraw();
    }
    private static float Radius(Rect2 r) => Math.Clamp(Math.Min(r.Size.X,r.Size.Y) * .45f, 7, 36);
    private static Vector2 Measure(string text, Font font, int size, float limit) {
        var natural = font.GetMultilineStringSize(text,HorizontalAlignment.Left,-1,size).Ceil();
        float width = Math.Max(1,Math.Min(natural.X + 1,limit));
        return new Vector2(width,font.GetMultilineStringSize(text,HorizontalAlignment.Left,width,size).Ceil().Y);
    }
    private void Paint() {
        var path = alternative ? HudStyle.Muted : HudStyle.Gold;
        foreach (var l in lines) {
            layer.DrawLine(l.From,l.To,Colors.Black,l.Width + 2,true);
            layer.DrawLine(l.From,l.To,path,l.Width,true);
        }
        if (ring is { } r) {
            layer.DrawArc(r.Center,r.Radius,0,Mathf.Tau,48,Colors.Black,5,true);
            layer.DrawArc(r.Center,r.Radius,0,Mathf.Tau,48,path,3,true);
        }
        foreach (var (mark,rect,plateSize,below) in badges) {
            var plate = new Rect2(new Vector2(rect.GetCenter().X - plateSize.X/2,rect.Position.Y),plateSize);
            var at = plate.Position; var end = plate.End; var mid = plate.GetCenter();
            float tip = Math.Min(11,plate.Size.Y * .42f);
            var pts = new Vector2[]{ new(at.X + tip,at.Y),new(end.X - tip,at.Y),new(end.X,mid.Y),
                new(end.X - tip,end.Y),new(at.X + tip,end.Y),new(at.X,mid.Y) };
            var color = mark.Selected ? HudStyle.Gold : mark.Skip ? HudStyle.Skip : HudStyle.Iron;
            layer.DrawColoredPolygon(pts,mark.Skip ? HudStyle.SkipFill : mark.Selected ? HudStyle.Warm : HudStyle.Slate);
            for (int i = 0; i < pts.Length; i++) layer.DrawLine(pts[i],pts[(i+1)%pts.Length],color,1.5f,true);
            layer.DrawLine(at+new Vector2(tip+1,3),new Vector2(end.X-tip-1,at.Y+3),color.Darkened(.42f),1,true);
            if (mark.Target) {
                float y = below ? at.Y : end.Y;
                layer.DrawColoredPolygon(new Vector2[]{new(mid.X-5,y),new(mid.X+5,y),new(mid.X,y+(below ? -8 : 8))},color);
            }
            layer.DrawMultilineString(HudStyle.Bold,at + new Vector2(14,HudStyle.Bold.GetAscent(fontSize)),mark.Text,
                HorizontalAlignment.Center,plate.Size.X-28,fontSize,-1,mark.Selected ? HudStyle.Gold : mark.Skip ? HudStyle.Skip : HudStyle.Ink);
            if (!string.IsNullOrEmpty(mark.Note)) {
                var note = new Rect2(new Vector2(rect.Position.X,end.Y+2),new Vector2(rect.Size.X,rect.End.Y-end.Y-2));
                layer.DrawRect(note,HudStyle.Slate);
                layer.DrawLine(note.Position,new Vector2(note.Position.X,note.End.Y),mark.Skip ? HudStyle.Skip : color,2);
                layer.DrawMultilineString(HudStyle.Regular,note.Position+new Vector2(8,HudStyle.Regular.GetAscent(fontSize)),
                    mark.Note,HorizontalAlignment.Center,note.Size.X-16,fontSize,-1,HudStyle.Ink);
            }
        }
    }
}
