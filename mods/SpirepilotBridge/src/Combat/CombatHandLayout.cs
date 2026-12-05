using System;
using System.Collections.Generic;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;

namespace SpirepilotBridge;

// Replaces vanilla STS2's overlapping fanned hand arc with a compact, flat (0 deg),
// non-overlapping horizontal row centered cleanly inside the clear corridor between
// the left Draw Pile dock and right Discard / End Turn dock.
// - Every card in hand (up to 10 cards on 1080p) is laid out upright with 100% of its
//   art, cost, title, and text visible above the bottom edge (not half-buried below screen).
// - Hovering any card smoothly enlarges it in place (clamped inside the center corridor)
//   without shoving neighbor cards sideways or colliding with side docks.
// - Completely non-destructive: Restore() disconnects signals and triggers native RefreshLayout().
internal sealed class CombatHandLayout : IDisposable {
    private readonly record struct SavedCardState(Vector2 Position, Vector2 Scale, float RotationDegrees);

    private static readonly FieldInfo? TargetScaleField =
        typeof(NHandCardHolder).GetField("_targetScale", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? ScaleCancelField =
        typeof(NHandCardHolder).GetField("_scaleCancelToken", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? AngleCancelField =
        typeof(NHandCardHolder).GetField("_angleCancelToken", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? HandDisabledField =
        typeof(NPlayerHand).GetField("_isDisabled", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? HandDisablePosField =
        typeof(NPlayerHand).GetField("_disablePosition", BindingFlags.Static | BindingFlags.NonPublic);

    private const float DefaultCardWidth = 300f;
    private const float DefaultCardHeight = 422f;
    private const float BottomMargin = 8f;
    private const float HoverBottomMargin = 6f;
    private const float MaxRestScale = 0.56f;
    private const float MinNoOverlapScale = 0.34f;
    private const float MaxHeightFraction = 0.228f;

    private NPlayerHand? boundHand;
    private Control? boundContainer;
    private readonly HashSet<NHandCardHolder> hookedHolders = new();
    private readonly Dictionary<NHandCardHolder, SavedCardState> lastRendered = new();
    private NHandCardHolder? lastFocused;
    private Rect2 currentSlot;
    private bool active;
    private bool deferredQueued;

    public void Sync(Rect2 handSlot) {
        if (handSlot.Size.X < 120f || handSlot.Size.Y < 120f) return;
        currentSlot = handSlot;
        active = true;

        var hand = NPlayerHand.Instance;
        if (hand == null || !GodotObject.IsInstanceValid(hand) || !hand.IsInsideTree()) {
            UnbindHand();
            return;
        }
        var container = hand.CardHolderContainer;
        if (container == null || !GodotObject.IsInstanceValid(container) || !container.IsInsideTree()) {
            UnbindHand();
            return;
        }

        if (!ReferenceEquals(boundHand, hand) || !ReferenceEquals(boundContainer, container)) {
            UnbindHand();
            BindHand(hand, container);
        }

        HookActiveHolders(hand);
        ApplyLayout(hand, container, preserveRendered: false);
        SnapshotRendered(hand);
        PruneDead(hand);
    }

    public void Restore() {
        bool wasActive = active || boundHand != null || hookedHolders.Count > 0;
        active = false;
        deferredQueued = false;
        var handToRestore = boundHand ?? NPlayerHand.Instance;
        UnbindHand();
        lastRendered.Clear();
        lastFocused = null;
        if (!wasActive) return;
        try {
            if (handToRestore != null && GodotObject.IsInstanceValid(handToRestore) && handToRestore.IsInsideTree())
                handToRestore.ForceRefreshCardIndices();
        } catch (Exception) { }
    }

    private void BindHand(NPlayerHand hand, Control container) {
        boundHand = hand;
        boundContainer = container;
        container.ChildEnteredTree += OnContainerChildEntered;
        container.ChildExitingTree += OnContainerChildExiting;
    }

    private void UnbindHand() {
        if (boundContainer != null && GodotObject.IsInstanceValid(boundContainer)) {
            try { boundContainer.ChildEnteredTree -= OnContainerChildEntered; } catch (Exception) { }
            try { boundContainer.ChildExitingTree -= OnContainerChildExiting; } catch (Exception) { }
        }
        foreach (var holder in hookedHolders) {
            if (!GodotObject.IsInstanceValid(holder)) continue;
            try { holder.HolderFocused -= OnHolderFocusChanged; } catch (Exception) { }
            try { holder.HolderUnfocused -= OnHolderFocusChanged; } catch (Exception) { }
        }
        hookedHolders.Clear();
        boundHand = null;
        boundContainer = null;
    }

    private void HookActiveHolders(NPlayerHand hand) {
        IReadOnlyList<NHandCardHolder> holders;
        try { holders = hand.ActiveHolders; } catch (Exception) { return; }
        for (int i = 0; i < holders.Count; i++) {
            var holder = holders[i];
            if (holder == null || !GodotObject.IsInstanceValid(holder) || !holder.IsInsideTree()) continue;
            if (!hookedHolders.Add(holder)) continue;
            // Connected after NPlayerHand.AddCardHolder's own signal connections so our
            // handler runs immediately after NPlayerHand.RefreshLayout() in the same frame.
            holder.HolderFocused += OnHolderFocusChanged;
            holder.HolderUnfocused += OnHolderFocusChanged;
        }
    }

    private void OnContainerChildEntered(Node _) => QueueDeferredApply();
    private void OnContainerChildExiting(Node _) => QueueDeferredApply();

    private void QueueDeferredApply() {
        if (!active || deferredQueued) return;
        deferredQueued = true;
        Callable.From(ApplyDeferred).CallDeferred();
    }

    private void ApplyDeferred() => Diagnostics.Guard("handLayout.deferred", () => {
        deferredQueued = false;
        if (!active) return;
        var hand = boundHand;
        var container = boundContainer;
        if (hand == null || container == null || !GodotObject.IsInstanceValid(hand) || !GodotObject.IsInstanceValid(container) || !container.IsInsideTree())
            return;
        HookActiveHolders(hand);
        ApplyLayout(hand, container, preserveRendered: true);
        SnapshotRendered(hand);
    });

    private void OnHolderFocusChanged(NHandCardHolder _) => Diagnostics.Guard("handLayout.focus", () => {
        if (!active) return;
        var hand = boundHand;
        var container = boundContainer;
        if (hand == null || container == null || !GodotObject.IsInstanceValid(hand) || !GodotObject.IsInstanceValid(container) || !container.IsInsideTree())
            return;
        ApplyLayout(hand, container, preserveRendered: true);
        SnapshotRendered(hand);
    });

    private void ApplyLayout(NPlayerHand hand, Control container, bool preserveRendered) {
        IReadOnlyList<NHandCardHolder> holders;
        try { holders = hand.ActiveHolders; } catch (Exception) { return; }
        int count = holders.Count;
        if (count <= 0) {
            lastFocused = null;
            return;
        }

        Vector2 baseSize = MeasureBaseCardSize(holders);
        float cardW = baseSize.X;
        float cardH = baseSize.Y;
        float handLeft = currentSlot.Position.X;
        float handRight = currentSlot.End.X;
        float viewportBottom = currentSlot.End.Y;
        float availW = Math.Max(200f, handRight - handLeft);
        float centerX = (handLeft + handRight) * 0.5f;

        // Comfortable spacing for normal hands, tight clean gaps for full 9-10 card hands.
        float gap = count <= 6 ? 8f : count <= 8 ? 6f : 4f;
        float maxByHeight = Math.Clamp((viewportBottom * MaxHeightFraction) / cardH, 0.38f, 0.60f);
        float capScale = Math.Min(MaxRestScale, maxByHeight);
        float fitScale = (availW - gap * Math.Max(0, count - 1)) / (count * cardW);

        float restScaleScalar;
        float stepX;
        if (fitScale >= MinNoOverlapScale) {
            restScaleScalar = Math.Min(capScale, fitScale);
            stepX = cardW * restScaleScalar + gap;
        } else {
            restScaleScalar = Math.Min(capScale, MinNoOverlapScale);
            float scaledW = cardW * restScaleScalar;
            stepX = count > 1 ? Math.Max(24f, (availW - scaledW) / (count - 1)) : 0f;
        }

        float hoverScaleScalar = Math.Clamp(restScaleScalar * 1.48f, 0.78f, 0.86f);
        if (hoverScaleScalar < restScaleScalar + 0.14f)
            hoverScaleScalar = Math.Min(0.92f, restScaleScalar + 0.14f);

        var restScale = new Vector2(restScaleScalar, restScaleScalar);
        var hoverScale = new Vector2(hoverScaleScalar, hoverScaleScalar);

        // Compute resting container transform (excluding NPlayerHand's own AnimDisable / AnimOut shift
        // so enemy-turn lowering and end-of-combat exit animations continue to work naturally).
        var containerXform = container.GetGlobalTransformWithCanvas();
        var parentXform = hand.GetParent() is CanvasItem parentItem
            ? parentItem.GetGlobalTransformWithCanvas()
            : Transform2D.Identity;
        var handShiftGlobal = parentXform.BasisXform(hand.Position);
        var restingContainerXform = new Transform2D(
            containerXform.X,
            containerXform.Y,
            containerXform.Origin - handShiftGlobal
        );
        if (!LayoutMath.TryAffineInverse(restingContainerXform, out var toContainerLocal)) return;

        float restGlobalY = viewportBottom - BottomMargin - cardH * restScaleScalar * 0.5f;
        float hoverHalfW = cardW * hoverScaleScalar * 0.5f;
        float hoverGlobalY = viewportBottom - HoverBottomMargin - cardH * hoverScaleScalar * 0.5f;
        float rowSpan = stepX * Math.Max(0, count - 1);
        float firstX = centerX - rowSpan * 0.5f;

        var focused = hand.FocusedHolder;
        bool focusChanged = !ReferenceEquals(focused, lastFocused);
        bool isDisabled = IsHandDisabled(hand);
        Vector2 disablePos = isDisabled ? GetDisablePosition() : Vector2.Zero;

        for (int i = 0; i < count; i++) {
            var holder = holders[i];
            if (holder == null || !GodotObject.IsInstanceValid(holder) || !holder.IsInsideTree()) continue;

            Vector2 hitboxCenterLocal = MeasureHitboxCenterOffset(holder);
            float slotGlobalX = firstX + stepX * i;
            bool isFocused = ReferenceEquals(holder, focused);

            if (isFocused) {
                float clampedHoverX = availW >= cardW * hoverScaleScalar
                    ? Math.Clamp(slotGlobalX, handLeft + hoverHalfW, handRight - hoverHalfW)
                    : centerX;
                Vector2 hoverLocal = toContainerLocal * new Vector2(clampedHoverX, hoverGlobalY)
                    - hitboxCenterLocal * hoverScaleScalar;
                if (isDisabled) hoverLocal -= disablePos;

                float startX = preserveRendered && lastRendered.TryGetValue(holder, out var prevFocused)
                    ? prevFocused.Position.X
                    : holder.Position.X;

                bool scaleMismatch = (holder.Scale - hoverScale).LengthSquared() > 0.0001f;
                bool angleMismatch = MathF.Abs(holder.RotationDegrees) > 0.05f || MathF.Abs(holder.TargetAngle) > 0.05f;
                bool targetMismatch = (holder.TargetPosition - hoverLocal).LengthSquared() > 0.25f;

                if (angleMismatch) holder.SetAngleInstantly(0f);
                if (scaleMismatch) holder.SetScaleInstantly(hoverScale);
                if (focusChanged || targetMismatch || preserveRendered) {
                    holder.Position = new Vector2(startX, hoverLocal.Y);
                    holder.SetTargetPosition(hoverLocal);
                }
            } else {
                Vector2 restLocal = toContainerLocal * new Vector2(slotGlobalX, restGlobalY)
                    - hitboxCenterLocal * restScaleScalar;

                bool posNeeds = (holder.TargetPosition - restLocal).LengthSquared() > 0.25f;
                bool angNeeds = MathF.Abs(holder.TargetAngle) > 0.05f
                    || (MathF.Abs(holder.RotationDegrees) > 0.25f && !IsAngleAnimating(holder));
                bool scaleNeeds = TargetScaleNeedsUpdate(holder, restScale);

                if (preserveRendered && lastRendered.TryGetValue(holder, out var prev)) {
                    // Undo NPlayerHand.RefreshLayout()'s synchronous 1-frame vanilla lerp nudge
                    // before redirecting targets so neighbor cards stay completely rock-steady.
                    holder.Position = prev.Position;
                    holder.Scale = prev.Scale;
                    holder.RotationDegrees = prev.RotationDegrees;
                    posNeeds = posNeeds || (holder.Position - restLocal).LengthSquared() > 0.25f;
                    scaleNeeds = scaleNeeds || (holder.Scale - restScale).LengthSquared() > 0.0002f;
                    angNeeds = angNeeds || MathF.Abs(holder.RotationDegrees) > 0.05f;
                }

                if (posNeeds) holder.SetTargetPosition(restLocal);
                if (scaleNeeds) holder.SetTargetScale(restScale);
                if (angNeeds) holder.SetTargetAngle(0f);
            }
        }
        lastFocused = focused;
    }

    private void SnapshotRendered(NPlayerHand hand) {
        IReadOnlyList<NHandCardHolder> holders;
        try { holders = hand.ActiveHolders; } catch (Exception) { return; }
        for (int i = 0; i < holders.Count; i++) {
            var holder = holders[i];
            if (holder == null || !GodotObject.IsInstanceValid(holder) || !holder.IsInsideTree()) continue;
            lastRendered[holder] = new SavedCardState(holder.Position, holder.Scale, holder.RotationDegrees);
        }
    }

    private void PruneDead(NPlayerHand hand) {
        if (hookedHolders.Count == 0 && lastRendered.Count == 0) return;
        HashSet<NHandCardHolder>? activeSet = null;
        try {
            var activeHolders = hand.ActiveHolders;
            activeSet = new HashSet<NHandCardHolder>(activeHolders.Count);
            for (int i = 0; i < activeHolders.Count; i++) activeSet.Add(activeHolders[i]);
        } catch (Exception) { }

        List<NHandCardHolder>? deadHooked = null;
        foreach (var h in hookedHolders) {
            if (!GodotObject.IsInstanceValid(h) || !h.IsInsideTree())
                (deadHooked ??= new List<NHandCardHolder>()).Add(h);
        }
        if (deadHooked != null) {
            foreach (var h in deadHooked) {
                if (GodotObject.IsInstanceValid(h)) {
                    try {
                        h.HolderFocused -= OnHolderFocusChanged;
                        h.HolderUnfocused -= OnHolderFocusChanged;
                    } catch (Exception) { }
                }
                hookedHolders.Remove(h);
            }
        }

        List<NHandCardHolder>? deadRendered = null;
        foreach (var h in lastRendered.Keys) {
            if (!GodotObject.IsInstanceValid(h) || !h.IsInsideTree() || (activeSet != null && !activeSet.Contains(h)))
                (deadRendered ??= new List<NHandCardHolder>()).Add(h);
        }
        if (deadRendered != null) {
            foreach (var h in deadRendered) lastRendered.Remove(h);
        }
    }

    private static Vector2 MeasureBaseCardSize(IReadOnlyList<NHandCardHolder> holders) {
        for (int i = 0; i < holders.Count; i++) {
            var hb = holders[i]?.Hitbox;
            if (hb == null || !GodotObject.IsInstanceValid(hb)) continue;
            var s = hb.Size;
            if (s.X is >= 120f and <= 600f && s.Y is >= 160f and <= 800f)
                return s;
        }
        return new Vector2(DefaultCardWidth, DefaultCardHeight);
    }

    private static Vector2 MeasureHitboxCenterOffset(NHandCardHolder holder) {
        var hb = holder.Hitbox;
        if (hb == null || !GodotObject.IsInstanceValid(hb)) return Vector2.Zero;
        var s = hb.Size;
        if (s.X < 40f || s.Y < 40f) return Vector2.Zero;
        return hb.Position + s * 0.5f;
    }

    private static bool TargetScaleNeedsUpdate(NHandCardHolder holder, Vector2 desired) {
        try {
            if (TargetScaleField?.GetValue(holder) is Vector2 currentTarget) {
                if ((currentTarget - desired).LengthSquared() > 0.0001f) return true;
                // SetScaleInstantly() updates holder.Scale without updating _targetScale; catch that case too.
                return (holder.Scale - desired).LengthSquared() > 0.0004f && !IsScaleAnimating(holder);
            }
        } catch (Exception) { }
        return (holder.Scale - desired).LengthSquared() > 0.0004f;
    }

    private static bool IsScaleAnimating(NHandCardHolder holder) {
        try {
            return ScaleCancelField?.GetValue(holder) is System.Threading.CancellationTokenSource cts && !cts.IsCancellationRequested;
        } catch (Exception) { return false; }
    }

    private static bool IsAngleAnimating(NHandCardHolder holder) {
        try {
            return AngleCancelField?.GetValue(holder) is System.Threading.CancellationTokenSource cts && !cts.IsCancellationRequested;
        } catch (Exception) { return false; }
    }

    private static bool IsHandDisabled(NPlayerHand hand) {
        try {
            return HandDisabledField?.GetValue(hand) is bool disabled && disabled;
        } catch (Exception) { return false; }
    }

    private static Vector2 GetDisablePosition() {
        try {
            if (HandDisablePosField?.GetValue(null) is Vector2 pos) return pos;
        } catch (Exception) { }
        return new Vector2(0f, 100f);
    }

    public void Dispose() => Restore();
}
