using System;
using System.Collections.Generic;
using System.Linq;
using Godot;

namespace SpirepilotBridge;

// Register only controls used by a reader; sample-time lookups never walk the full game tree.
internal sealed class SceneIndex : IDisposable {
    public Control? DecisionOwner { get; set; }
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
        List<Control>? dead = null;
        foreach (var c in controls) {
            if (!GodotObject.IsInstanceValid(c)) (dead ??= new List<Control>()).Add(c);
        }
        if (dead != null) {
            foreach (var c in dead) controls.Remove(c);
        }
        bool hasAncestor = ancestor != null && GodotObject.IsInstanceValid(ancestor);
        var visible = controls.OfType<T>().Where(c => GodotObject.IsInstanceValid(c) && c.IsInsideTree()
            && c.IsVisibleInTree() && (!hasAncestor || ancestor!.IsAncestorOf(c)));
        // Option keys use the index in the displayed game list, including after a slot is replaced.
        // Order by laid-out position, not tree order: a focused card holder moves itself to the front
        // of its parent on hover, which would otherwise renumber every option and restart the advice.
        if (ancestor != null)
            visible = visible.OrderBy(c => Math.Round(Layout(c).X / 8)).ThenBy(c => Math.Round(Layout(c).Y / 8))
                .ThenBy(c => c, Comparer<T>.Create((a,b) => a == b ? 0 : a.IsGreaterThan(b) ? 1 : -1));
        foreach (var c in visible) yield return c;
    }

    // The control's own position inside its parent ignores its hover scale and pivot.
    private static Vector2 Layout(Control c) => (c.GetParent() as Control)?.GlobalPosition + c.Position ?? c.Position;

    public void Dispose() {
        if (GodotObject.IsInstanceValid(tree)) {
            tree.NodeAdded -= Added;
            tree.NodeRemoved -= Removed;
        }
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

internal static class HudBindings {
    // Ephemeral bindings stay on the game thread. The publisher only sees copied fields.
    private static readonly Dictionary<Fields, Control> anchors = new();
    private static readonly Dictionary<Fields, Func<Texture2D?>> portraits = new();
    private static readonly List<Control> protectedControls = new();
    private static readonly Dictionary<object, Fields> modelRows = new(ReferenceEqualityComparer.Instance);
    internal static void BeginSample() { anchors.Clear(); portraits.Clear(); protectedControls.Clear(); modelRows.Clear(); }
    internal static void BindModel(object? model, Fields row) {
        if (model != null) modelRows[model] = row;
    }
    internal static string? KeyOf(object? model) {
        if (model != null && modelRows.TryGetValue(model, out var row)
            && row.TryGetValue("key", out var k) && k is string ks && ks.Length > 0)
            return ks;
        return null;
    }
    internal static void Artwork(Fields row, Func<Texture2D?> fetch) => portraits[row] = fetch;
    internal static Texture2D? Portrait(Fields row) {
        // Modded cards and transitioning holders may have no loadable art.
        try { return HudIcons.Safe(portraits.GetValueOrDefault(row)?.Invoke()); }
        catch (Exception) { return null; }
    }
    internal static Control? Bound(Fields row) => anchors.GetValueOrDefault(row);
    internal static void Anchor(Fields row, Control control) => anchors[row] = control;
    internal static void Protect(Control control) {
        if (!protectedControls.Contains(control)) protectedControls.Add(control);
    }
    internal static IReadOnlyList<Control> Protected() => protectedControls;
}
