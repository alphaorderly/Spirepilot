using System;

namespace SpireVisorBridge;

internal static class RibbonLayout {
    // Cards may shrink during tweens. Keep the aura and badge even if the ribbon cannot fit.
    public static bool TryWidth(float cardWidth, float contentWidth, out float width) {
        const float minPadding = 16f;
        float available = Math.Min(212f, cardWidth * 0.96f);
        width = 0f;
        if (!float.IsFinite(cardWidth) || !float.IsFinite(contentWidth)
            || contentWidth < 0f || available < contentWidth + minPadding) return false;

        float preferred = Math.Max(contentWidth + 64f, cardWidth * 0.62f);
        width = Math.Clamp(preferred, Math.Min(124f, available), available);
        return true;
    }
}
