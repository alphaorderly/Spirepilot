using System;
using System.Collections.Generic;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;

namespace SpireVisorBridge;

// Non-destructively hides native DrawPile/DiscardPile/ExhaustPile/RelicInventory/MultiplayerContainer and smoothly
// relocates & scales the native EnergyCounterContainer (plus any sibling Star/Fool resource UI) into the bottom-left
// dock slot, and the native EndTurnButton (plus multiplayer PingButton) into the bottom-right corner slot.
// Restores every modified node's visibility, mouse filter, and transform when leaving combat or hiding HUD.
internal sealed class CombatUiHider : IDisposable {
    private sealed record SavedTransform(Vector2 Position, Vector2 Scale, Vector2 PivotOffset);

    private static readonly FieldInfo? EnergyCounterField =
        typeof(NCombatUi).GetField("_energyCounter", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? StarCounterField =
        typeof(NCombatUi).GetField("_starCounter", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? FoolCombatUiField =
        typeof(NCombatUi).GetField("_foolCombatUi", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? EndTurnStateField =
        typeof(NEndTurnButton).GetField("_state", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? EndTurnTweenField =
        typeof(NEndTurnButton).GetField("_positionTween", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? EndTurnVisualsField =
        typeof(NEndTurnButton).GetField("_visuals", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? PingStateField =
        typeof(NPingButton).GetField("_state", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? PingTweenField =
        typeof(NPingButton).GetField("_positionTween", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? PingVisualsField =
        typeof(NPingButton).GetField("_visuals", BindingFlags.Instance | BindingFlags.NonPublic);

    private readonly Dictionary<CanvasItem, Color> savedModulate = new();
    private readonly Dictionary<Control, Control.MouseFilterEnum> savedFilters = new();
    private readonly Dictionary<Control, SavedTransform> savedTransforms = new();
    private readonly CombatHandLayout handLayout = new();
    private Tween? endTurnRelocateTween;
    private Tween? pingRelocateTween;
    private bool active;

    /// <summary>Size of the relocated resource group (energy orb plus Star / Fool UI) after the last relocation.</summary>
    public Vector2 ResourceGroupSize { get; private set; }
    /// <summary>Sticky measured size of the relocated End Turn button so right-column layout never bounces on enemy turns.</summary>
    public Vector2 EndTurnGroupSize { get; private set; }

    public void Sync(bool hide, bool hideMultiplayer, Rect2 energySlot, Rect2 endTurnSlot, Rect2 handSlot, float energyScale = 0.70f, float endTurnScale = 0.88f) {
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
            RelocateResources(ui, energySlot, energyScale);
            RelocateEndTurn(ui, endTurnSlot, endTurnScale);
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

    public void RefreshRelocation(Rect2 energySlot, Rect2 endTurnSlot, Rect2 handSlot, float energyScale = 0.70f, float endTurnScale = 0.88f) {
        if (!active) return;
        if (NCombatRoom.Instance?.Ui is { } ui && GodotObject.IsInstanceValid(ui)) {
            RelocateResources(ui, energySlot, energyScale);
            RelocateEndTurn(ui, endTurnSlot, endTurnScale);
        }
        handLayout.Sync(handSlot);
    }

    // Lay the resources out around a provisional center, then shift the whole group so its real bounds
    // (including parts that hang outside the orb, like the Regent's star counter) sit inside the slot.
    private void RelocateResources(NCombatUi ui, Rect2 slot, float scale) {
        const float pad = 4f;
        var energyContainer = ui.EnergyCounterContainer;
        var energyCounter = EnergyCounterField?.GetValue(ui) as Control;
        var moved = new List<Control>();
        var visuals = new List<Control>();
        var center = new Vector2(slot.Position.X + 44f, slot.End.Y - 38f);
        bool energyValid = energyContainer != null && GodotObject.IsInstanceValid(energyContainer) && energyContainer.IsInsideTree();
        if (energyValid) {
            RelocateControl(energyContainer!, energyCounter, center, scale);
            moved.Add(energyContainer!);
            visuals.Add(energyCounter != null && GodotObject.IsInstanceValid(energyCounter) ? energyCounter : energyContainer!);
        }

        float nextX = center.X + 86f * scale + 16f;
        foreach (var field in new[] { StarCounterField, FoolCombatUiField }) {
            if (field?.GetValue(ui) is not Control extra || !GodotObject.IsInstanceValid(extra) || !extra.IsInsideTree()) continue;
            visuals.Add(extra);
            if (energyValid && energyContainer!.IsAncestorOf(extra)) continue;
            RelocateControl(extra, null, new Vector2(nextX, center.Y), scale);
            moved.Add(extra);
            nextX += 72f * scale + 12f;
        }

        Rect2? bounds = null;
        foreach (var v in visuals) {
            if (!v.IsVisibleInTree()) continue;
            var r = v.GetGlobalRect();
            if (r.Size.X is < 4f or > 400f || r.Size.Y is < 4f or > 400f) continue;
            bounds = bounds is Rect2 b ? b.Merge(r) : r;
        }
        if (bounds is not Rect2 group) {
            ResourceGroupSize = Vector2.Zero;
            return;
        }
        var shift = new Vector2(slot.Position.X + pad - group.Position.X, slot.End.Y - pad - group.End.Y);
        if (shift.LengthSquared() > 0.25f) {
            foreach (var c in moved) c.GlobalPosition += shift;
        }
        ResourceGroupSize = group.Size;
    }

    private static readonly PropertyInfo? PingButtonProp =
        typeof(NCombatUi).GetProperty("PingButton", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
    private static readonly PropertyInfo? EndTurnShowPosProp =
        typeof(NEndTurnButton).GetProperty("ShowPos", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
    private static readonly PropertyInfo? PingShowPosProp =
        typeof(NPingButton).GetProperty("ShowPos", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);

    private void RelocateEndTurn(NCombatUi ui, Rect2 slot, float scale) {
        const float pad = 2f;
        float endTurnWidth = EndTurnGroupSize.X > 24f ? EndTurnGroupSize.X : 196f * scale;
        float endTurnHeight = EndTurnGroupSize.Y > 20f ? EndTurnGroupSize.Y : 78f * scale;

        if (ui.EndTurnButton is { } endTurn && GodotObject.IsInstanceValid(endTurn) && endTurn.IsInsideTree()) {
            var desiredBottomRight = new Vector2(slot.End.X - pad, slot.End.Y - pad);
            if (RelocateTweenedButton(endTurn, EndTurnStateField, EndTurnTweenField, EndTurnVisualsField,
                    desiredBottomRight, scale, ref endTurnRelocateTween) is Vector2 measured) {
                EndTurnGroupSize = measured;
                endTurnWidth = measured.X;
                endTurnHeight = measured.Y;
            }
        }

        if (PingButtonProp?.GetValue(ui) is NPingButton ping && GodotObject.IsInstanceValid(ping) && ping.IsInsideTree() && ping.IsVisibleInTree()) {
            // In multiplayer, place the native Ping button cleanly to the left of End Turn on the same bottom line.
            float pingRight = slot.End.X - pad - endTurnWidth - 8f;
            var pingBottomRight = new Vector2(pingRight, slot.End.Y - pad);
            RelocateTweenedButton(ping, PingStateField, PingTweenField, PingVisualsField,
                pingBottomRight, scale, ref pingRelocateTween, verticalCenterY: slot.End.Y - pad - endTurnHeight * 0.5f);
        }
    }

    private Vector2? RelocateTweenedButton(
        Control ctrl,
        FieldInfo? stateField,
        FieldInfo? tweenField,
        FieldInfo? visualsField,
        Vector2 desiredBottomRight,
        float scale,
        ref Tween? ourTween,
        float? verticalCenterY = null) {
        if (!savedTransforms.ContainsKey(ctrl))
            savedTransforms[ctrl] = new SavedTransform(ctrl.Position, ctrl.Scale, ctrl.PivotOffset);

        bool isHidden = string.Equals(stateField?.GetValue(ctrl)?.ToString(), "Hidden", StringComparison.Ordinal);
        if (isHidden) {
            // Let STS2's native AnimOut() slide the button offscreen during enemy turns without interference.
            ourTween = null;
            return null;
        }

        var desiredScale = new Vector2(scale, scale);
        if ((ctrl.Scale - desiredScale).LengthSquared() > 0.0001f)
            ctrl.Scale = desiredScale;

        var visuals = visualsField?.GetValue(ctrl) as Control;
        var rect = MeasureControlRect(ctrl, visuals);
        if (rect.Size.X is < 16f or > 520f || rect.Size.Y is < 14f or > 300f)
            return null;

        float targetBottomY = verticalCenterY is float cy
            ? Math.Min(desiredBottomRight.Y, cy + rect.Size.Y * 0.5f)
            : desiredBottomRight.Y;
        var delta = new Vector2(desiredBottomRight.X - rect.End.X, targetBottomY - rect.End.Y);

        var activeTween = tweenField?.GetValue(ctrl) as Tween;
        bool tweenRunning = activeTween != null && GodotObject.IsInstanceValid(activeTween) && activeTween.IsRunning();
        if (tweenRunning) {
            if (!ReferenceEquals(activeTween, ourTween)) {
                // STS2's AnimIn() just started sliding toward the old ShowPos: redirect smoothly to our bottom-right slot.
                var targetPos = ComputeLocalTarget(ctrl, delta);
                activeTween!.Kill();
                var tween = ctrl.CreateTween();
                tween.TweenProperty(ctrl, "position", targetPos, 0.25f)
                    .SetEase(Tween.EaseType.Out)
                    .SetTrans(Tween.TransitionType.Expo);
                ourTween = tween;
                try { tweenField?.SetValue(ctrl, tween); } catch (Exception) { }
            }
        } else {
            ourTween = null;
            if (delta.LengthSquared() > 0.25f)
                ctrl.GlobalPosition += delta;
        }
        return rect.Size;
    }

    private static Rect2 MeasureControlRect(Control ctrl, Control? visualChild) {
        if (ctrl.Size.X is > 24f and < 520f && ctrl.Size.Y is > 16f and < 300f)
            return ctrl.GetGlobalRect();
        if (visualChild != null && GodotObject.IsInstanceValid(visualChild) && visualChild.Size.X > 16f && visualChild.Size.Y > 14f)
            return visualChild.GetGlobalRect();
        return ctrl.GetGlobalRect();
    }

    private static Vector2 ComputeLocalTarget(Control ctrl, Vector2 globalDelta) {
        var start = ctrl.Position;
        ctrl.GlobalPosition += globalDelta;
        var target = ctrl.Position;
        ctrl.Position = start;
        return target;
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
        handLayout.Restore();
        if (!active && savedModulate.Count == 0 && savedFilters.Count == 0 && savedTransforms.Count == 0) return;
        active = false;
        if (endTurnRelocateTween != null && GodotObject.IsInstanceValid(endTurnRelocateTween))
            endTurnRelocateTween.Kill();
        if (pingRelocateTween != null && GodotObject.IsInstanceValid(pingRelocateTween))
            pingRelocateTween.Kill();
        endTurnRelocateTween = null;
        pingRelocateTween = null;
        ResourceGroupSize = Vector2.Zero;
        EndTurnGroupSize = Vector2.Zero;
        foreach (var (item, orig) in savedModulate)
            if (GodotObject.IsInstanceValid(item)) item.Modulate = orig;
        foreach (var (ctrl, filter) in savedFilters)
            if (GodotObject.IsInstanceValid(ctrl)) ctrl.MouseFilter = filter;
        foreach (var (ctrl, t) in savedTransforms) {
            if (!GodotObject.IsInstanceValid(ctrl)) continue;
            ctrl.PivotOffset = t.PivotOffset;
            ctrl.Scale = t.Scale;
            if (!TryRestoreNativeShowPos(ctrl))
                ctrl.Position = t.Position;
        }
        savedModulate.Clear();
        savedFilters.Clear();
        savedTransforms.Clear();
    }

    private static bool TryRestoreNativeShowPos(Control ctrl) {
        try {
            if (ctrl is NEndTurnButton) {
                if (string.Equals(EndTurnStateField?.GetValue(ctrl)?.ToString(), "Hidden", StringComparison.Ordinal))
                    return true; // Leave hidden offscreen rather than popping back in during enemy turn.
                if (EndTurnShowPosProp?.GetValue(ctrl) is Vector2 showPos && showPos.LengthSquared() > 1f) {
                    ctrl.Position = showPos;
                    return true;
                }
            } else if (ctrl is NPingButton) {
                if (string.Equals(PingStateField?.GetValue(ctrl)?.ToString(), "Hidden", StringComparison.Ordinal))
                    return true;
                if (PingShowPosProp?.GetValue(ctrl) is Vector2 showPos && showPos.LengthSquared() > 1f) {
                    ctrl.Position = showPos;
                    return true;
                }
            }
        } catch (Exception) { }
        return false;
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
