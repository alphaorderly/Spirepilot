using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.InteropServices;
using Godot;

namespace SpiresmithBridge;

// Register only controls used by a reader; sample-time lookups never walk the full game tree.
internal sealed class SceneIndex : IDisposable {
    private readonly SceneTree tree;
    private readonly Dictionary<string, HashSet<Control>> indexed = new();
    private readonly Dictionary<Type, string[]> types = new();
    private static readonly HashSet<string> roles = new() {
        "NCardHolder", "NRewardButton", "NCardBundle", "NCardRewardAlternativeButton", "NChoiceSelectionSkipButton",
        "NEventOptionButton", "NRestSiteButton", "NMerchantSlot", "NMapPoint", "NCreature", "NMerchantInventory",
        "NEndTurnButton"
    };

    public SceneIndex(SceneTree tree) {
        this.tree = tree;
        tree.NodeAdded += Added;
        tree.NodeRemoved += Removed;
        // Registration may run after some controls have already entered the scene.
        var stack = new Stack<Node>();
        stack.Push(tree.Root);
        while (stack.TryPop(out var node)) {
            Added(node);
            for (int i = 0; i < node.GetChildCount(); ++i) stack.Push(node.GetChild(i));
        }
    }

    private string[] Roles(Type type) {
        if (types.TryGetValue(type, out var names)) return names;
        var found = new List<string>();
        for (Type? t = type; t != null && t != typeof(Control); t = t.BaseType)
            if (roles.Contains(t.Name)) found.Add(t.Name);
        return types[type] = found.ToArray();
    }

    private void Added(Node node) {
        if (node is not Control control) return;
        foreach (string role in Roles(control.GetType())) {
            if (!indexed.TryGetValue(role, out var controls)) indexed[role] = controls = new();
            controls.Add(control);
        }
    }

    private void Removed(Node node) {
        if (node is not Control control) return;
        foreach (string role in Roles(control.GetType()))
            if (indexed.TryGetValue(role, out var set)) set.Remove(control);
    }

    public IEnumerable<T> Visible<T>(string role, Node? ancestor = null) where T : Control {
        if (!indexed.TryGetValue(role, out var controls)) yield break;
        foreach (var c in controls) {
            if (c is T item && GodotObject.IsInstanceValid(c) && c.IsInsideTree() && c.IsVisibleInTree() &&
                (ancestor == null || ancestor.IsAncestorOf(c))) yield return item;
        }
    }

    public void Dispose() {
        tree.NodeAdded -= Added;
        tree.NodeRemoved -= Removed;
        indexed.Clear();
    }

    public static string VisibleText(Control control) {
        // The child label is already localized and contains displayed substitutions (e.g. event HP cost).
        var texts = new List<string>();
        Collect(control, texts);
        return string.Join(" ", texts.Distinct());
    }
    private static void Collect(Node node, List<string> result) {
        if (node is CanvasItem canvas && !canvas.IsVisibleInTree()) return;
        string? text = node switch { RichTextLabel r => r.GetParsedText(), Label l => l.Text, _ => null };
        if (!string.IsNullOrWhiteSpace(text)) result.Add(text);
        for (int i = 0; i < node.GetChildCount(); i++) Collect(node.GetChild(i), result);
    }
}

internal static class WindowInfo {
    private static readonly bool headless = DisplayServer.GetName() == "headless";
    [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] private struct POINT { public int X, Y; }
    [DllImport("user32.dll")] private static extern bool GetClientRect(nint hwnd, out RECT rect);
    [DllImport("user32.dll")] private static extern bool ClientToScreen(nint hwnd, ref POINT point);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(nint hwnd);

    public static Fields Get() {
        var position = DisplayServer.WindowGetPosition();
        var size = DisplayServer.WindowGetSize();
        float scale = DisplayServer.ScreenGetScale(DisplayServer.WindowGetCurrentScreen());
        if (OperatingSystem.IsWindows()) {
            nint handle = (nint)DisplayServer.WindowGetNativeHandle(DisplayServer.HandleType.WindowHandle);
            var origin = new POINT();
            if (GetClientRect(handle, out var rect) && ClientToScreen(handle, ref origin)) {
                position = new Vector2I(origin.X, origin.Y);
                size = new Vector2I(rect.Right - rect.Left, rect.Bottom - rect.Top);
                scale = GetDpiForWindow(handle) / 96f;
            }
        }
        var geometry = new Fields { ["x"] = position.X, ["y"] = position.Y, ["width"] = size.X, ["height"] = size.Y,
            ["units"] = "pixels", ["scale"] = scale, ["focused"] = DisplayServer.WindowIsFocused(),
            ["minimized"] = DisplayServer.WindowGetMode() == DisplayServer.WindowMode.Minimized };
        if (OperatingSystem.IsMacOS()) CocoaWindow.Bounds(geometry);
        return geometry;
    }

    public static void Anchor(Fields row, Control c) {
        var window = c.GetWindow();
        if (headless || window == null || window.Size.X <= 0 || window.Size.Y <= 0) return;
        var viewport = c.GetViewport();
        var transform = c.GetGlobalTransformWithCanvas();
        while (viewport is SubViewport sub && sub.GetParent() is SubViewportContainer host) {
            if (sub.Size.X <= 0 || sub.Size.Y <= 0) return;
            var factor = host.Stretch ? host.Size / (Vector2)sub.Size : Vector2.One;
            transform = host.GetGlobalTransformWithCanvas() * Transform2D.Identity.Scaled(factor) * sub.GetFinalTransform() * transform;
            viewport = host.GetViewport();
        }
        if (viewport != window) return;
        // The game lays out controls on its logical canvas. The window's final transform includes
        // stretch and letterboxing in client pixels, independent of monitor placement on the desktop.
        transform = window.GetFinalTransform() * transform;
        var center = transform * (c.Size * 0.5f);
        row["x"] = Math.Round(center.X / window.Size.X, 5);
        row["y"] = Math.Round(center.Y / window.Size.Y, 5);
        var axisX = transform.X * c.Size.X;
        var axisY = transform.Y * c.Size.Y;
        row["width"] = Math.Round((Math.Abs(axisX.X) + Math.Abs(axisY.X)) / window.Size.X, 5);
        row["height"] = Math.Round((Math.Abs(axisX.Y) + Math.Abs(axisY.Y)) / window.Size.Y, 5);
    }
}
