using System;
using System.Collections.Generic;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;

namespace SpirepilotBridge;

// Non-destructively hides native DrawPile/DiscardPile/RelicInventory/MultiplayerContainer and smoothly relocates & scales
// the native EnergyCounterContainer (plus any sibling Star/Fool resource UI) into the bottom-left dock slot.
// Restores every modified node's visibility, mouse filter, and transform when leaving combat or hiding HUD.
internal sealed class CombatUiHider : IDisposable {
    private sealed record SavedTransform(Vector2 Position, Vector2 Scale, Vector2 PivotOffset);

    private static readonly FieldInfo? EnergyCounterField =
        typeof(NCombatUi).GetField("_energyCounter", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? StarCounterField =
        typeof(NCombatUi).GetField("_starCounter", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? FoolCombatUiField =
        typeof(NCombatUi).GetField("_foolCombatUi", BindingFlags.Instance | BindingFlags.NonPublic);

    private readonly Dictionary<CanvasItem, Color> savedModulate = new();
    private readonly Dictionary<Control, Control.MouseFilterEnum> savedFilters = new();
    private readonly Dictionary<Control, SavedTransform> savedTransforms = new();
    private bool active;

    public void Sync(bool hide, bool hideMultiplayer, Vector2 energyCenter, float energyScale = 0.70f) {
        if (!hide) {
            Restore();
            return;
        }
        active = true;
        var hideTargets = new List<CanvasItem>();
        if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui)) {
            if (ui.DrawPile is { } draw) hideTargets.Add(draw);
            if (ui.DiscardPile is { } discard) hideTargets.Add(discard);
            RelocateResources(ui, energyCenter, energyScale);
        }
        if (NRun.Instance?.GlobalUi is { } global && GodotObject.IsInstanceValid(global)) {
            if (global.RelicInventory is { } relics) hideTargets.Add(relics);
            if (hideMultiplayer && global.MultiplayerPlayerContainer is { } party) hideTargets.Add(party);
        }
        foreach (var target in hideTargets) HideTree(target);
        if (!hideMultiplayer && NRun.Instance?.GlobalUi?.MultiplayerPlayerContainer is CanvasItem mp && savedModulate.ContainsKey(mp))
            RestoreSubtree(mp);
        PruneDead();
    }

