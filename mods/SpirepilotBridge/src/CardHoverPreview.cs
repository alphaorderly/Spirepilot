using System;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.UI;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Cards;

namespace SpirepilotBridge;

// Shared enlarged card hover preview used by the left draw-pile tracker, right discard-pile tracker, and top-right ally hands.
// Reuses one native NCard when possible and falls back to a styled portrait+description panel on error.
internal sealed class CardHoverPreview : IDisposable {
    internal enum Placement {
        Right,
        Left,
        Below
    }

    private readonly Control root;
    private readonly Control nativeLayer = new() { MouseFilter = Control.MouseFilterEnum.Ignore, ZIndex = 120, Visible = false };
    private NCard? nativeCard;
    private bool nativeFailed;

    private readonly PanelContainer fallback = new() { MouseFilter = Control.MouseFilterEnum.Ignore, ZIndex = 120, Visible = false };
    private readonly TextureRect art = new() {
        CustomMinimumSize = new Vector2(180, 136),
        ExpandMode = TextureRect.ExpandModeEnum.IgnoreSize,
        StretchMode = TextureRect.StretchModeEnum.KeepAspectCentered,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    private readonly Label titleLabel = HudStyle.Label(true);
    private readonly Label costLabel = HudStyle.Label(true);
    private readonly Label typeLabel = HudStyle.Label();
    private readonly RichTextLabel descLabel = HudStyle.RichLabel();

    private CardModel? currentCard;
    private PileType currentPile;
    private Control? currentAnchor;
    private Control? currentEdgeAnchor;
    private Placement placement = Placement.Right;
    private int fontSize = 14;

    public CardHoverPreview(Control hudRoot) {
        root = hudRoot;
        root.AddChild(nativeLayer);

        fallback.AddThemeStyleboxOverride("panel", HudStyle.Box(HudStyle.Slate, HudStyle.Gold, 10, 10));
        var box = new VBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        box.AddThemeConstantOverride("separation", 6);
        fallback.AddChild(box);

        var header = new HBoxContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        header.AddThemeConstantOverride("separation", 6);
        costLabel.AddThemeStyleboxOverride("normal", HudStyle.Chip(HudStyle.Bronze, HudStyle.Gold, 6, 2, 8));
        costLabel.HorizontalAlignment = HorizontalAlignment.Center;
        titleLabel.SizeFlagsHorizontal = Control.SizeFlags.ExpandFill;
        titleLabel.AutowrapMode = TextServer.AutowrapMode.WordSmart;
        header.AddChild(costLabel);
        header.AddChild(titleLabel);
        box.AddChild(header);

        var artFrame = new PanelContainer { MouseFilter = Control.MouseFilterEnum.Ignore };
        artFrame.AddThemeStyleboxOverride("panel", HudStyle.Chip(HudStyle.Shadow, HudStyle.Iron, 3, 3, 4));
        artFrame.AddChild(art);
        box.AddChild(artFrame);

        typeLabel.AddThemeColorOverride("font_color", HudStyle.Muted);
        typeLabel.HorizontalAlignment = HorizontalAlignment.Center;
        box.AddChild(typeLabel);

        descLabel.CustomMinimumSize = new Vector2(196, 0);
        descLabel.AddThemeColorOverride("default_color", HudStyle.Ink);
        box.AddChild(descLabel);

        root.AddChild(fallback);
    }

    public void SetFontSize(int size) {
        fontSize = Math.Clamp(size, 12, 24);
        titleLabel.AddThemeFontSizeOverride("font_size", fontSize + 2);
        costLabel.AddThemeFontSizeOverride("font_size", fontSize);
        typeLabel.AddThemeFontSizeOverride("font_size", Math.Max(11, fontSize - 2));
        descLabel.AddThemeFontSizeOverride("normal_font_size", fontSize);
        descLabel.AddThemeFontSizeOverride("bold_font_size", fontSize);
    }

    public void Show(CardModel card, PileType pile, Control anchor, Placement side, bool ko, Control? edgeAnchor = null) {
        if (!GodotObject.IsInstanceValid(root) || !GodotObject.IsInstanceValid(nativeLayer) || !GodotObject.IsInstanceValid(fallback)) return;
        currentCard = card;
        currentPile = pile;
        currentAnchor = anchor;
        currentEdgeAnchor = edgeAnchor;
        placement = side;

        if (!nativeFailed && TryShowNative(card, pile)) {
            fallback.Visible = false;
            nativeLayer.Visible = true;
            PositionNative();
            return;
        }
        nativeLayer.Visible = false;
        ShowFallback(card, pile, ko);
        fallback.Visible = true;
        PositionControl(fallback, fallback.GetCombinedMinimumSize());
    }

    public void Hide(CardModel? onlyIfCard = null) {
        if (onlyIfCard != null && !ReferenceEquals(currentCard, onlyIfCard)) return;
        currentCard = null;
        currentAnchor = null;
        currentEdgeAnchor = null;
        if (GodotObject.IsInstanceValid(nativeLayer)) nativeLayer.Visible = false;
        if (GodotObject.IsInstanceValid(fallback)) fallback.Visible = false;
    }

    public void RefreshPosition() {
        if (!GodotObject.IsInstanceValid(nativeLayer) || !GodotObject.IsInstanceValid(fallback)) return;
        if (currentCard == null || currentAnchor == null || !GodotObject.IsInstanceValid(currentAnchor) || !currentAnchor.IsVisibleInTree()) {
            Hide();
            return;
        }
        if (nativeLayer.Visible) PositionNative();
        else if (fallback.Visible) PositionControl(fallback, fallback.GetCombinedMinimumSize());
    }

    private bool TryShowNative(CardModel card, PileType pile) {
        try {
            if (nativeCard == null || !GodotObject.IsInstanceValid(nativeCard)) {
                nativeCard = NCard.Create(card, ModelVisibility.Visible);
                if (nativeCard == null) { nativeFailed = true; return false; }
                nativeLayer.AddChild(nativeCard);
                DisableMouseRecursive(nativeCard);
            } else {
                nativeCard.Model = card;
            }
            nativeCard.UpdateVisuals(pile, CardPreviewMode.Normal);
            DisableMouseRecursive(nativeCard);
            return true;
        } catch (Exception) {
            nativeFailed = true;
            if (nativeCard != null && GodotObject.IsInstanceValid(nativeCard)) nativeCard.QueueFree();
            nativeCard = null;
            return false;
        }
    }

    private void ShowFallback(CardModel card, PileType pile, bool ko) {
        string cost = FormatCardCost(card);
        costLabel.Visible = cost.Length > 0;
        HudStyle.SetText(costLabel, cost);
        HudStyle.SetText(titleLabel, card.Title);
        titleLabel.AddThemeColorOverride("font_color", card.CurrentUpgradeLevel > 0 ? HudStyle.Positive : HudStyle.Ink);
        try { art.Texture = card.Portrait; } catch (Exception) { art.Texture = null; }
        HudStyle.SetText(typeLabel, CardTypeLabel(card.Type, ko));
        typeLabel.AddThemeColorOverride("font_color", HudStyle.CardTypeColor(card.Type));
        string desc = RunReader.Text(() => card.GetDescriptionForPile(pile, null), "");
        HudStyle.SetRichText(descLabel, HudStyle.GameRichText(desc, fontSize));
        fallback.Size = fallback.GetCombinedMinimumSize();
    }

    private void PositionNative() {
        if (nativeCard == null || !GodotObject.IsInstanceValid(nativeCard)) return;
        var viewport = root.GetViewportRect().Size;
        float scale = Math.Clamp(viewport.Y / 1080f * 0.78f, 0.56f, 0.88f);
        nativeCard.Scale = new Vector2(scale, scale);

        Vector2 baseSize = nativeCard.GetCurrentSize();
        if (baseSize.X < 40 || baseSize.Y < 60) baseSize = new Vector2(300, 422);
        Vector2 visualSize = baseSize * scale;
        Vector2 target = ComputeTargetPosition(visualSize);

        // NCard's visual Body is centered at its local origin in STS2; align by actual Body rect if available.
        nativeLayer.Position = Vector2.Zero;
        nativeCard.Position = target + visualSize * 0.5f;
        if (nativeCard.Body is { } body && GodotObject.IsInstanceValid(body)) {
            var actual = body.GetGlobalRect();
            if (actual.Size.X > 20 && actual.Size.Y > 20) {
                var targetRect = new Rect2(ComputeTargetPosition(actual.Size), actual.Size);
                nativeCard.Position += targetRect.Position - actual.Position;
            }
        }
    }

    private void PositionControl(Control control, Vector2 size) {
        control.Size = size;
        control.Position = ComputeTargetPosition(size);
    }

    private Vector2 ComputeTargetPosition(Vector2 previewSize) {
        var viewport = root.GetViewportRect().Size;
        const float margin = 12f, gap = 10f;
        if (currentAnchor == null || !GodotObject.IsInstanceValid(currentAnchor))
            return new Vector2(margin, margin);
        var rect = currentAnchor.GetGlobalRect();
        var edgeRect = currentEdgeAnchor != null && GodotObject.IsInstanceValid(currentEdgeAnchor) && currentEdgeAnchor.IsVisibleInTree()
            ? currentEdgeAnchor.GetGlobalRect()
            : rect;
        float x, y;
        if (placement == Placement.Right) {
            x = edgeRect.End.X + gap;
            if (x + previewSize.X > viewport.X - margin) x = edgeRect.Position.X - previewSize.X - gap;
            y = rect.GetCenter().Y - previewSize.Y * 0.5f;
        } else if (placement == Placement.Left) {
            x = edgeRect.Position.X - previewSize.X - gap;
            if (x < margin) x = edgeRect.End.X + gap;
            y = rect.GetCenter().Y - previewSize.Y * 0.5f;
        } else {
            x = rect.GetCenter().X - previewSize.X * 0.5f;
            y = rect.End.Y + gap;
            if (y + previewSize.Y > viewport.Y - margin) y = rect.Position.Y - previewSize.Y - gap;
        }
        x = Math.Clamp(x, margin, Math.Max(margin, viewport.X - previewSize.X - margin));
        y = Math.Clamp(y, margin, Math.Max(margin, viewport.Y - previewSize.Y - margin));
        return new Vector2(x, y);
    }

    private static void DisableMouseRecursive(Node node) {
        if (node is Control c) c.MouseFilter = Control.MouseFilterEnum.Ignore;
        for (int i = 0; i < node.GetChildCount(); i++) DisableMouseRecursive(node.GetChild(i));
    }

    public static (string Energy, string Star) FormatCardCostParts(CardModel card) {
        string energy = "";
        if (card.EnergyCost.CostsX) energy = "X";
        else {
            int e = card.EnergyCost.GetWithModifiers(CostModifiers.All);
            if (e >= 0) energy = e.ToString();
        }
        string star = "";
        if (card.HasStarCostX) star = "X";
        else {
            int s = card.GetStarCostWithModifiers();
            if (s > 0) star = s.ToString();
        }
        return (energy, star);
    }

    public static string FormatCardCost(CardModel card) {
        var (energy, star) = FormatCardCostParts(card);
        if (energy.Length > 0 && star.Length > 0) return energy + "+" + star;
        if (energy.Length > 0) return energy;
        if (star.Length > 0) return star;
        return "-";
    }

    public static string CardTypeLabel(CardType type, bool ko) => type switch {
        CardType.Power => ko ? "파워" : "Power",
        CardType.Attack => ko ? "공격" : "Attack",
        CardType.Skill => ko ? "스킬" : "Skill",
        CardType.Curse or CardType.Status => ko ? "저주·상태" : "Curse / Status",
        CardType.Quest => ko ? "퀘스트" : "Quest",
        _ => ko ? "기타" : "Other"
    };

    public void Dispose() {
        Hide();
        if (nativeCard != null && GodotObject.IsInstanceValid(nativeCard)) nativeCard.QueueFree();
        nativeCard = null;
        if (GodotObject.IsInstanceValid(nativeLayer)) nativeLayer.QueueFree();
        if (GodotObject.IsInstanceValid(fallback)) fallback.QueueFree();
    }
}
