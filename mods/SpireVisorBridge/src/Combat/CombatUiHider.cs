using System;
using System.Collections.Generic;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;

namespace SpireVisorBridge;

// Non-destructively hides native DrawPile/DiscardPile/ExhaustPile/RelicInventory/MultiplayerContainer as well as
// the native Energy/Star/EndTurn/Ping widgets (replaced by our compact bottom bars in CombatDockView).
// Preserves IsVisibleInTree() via Modulate.A = 0 so CombatReader and native keyboard hotkeys (E/A/S/X) continue
// to work identically, and 100% restores visibility, mouse filters, and transforms when leaving combat or hiding HUD.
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
    private readonly CombatHandLayout handLayout = new();
    private bool active;

    public void Sync(bool hide, bool hideMultiplayer, Rect2 energySlot, Rect2 handSlot) {
        if (!hide) {
            Restore();
            return;
        }
        active = true;
        var hideTargets = new List<CanvasItem>();
        if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui)) {
            if (ui.DrawPile is { } draw) hideTargets.Add(draw);
            if (ui.DiscardPile is { } discard) hideTargets.Add(discard);
            if (ui.ExhaustPile is { } exhaust) hideTargets.Add(exhaust);
            if (ui.EndTurnButton is { } endTurn) hideTargets.Add(endTurn);
            if (ui.PingButton is { } ping) hideTargets.Add(ping);

            var foolUi = FoolCombatUiField?.GetValue(ui) as Control;
            bool foolVisible = foolUi != null && GodotObject.IsInstanceValid(foolUi) && foolUi.IsInsideTree() && foolUi.IsVisibleInTree();
            var energyContainer = ui.EnergyCounterContainer;
            bool foolInsideEnergy = foolVisible && energyContainer != null && GodotObject.IsInstanceValid(energyContainer)
                && energyContainer.IsAncestorOf(foolUi!);

            if (foolInsideEnergy) {
                if (EnergyCounterField?.GetValue(ui) is CanvasItem ec) hideTargets.Add(ec);
                if (StarCounterField?.GetValue(ui) is CanvasItem sc) hideTargets.Add(sc);
            } else {
                if (energyContainer != null && GodotObject.IsInstanceValid(energyContainer))
                    hideTargets.Add(energyContainer);
                if (EnergyCounterField?.GetValue(ui) is CanvasItem ec) hideTargets.Add(ec);
                if (StarCounterField?.GetValue(ui) is CanvasItem sc) hideTargets.Add(sc);
            }

            if (foolVisible) {
                PositionExtraCharacterUi(foolUi!, energySlot);
            }
        }
        handLayout.Sync(handSlot);
        if (NRun.Instance?.GlobalUi is { } global && GodotObject.IsInstanceValid(global)) {
            if (global.RelicInventory is { } relics) hideTargets.Add(relics);
            if (hideMultiplayer && global.MultiplayerPlayerContainer is { } party) hideTargets.Add(party);
        }
        foreach (var target in hideTargets) HideTree(target);
        if (!hideMultiplayer && NRun.Instance?.GlobalUi?.MultiplayerPlayerContainer is CanvasItem mp && savedModulate.ContainsKey(mp))
            RestoreSubtree(mp);
        PruneDead();
    }

    public void RefreshLayout(Rect2 energySlot, Rect2 handSlot) {
        if (!active) return;
        if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui)) {
            // Re-enforce alpha=0 in case STS2's AnimIn / OnTurnStarted fades native controls back to 1.
            if (ui.EndTurnButton is { } endTurn) HideTree(endTurn);
            if (ui.PingButton is { } ping) HideTree(ping);
            if (EnergyCounterField?.GetValue(ui) is CanvasItem ec) HideTree(ec);
            if (StarCounterField?.GetValue(ui) is CanvasItem sc) HideTree(sc);
            if (FoolCombatUiField?.GetValue(ui) is Control fool && GodotObject.IsInstanceValid(fool) && fool.IsInsideTree() && fool.IsVisibleInTree())
                PositionExtraCharacterUi(fool, energySlot);
        }
        handLayout.Sync(handSlot);
    }

    // Keep character-specific extra combat widgets (e.g. Fool's arrows/melody UI) visible and tucked cleanly
    // just right of our compact Energy bar so no character mechanic is ever lost.
    private void PositionExtraCharacterUi(Control extra, Rect2 energySlot) {
        if (energySlot.Size.X < 40f || energySlot.Size.Y < 20f) return;
        if (!savedTransforms.ContainsKey(extra))
            savedTransforms[extra] = new SavedTransform(extra.Position, extra.Scale, extra.PivotOffset);
        var desiredScale = new Vector2(0.72f, 0.72f);
        if ((extra.Scale - desiredScale).LengthSquared() > 0.0001f)
            extra.Scale = desiredScale;
        var rect = extra.GetGlobalRect();
        if (rect.Size.X is < 4f or > 400f || rect.Size.Y is < 4f or > 400f) return;
        var targetPos = new Vector2(energySlot.End.X + 8f, energySlot.End.Y - rect.Size.Y - 2f);
        var delta = targetPos - rect.Position;
        if (delta.LengthSquared() > 0.25f)
            extra.GlobalPosition += delta;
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
        handLayout.Restore();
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