    public void RefreshRelocation(Vector2 energyCenter, float energyScale = 0.70f) {
        if (!active) return;
        if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui))
            RelocateResources(ui, energyCenter, energyScale);
    }

    private void RelocateResources(NCombatUi ui, Vector2 energyCenter, float scale) {
        var energyContainer = ui.EnergyCounterContainer;
        var energyCounter = EnergyCounterField?.GetValue(ui) as Control;
        if (energyContainer != null && GodotObject.IsInstanceValid(energyContainer) && energyContainer.IsInsideTree()) {
            RelocateControl(energyContainer, energyCounter, energyCenter, scale);
        }

        float nextX = energyCenter.X + 86f * scale + 16f;
        if (StarCounterField?.GetValue(ui) is Control star && GodotObject.IsInstanceValid(star) && star.IsInsideTree()) {
            bool insideEnergy = energyContainer != null && energyContainer.IsAncestorOf(star);
            if (!insideEnergy) {
                RelocateControl(star, null, new Vector2(nextX, energyCenter.Y), scale);
                nextX += 72f * scale + 12f;
            }
        }
        if (FoolCombatUiField?.GetValue(ui) is Control fool && GodotObject.IsInstanceValid(fool) && fool.IsInsideTree()) {
            bool insideEnergy = energyContainer != null && energyContainer.IsAncestorOf(fool);
            if (!insideEnergy)
                RelocateControl(fool, null, new Vector2(nextX, energyCenter.Y), scale);
        }
    }

    private void RelocateControl(Control ctrl, Control? visualChild, Vector2 desiredCenter, float scale) {
        if (!savedTransforms.ContainsKey(ctrl))
            savedTransforms[ctrl] = new SavedTransform(ctrl.Position, ctrl.Scale, ctrl.PivotOffset);
        var desiredScale = new Vector2(scale, scale);
        if ((ctrl.Scale - desiredScale).LengthSquared() > 0.0001f)
            ctrl.Scale = desiredScale;

        Vector2 currentCenter;
        if (ctrl.Size.X is > 24f and < 360f && ctrl.Size.Y is > 24f and < 360f) {
            currentCenter = ctrl.GetGlobalRect().GetCenter();
        } else if (visualChild != null && GodotObject.IsInstanceValid(visualChild) && visualChild.Size.X > 20f && visualChild.Size.Y > 20f) {
            currentCenter = visualChild.GetGlobalRect().GetCenter();
        } else {
            currentCenter = ctrl.GlobalPosition;
        }
        var delta = desiredCenter - currentCenter;
        if (delta.LengthSquared() > 0.25f)
            ctrl.GlobalPosition += delta;
    }

    private void HideTree(CanvasItem root) {
        if (!GodotObject.IsInstanceValid(root) || !root.IsInsideTree()) return;
        if (!savedModulate.ContainsKey(root)) {
            var current = root.Modulate;
            savedModulate[root] = current.A > 0.01f ? current : new Color(current.R, current.G, current.B, 1f);
        }
        if (root.Modulate.A > 0.001f) {
            var c = root.Modulate;
            root.Modulate = new Color(c.R, c.G, c.B, 0f);
        }
        IgnoreMouseRecursive(root);
    }

    private void IgnoreMouseRecursive(Node node) {
        if (!GodotObject.IsInstanceValid(node)) return;
        if (node is Control ctrl) {
            if (!savedFilters.ContainsKey(ctrl)) savedFilters[ctrl] = ctrl.MouseFilter;
            if (ctrl.MouseFilter != Control.MouseFilterEnum.Ignore) ctrl.MouseFilter = Control.MouseFilterEnum.Ignore;
        }
        int count = node.GetChildCount();
        for (int i = 0; i < count; i++) IgnoreMouseRecursive(node.GetChild(i));
    }

    private void RestoreSubtree(CanvasItem root) {
        if (savedModulate.Remove(root, out var orig) && GodotObject.IsInstanceValid(root))
            root.Modulate = orig;
        RestoreMouseRecursive(root);
    }

    private void RestoreMouseRecursive(Node node) {
        if (!GodotObject.IsInstanceValid(node)) return;
        if (node is Control ctrl && savedFilters.Remove(ctrl, out var filter))
            ctrl.MouseFilter = filter;
        int count = node.GetChildCount();
        for (int i = 0; i < count; i++) RestoreMouseRecursive(node.GetChild(i));
    }

    public void Restore() {
        if (!active && savedModulate.Count == 0 && savedFilters.Count == 0 && savedTransforms.Count == 0) return;
        active = false;
        foreach (var (item, orig) in savedModulate)
            if (GodotObject.IsInstanceValid(item)) item.Modulate = orig;
        foreach (var (ctrl, filter) in savedFilters)
            if (GodotObject.IsInstanceValid(ctrl)) ctrl.MouseFilter = filter;
        foreach (var (ctrl, t) in savedTransforms) {
            if (!GodotObject.IsInstanceValid(ctrl)) continue;
            ctrl.PivotOffset = t.PivotOffset;
            ctrl.Scale = t.Scale;
            ctrl.Position = t.Position;
        }
        savedModulate.Clear();
        savedFilters.Clear();
        savedTransforms.Clear();
    }

    private void PruneDead() {
        var deadItems = new List<CanvasItem>();
        foreach (var item in savedModulate.Keys)
            if (!GodotObject.IsInstanceValid(item)) deadItems.Add(item);
        foreach (var item in deadItems) savedModulate.Remove(item);
        var deadControls = new List<Control>();
        foreach (var ctrl in savedFilters.Keys)
            if (!GodotObject.IsInstanceValid(ctrl)) deadControls.Add(ctrl);
        foreach (var ctrl in deadControls) savedFilters.Remove(ctrl);
        var deadTransforms = new List<Control>();
        foreach (var ctrl in savedTransforms.Keys)
            if (!GodotObject.IsInstanceValid(ctrl)) deadTransforms.Add(ctrl);
        foreach (var ctrl in deadTransforms) savedTransforms.Remove(ctrl);
    }

    public void Dispose() => Restore();
}
