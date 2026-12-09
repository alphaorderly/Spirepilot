using System;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Commands;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;

namespace SpireVisorBridge;

// Compact custom bottom-left Energy & Character Resource bar (50px total height; ~36px bar body + 50px octagonal socket).
// Draws the character's energy orb BEHIND the punched octagonal bezel of combat_energy_bar.png so the gem fills
// 100% of the socket edge-to-edge with zero dark gap, while displaying numeric Energy, diamond pips, and
// Regent Stars / Fool Melody indicators cleanly in one row.
internal sealed class CompactEnergyBar {
    public const float BarHeight = 50f;
    private const float BarTexW = 512f;
    private const float BarTexH = 112f;
    private const float LeftCapSrc = 120f;
    private const float RightCapSrc = 26f;
    private const float SocketCenterXSrc = 55.8f;
    private const float SocketCenterYSrc = 55.6f;
    private const float OrbDiameterSrc = 98f;
    private const float SocketClipRadiusSrc = 47.2f;
    private const float BezelInnerTopBottomXSrc = 97f;
    private const float BezelInnerMidXSrc = 110f;
    private const float BodyInnerPadYSrc = 24f;

    public readonly Control Root = new() {
        CustomMinimumSize = new Vector2(180f, BarHeight),
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseFilter = Control.MouseFilterEnum.Stop
    };

    private readonly InfoHoverTooltip tooltip;
    private readonly Func<float> getDockRightX;

    private string characterId = "";
    private int energy;
    private int maxEnergy = 3;
    private int stars;
    private bool showStars;
    private bool showMelody;
    private bool playedWah, playedCho, playedKi;
    private bool ko;
    private int fontSize = 14;
    private bool hovered;

    public CompactEnergyBar(InfoHoverTooltip infoTooltip, Func<float> dockRightXProvider) {
        tooltip = infoTooltip;
        getDockRightX = dockRightXProvider;

        Root.Draw += DrawBar;
        Root.MouseEntered += () => {
            hovered = true;
            Root.QueueRedraw();
            ShowHoverTip();
        };
        Root.MouseExited += () => {
            hovered = false;
            Root.QueueRedraw();
            tooltip.Hide(this);
        };
    }

    public void SetFontSize(int size) {
        if (fontSize == size) return;
        fontSize = size;
        Root.QueueRedraw();
    }

    public void Sync(Player? player, bool korean) {
        string nextChar = "";
        int nextEnergy = 0, nextMax = 3, nextStars = 0;
        bool nextShowStars = false, nextShowMelody = false;
        bool nextWah = false, nextCho = false, nextKi = false;

        if (player != null) {
            try { nextChar = player.Character?.Id.Entry ?? ""; } catch (Exception) { }
            if (player.PlayerCombatState is { } pcs) {
                nextEnergy = pcs.Energy;
                nextMax = Math.Max(0, pcs.MaxEnergy);
                nextStars = Math.Max(0, pcs.Stars);
                try { nextShowStars = player.Character?.ShouldAlwaysShowStarCounter == true || nextStars > 0; }
                catch (Exception) { nextShowStars = nextStars > 0; }
            }
            string lo = NormalizeChar(nextChar);
            if (lo == "fool" || lo == "the_fool") {
                nextShowMelody = true;
                try {
                    nextWah = MelodyCmd.PlayedThisTurn(player, CardTag.Wah);
                    nextCho = MelodyCmd.PlayedThisTurn(player, CardTag.Cho);
                    nextKi = MelodyCmd.PlayedThisTurn(player, CardTag.Ki);
                } catch (Exception) { }
            }
        }

        bool changed = characterId != nextChar
            || energy != nextEnergy
            || maxEnergy != nextMax
            || stars != nextStars
            || showStars != nextShowStars
            || showMelody != nextShowMelody
            || playedWah != nextWah
            || playedCho != nextCho
            || playedKi != nextKi
            || ko != korean;

        characterId = nextChar;
        energy = nextEnergy;
        maxEnergy = nextMax;
        stars = nextStars;
        showStars = nextShowStars;
        showMelody = nextShowMelody;
        playedWah = nextWah;
        playedCho = nextCho;
        playedKi = nextKi;
        ko = korean;

        if (changed) {
            Root.QueueRedraw();
            if (hovered) ShowHoverTip();
        }
    }

    private void ShowHoverTip() {
        string title = ko ? $"에너지  {energy}/{maxEnergy}" : $"Energy  {energy}/{maxEnergy}";
        string body = ko
            ? "카드를 사용하는 데 필요한 자원입니다. 매 턴 시작 시 최대치로 회복됩니다."
            : "Current energy used to play cards. Refills to maximum at the start of each turn.";
        if (showStars) {
            body += ko
                ? $"\n\n★ 별: {stars} (일부 카드의 별 비용에 사용되며 턴이 끝나도 유지됩니다.)"
                : $"\n\n★ Stars: {stars} (Used for Star-cost cards and persists between turns.)";
        }
        tooltip.Show(this, HudSkins.CombatOrbTex(characterId), title, $"{energy}/{maxEnergy}", body, CharacterAccent(characterId), Root,
            rightOfDock: true, dockRightX: getDockRightX());
    }

    private void DrawBar() {
        var s = Root.Size;
        if (s.X < 60f || s.Y < 24f) return;

        float scale = s.Y / BarTexH;
        float leftScaleX = Math.Min(scale, (s.X * 0.45f) / LeftCapSrc);
        float rightCapW = Math.Min(RightCapSrc * scale, s.X * 0.45f);
        var socketCenter = new Vector2(SocketCenterXSrc * leftScaleX, SocketCenterYSrc * scale);
        float clipRx = SocketClipRadiusSrc * leftScaleX;
        float clipRy = SocketClipRadiusSrc * scale;
        bool depleted = energy <= 0;
        Color accent = CharacterAccent(characterId);

        // 1. Dark octagonal backing behind the socket so transparent icon edges never leak bright terrain
        DrawOctagonBacking(socketCenter, clipRx, clipRy, new Color("#0c141af2"));

        // 2. Character energy orb clipped to the socket octagon BEHIND the punched bronze bezel
        //    so it fills 100% edge-to-edge with zero gap and never leaks outside the bezel's diagonal rims
        if (HudIcons.Safe(HudSkins.CombatOrbTex(characterId)) is { } orbTex) {
            Color orbMod = depleted
                ? new Color(0.58f, 0.58f, 0.64f, 0.88f)
                : hovered ? new Color(1.08f, 1.08f, 1.08f, 1f) : Colors.White;
            DrawOctagonOrb(orbTex, socketCenter, clipRx, clipRy, orbMod);
        }

        // 3. Hand-painted 3-slice Energy Bar frame ON TOP of the orb rim
        var barTex = HudIcons.Safe(HudSkins.CombatEnergyBarTex);
        if (barTex != null) {
            Color frameMod = depleted
                ? new Color(0.76f, 0.78f, 0.82f, 0.96f)
                : hovered ? new Color(1.08f, 1.06f, 1.02f, 1f) : Colors.White;
            HudSkins.DrawHorizontal3Slice(Root, barTex, new Rect2(Vector2.Zero, s), LeftCapSrc, RightCapSrc, frameMod);
        } else {
            Root.DrawRect(new Rect2(0f, s.Y * 0.14f, s.X, s.Y * 0.72f), HudStyle.StsTealDeep);
            Root.DrawRect(new Rect2(0.5f, s.Y * 0.14f + 0.5f, s.X - 1f, s.Y * 0.72f - 1f), HudStyle.StsRim, false, 1.5f);
        }

        // 4. Subtle character-tinted inner sheen conforming to the right octagonal bezel edge and flat stone interior
        float midY = s.Y * 0.5f;
        float bodyTop = BodyInnerPadYSrc * scale;
        float bodyBottom = s.Y - BodyInnerPadYSrc * scale;
        float bodyRight = s.X - Math.Max(8f, rightCapW * 0.72f);
        float leftEdgeX = barTex != null ? BezelInnerTopBottomXSrc * leftScaleX : 1.5f;
        float leftPeakX = barTex != null ? BezelInnerMidXSrc * leftScaleX : 1.5f;
        if (!depleted && bodyRight > leftPeakX + 20f) {
            float fadeEnd = leftPeakX + (bodyRight - leftPeakX) * 0.62f;
            var tintMid = new Color(accent.R, accent.G, accent.B, 0.22f);
            var tintEdge = new Color(accent.R, accent.G, accent.B, 0.08f);
            var tintEnd = new Color(accent.R, accent.G, accent.B, 0f);
            Root.DrawPolygon(
                new[] { new Vector2(leftEdgeX, bodyTop), new Vector2(fadeEnd, bodyTop), new Vector2(fadeEnd, midY), new Vector2(leftPeakX, midY) },
                new[] { tintEdge, tintEnd, tintEnd, tintMid });
            Root.DrawPolygon(
                new[] { new Vector2(leftPeakX, midY), new Vector2(fadeEnd, midY), new Vector2(fadeEnd, bodyBottom), new Vector2(leftEdgeX, bodyBottom) },
                new[] { tintMid, tintEnd, tintEnd, tintEdge });
        }

        // 5. Numeric energy readout: bold current / max
        float curX = leftPeakX + 8f;
        int curPx = Math.Clamp(fontSize + 6, 17, 24);
        int maxPx = Math.Clamp(fontSize, 12, 18);
        string curStr = energy.ToString();
        string sepStr = "/";
        string maxStr = maxEnergy.ToString();

        Color curCol = depleted ? HudStyle.Danger
            : energy > maxEnergy ? HudStyle.Positive.Lightened(.12f)
            : HudStyle.StsCream;

        float curAscent = HudStyle.Bold.GetAscent(curPx);
        float curLineH = HudStyle.Bold.GetHeight(curPx);
        float baseY = midY + (curAscent - curLineH * 0.5f) - 1f;
        var curDim = HudStyle.Bold.GetStringSize(curStr, HorizontalAlignment.Left, -1, curPx);
        DrawShadowText(HudStyle.Bold, new Vector2(curX, baseY), curStr, curPx, curCol);
        curX += curDim.X + 2f;

        var sepDim = HudStyle.Bold.GetStringSize(sepStr, HorizontalAlignment.Left, -1, maxPx);
        DrawShadowText(HudStyle.Bold, new Vector2(curX, baseY - 1.5f), sepStr, maxPx, HudStyle.Muted);
        curX += sepDim.X + 1.5f;

        var maxDim = HudStyle.Bold.GetStringSize(maxStr, HorizontalAlignment.Left, -1, maxPx);
        DrawShadowText(HudStyle.Bold, new Vector2(curX, baseY - 1.5f), maxStr, maxPx, HudStyle.Ink.Darkened(.12f));
        curX += maxDim.X + 8f;

        // 6. Right-side slot: Regent Stars OR Fool Melody pills OR subtle localized label
        float rightReservedX = bodyRight - 4f;
        if (showStars) {
            string starTxt = stars.ToString();
            int starPx = Math.Clamp(fontSize + 1, 13, 18);
            var starDim = HudStyle.Bold.GetStringSize(starTxt, HorizontalAlignment.Left, -1, starPx);
            float iconSize = 17f;
            float pillW = iconSize + starDim.X + 14f;
            float pillH = Math.Min(24f, bodyBottom - bodyTop - 2f);
            float pillX = rightReservedX - pillW;
            float pillY = midY - pillH * 0.5f;
            var pillRect = new Rect2(pillX, pillY, pillW, pillH);
            Root.DrawRect(pillRect, new Color("#0c141ac8"));
            Root.DrawRect(pillRect, new Color(HudStyle.Star.R, HudStyle.Star.G, HudStyle.Star.B, 0.55f), false, 1.2f);
            if (HudIcons.Safe(HudSkins.CombatStarTex) is { } starTex) {
                Root.DrawTextureRect(starTex, new Rect2(pillX + 4f, midY - iconSize * 0.5f, iconSize, iconSize), false, Colors.White);
            }
            float sBaseY = midY + (HudStyle.Bold.GetAscent(starPx) - HudStyle.Bold.GetHeight(starPx) * 0.5f);
            DrawShadowText(HudStyle.Bold, new Vector2(pillX + iconSize + 7f, sBaseY), starTxt, starPx, HudStyle.Star.Lightened(.18f));
            rightReservedX = pillX - 8f;
        } else if (showMelody) {
            string[] labels = ko ? new[] { "와", "초", "기" } : new[] { "W", "C", "K" };
            bool[] active = { playedWah, playedCho, playedKi };
            Color[] cols = { HudStyle.Attack, HudStyle.Skill, HudStyle.Positive };
            float r = 9.5f;
            float step = 22f;
            float startX = rightReservedX - step * 2f - r;
            int mpPx = 10;
            float mBaseY = midY + (HudStyle.Bold.GetAscent(mpPx) - HudStyle.Bold.GetHeight(mpPx) * 0.5f);
            for (int i = 0; i < 3; i++) {
                var c = new Vector2(startX + i * step, midY);
                Root.DrawCircle(c, r, active[i] ? cols[i].Darkened(.15f) : new Color("#0c141ab8"));
                Root.DrawArc(c, r, 0, Mathf.Tau, 18, active[i] ? HudStyle.StsCream : new Color(HudStyle.StsRim.R, HudStyle.StsRim.G, HudStyle.StsRim.B, 0.45f), 1.2f, true);
                var ld = HudStyle.Bold.GetStringSize(labels[i], HorizontalAlignment.Left, -1, mpPx);
                DrawShadowText(HudStyle.Bold, new Vector2(c.X - ld.X * 0.5f, mBaseY), labels[i], mpPx, active[i] ? HudStyle.StsCream : HudStyle.Muted);
            }
            rightReservedX = startX - r - 8f;
        } else {
            string tag = depleted ? (ko ? "소진" : "Empty") : (ko ? "에너지" : "Energy");
            int tagPx = Math.Clamp(fontSize - 3, 10, 13);
            var tagDim = HudStyle.Regular.GetStringSize(tag, HorizontalAlignment.Left, -1, tagPx);
            float tagX = rightReservedX - tagDim.X - 2f;
            if (tagX > curX + 10f) {
                float tBaseY = midY + (HudStyle.Regular.GetAscent(tagPx) - HudStyle.Regular.GetHeight(tagPx) * 0.5f) - 0.5f;
                DrawShadowText(HudStyle.Regular, new Vector2(tagX, tBaseY), tag, tagPx,
                    depleted ? HudStyle.Danger.Darkened(.12f) : HudStyle.Muted.Darkened(.08f));
                rightReservedX = tagX - 8f;
            }
        }

        // 7. Diamond energy pips in the remaining space between the readout and right-side badge
        int totalPips = Math.Min(Math.Max(energy, maxEnergy), 6);
        float pipStep = 11f;
        float pipRadius = 3.8f;
        if (totalPips > 0 && curX + totalPips * pipStep <= rightReservedX) {
            for (int i = 0; i < totalPips; i++) {
                bool lit = i < energy;
                var center = new Vector2(curX + i * pipStep + pipRadius, midY);
                var pts = new[] {
                    center + new Vector2(0f, -pipRadius),
                    center + new Vector2(pipRadius, 0f),
                    center + new Vector2(0f, pipRadius),
                    center + new Vector2(-pipRadius, 0f)
                };
                Root.DrawColoredPolygon(pts, lit ? accent.Lightened(.12f) : new Color("#0a1116b8"));
                var closed = new[] { pts[0], pts[1], pts[2], pts[3], pts[0] };
                Root.DrawPolyline(closed, lit
                    ? new Color(HudStyle.StsCream.R, HudStyle.StsCream.G, HudStyle.StsCream.B, 0.72f)
                    : new Color(HudStyle.Muted.R, HudStyle.Muted.G, HudStyle.Muted.B, 0.34f), 1f, true);
            }
        }
    }

    private void DrawOctagonBacking(Vector2 center, float rx, float ry, Color color) {
        var pts = new Vector2[8];
        for (int i = 0; i < 8; i++) {
            float angle = i * (Mathf.Pi / 4f);
            pts[i] = center + new Vector2(MathF.Cos(angle) * rx, MathF.Sin(angle) * ry);
        }
        Root.DrawColoredPolygon(pts, color);
    }

    private void DrawOctagonOrb(Texture2D tex, Vector2 center, float rx, float ry, Color modulate) {
        const float uvRadius = SocketClipRadiusSrc / OrbDiameterSrc;
        var pts = new Vector2[8];
        var uvs = new Vector2[8];
        var cols = new Color[8];
        for (int i = 0; i < 8; i++) {
            float angle = i * (Mathf.Pi / 4f);
            float cos = MathF.Cos(angle);
            float sin = MathF.Sin(angle);
            pts[i] = center + new Vector2(cos * rx, sin * ry);
            uvs[i] = new Vector2(0.5f + cos * uvRadius, 0.5f + sin * uvRadius);
            cols[i] = modulate;
        }
        Root.DrawPolygon(pts, cols, uvs, tex);
    }

    private void DrawShadowText(Font font, Vector2 pos, string text, int px, Color color) {
        Root.DrawString(font, pos + new Vector2(1.2f, 1.4f), text, HorizontalAlignment.Left, -1, px, new Color(0f, 0f, 0f, 0.85f));
        Root.DrawString(font, pos, text, HorizontalAlignment.Left, -1, px, color);
    }

    private static string NormalizeChar(string? raw) {
        if (string.IsNullOrWhiteSpace(raw)) return "";
        string lo = raw.Trim().ToLowerInvariant();
        int dot = lo.LastIndexOf('.');
        return dot >= 0 ? lo[(dot + 1)..] : lo;
    }

    private static Color CharacterAccent(string? id) => NormalizeChar(id) switch {
        "ironclad" or "the_ironclad" or "warrior" => new Color("#e86c42"),
        "silent" or "the_silent" => new Color("#5cd48a"),
        "defect" or "the_defect" or "robot" => new Color("#56b8f2"),
        "necrobinder" or "the_necrobinder" or "necro" => new Color("#b57ee8"),
        "regent" or "the_regent" => new Color("#f2c85b"),
        "fool" or "the_fool" => new Color("#c794f2"),
        _ => HudStyle.Gold
    };
}

// Compact custom bottom-right End Turn + Co-op Ping bar (50px slot height, 44px hex banner) that mirrors
// STS2's live NEndTurnButton and NPingButton state (localized label, shiny gold glow, enemy-turn hide,
// co-op Un-End Turn cancel, AI safety guard warning) and delegates clicks straight to native ForceClick().
internal sealed class CompactEndTurnBar {
    public const float BarHeight = 50f;
    private const float BannerHeight = 44f;
    private const float BannerCapSrc = 54f;

    public readonly HBoxContainer Root = new() {
        CustomMinimumSize = new Vector2(180f, BarHeight),
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        MouseFilter = Control.MouseFilterEnum.Ignore
    };
    public readonly Button PingBtn = new() {
        Visible = false,
        CustomMinimumSize = new Vector2(46f, 40f),
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        FocusMode = Control.FocusModeEnum.None,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };
    public readonly Control EndTurnControl = new() {
        CustomMinimumSize = new Vector2(120f, BannerHeight),
        SizeFlagsHorizontal = Control.SizeFlags.ExpandFill,
        SizeFlagsVertical = Control.SizeFlags.ShrinkCenter,
        MouseFilter = Control.MouseFilterEnum.Stop,
        MouseDefaultCursorShape = Control.CursorShape.PointingHand
    };

    private string labelText = "";
    private bool enabled;
    private bool hiddenOnEnemyTurn;
    private bool shinyGold;
    private bool rlRecommended;
    private bool safetyGuard;
    private bool canUnEndTurn;
    private bool ko;
    private int fontSize = 14;
    private bool hovered;
    private bool pressed;

    public CompactEndTurnBar() {
        Root.AddThemeConstantOverride("separation", 6);
        HudSkins.StyleButton(PingBtn, 8, 4);
        PingBtn.AddThemeColorOverride("font_color", HudStyle.Skill.Lightened(.22f));
        PingBtn.Pressed += OnPingClicked;
        Root.AddChild(PingBtn);

        EndTurnControl.Draw += DrawEndTurn;
        EndTurnControl.MouseEntered += () => {
            hovered = true;
            EndTurnControl.QueueRedraw();
        };
        EndTurnControl.MouseExited += () => {
            hovered = false;
            pressed = false;
            EndTurnControl.QueueRedraw();
        };
        EndTurnControl.GuiInput += OnEndTurnInput;
        Root.AddChild(EndTurnControl);
    }

    public void SetFontSize(int size) {
        if (fontSize == size) return;
        fontSize = size;
        PingBtn.AddThemeFontSizeOverride("font_size", Math.Max(11, size - 2));
        EndTurnControl.QueueRedraw();
    }

    public void Sync(Player? localPlayer, bool korean, bool recommendEndTurn, bool showGuard) {
        var ui = NCombatRoom.Instance?.Ui;
        var nativeEnd = ui?.EndTurnButton;
        var nativePing = ui?.PingButton;

        string nextLabel = korean ? "턴 종료" : "End Turn";
        bool nextEnabled = false;
        bool nextHidden = true;
        bool nextShiny = false;
        bool nextUnEnd = false;

        if (nativeEnd != null && GodotObject.IsInstanceValid(nativeEnd) && nativeEnd.IsInsideTree()) {
            try {
                nextHidden = string.Equals(nativeEnd._state.ToString(), "Hidden", StringComparison.Ordinal);
                nextEnabled = !nextHidden && nativeEnd.IsEnabled;
                nextShiny = !nextHidden && nativeEnd._isShiny;
                string liveText = SceneIndex.VisibleText(nativeEnd);
                if (!string.IsNullOrWhiteSpace(liveText)) nextLabel = liveText.Trim();
            } catch (Exception) { }
        }
        if (localPlayer != null && !nextHidden) {
            try { nextUnEnd = CombatManager.Instance.CanUnEndTurn(localPlayer); } catch (Exception) { }
        }

        // Co-op Ping button mirror
        bool showPing = false;
        bool pingEnabled = false;
        if (nativePing != null && GodotObject.IsInstanceValid(nativePing) && nativePing.IsInsideTree() && nativePing.IsVisibleInTree()) {
            try {
                bool pingHidden = string.Equals(nativePing._state.ToString(), "Hidden", StringComparison.Ordinal);
                showPing = !pingHidden;
                pingEnabled = showPing && nativePing.IsEnabled;
            } catch (Exception) { }
        }
        PingBtn.Visible = showPing;
        if (showPing) {
            PingBtn.Disabled = !pingEnabled;
            string pingLabel = korean ? "핑" : "Ping";
            if (PingBtn.Text != pingLabel) PingBtn.Text = pingLabel;
        }

        bool changed = labelText != nextLabel
            || enabled != nextEnabled
            || hiddenOnEnemyTurn != nextHidden
            || shinyGold != nextShiny
            || rlRecommended != recommendEndTurn
            || safetyGuard != showGuard
            || canUnEndTurn != nextUnEnd
            || ko != korean;

        labelText = nextLabel;
        enabled = nextEnabled;
        hiddenOnEnemyTurn = nextHidden;
        shinyGold = nextShiny;
        rlRecommended = recommendEndTurn;
        safetyGuard = showGuard;
        canUnEndTurn = nextUnEnd;
        ko = korean;

        EndTurnControl.MouseDefaultCursorShape = enabled ? Control.CursorShape.PointingHand : Control.CursorShape.Arrow;
        if (!enabled) pressed = false;
        if (changed) EndTurnControl.QueueRedraw();
    }

    private void OnEndTurnInput(InputEvent ev) {
        if (!enabled || hiddenOnEnemyTurn) return;
        if (ev is InputEventMouseButton mb && mb.ButtonIndex == MouseButton.Left) {
            if (mb.Pressed) {
                pressed = true;
                EndTurnControl.QueueRedraw();
                EndTurnControl.AcceptEvent();
            } else if (pressed) {
                pressed = false;
                EndTurnControl.QueueRedraw();
                if (new Rect2(Vector2.Zero, EndTurnControl.Size).HasPoint(mb.Position))
                    TriggerNativeEndTurn();
                EndTurnControl.AcceptEvent();
            }
        }
    }

    private static void TriggerNativeEndTurn() {
        var nativeEnd = NCombatRoom.Instance?.Ui?.EndTurnButton;
        if (nativeEnd == null || !GodotObject.IsInstanceValid(nativeEnd) || !nativeEnd.IsInsideTree()) return;
        try {
            if (nativeEnd.IsEnabled) nativeEnd.ForceClick();
        } catch (Exception) { }
    }

    private static void OnPingClicked() {
        var nativePing = NCombatRoom.Instance?.Ui?.PingButton;
        if (nativePing == null || !GodotObject.IsInstanceValid(nativePing) || !nativePing.IsInsideTree()) return;
        try {
            if (nativePing.IsEnabled) nativePing.ForceClick();
        } catch (Exception) { }
    }

    private void DrawEndTurn() {
        var s = EndTurnControl.Size;
        if (s.X < 40f || s.Y < 20f) return;

        bool useGold = (shinyGold || rlRecommended || canUnEndTurn) && enabled && !hiddenOnEnemyTurn;
        var tex = useGold ? HudSkins.CombatEndTurnGoldTex : HudSkins.CombatEndTurnSlateTex;
        Color mod;
        if (hiddenOnEnemyTurn) {
            mod = new Color(0.55f, 0.58f, 0.62f, 0.34f);
        } else if (!enabled) {
            mod = new Color(0.62f, 0.65f, 0.68f, 0.58f);
        } else if (canUnEndTurn) {
            mod = pressed ? new Color(0.92f, 0.45f, 0.44f, 0.98f)
                : hovered ? new Color(1.14f, 0.62f, 0.60f, 1f)
                : new Color(1.04f, 0.54f, 0.52f, 0.98f);
        } else if (safetyGuard && !useGold) {
            mod = pressed ? new Color(0.94f, 0.74f, 0.48f, 0.98f)
                : hovered ? new Color(1.16f, 0.94f, 0.64f, 1f)
                : new Color(1.08f, 0.86f, 0.56f, 0.98f);
        } else {
            float gain = pressed ? 0.88f : hovered ? 1.13f : 1f;
            mod = new Color(gain, gain, gain, 1f);
        }

        if (HudIcons.Safe(tex) is { } safeTex) {
            HudSkins.DrawHorizontal3Slice(EndTurnControl, safeTex, new Rect2(Vector2.Zero, s), BannerCapSrc, BannerCapSrc, mod);
        } else {
            EndTurnControl.DrawRect(new Rect2(Vector2.Zero, s), useGold ? HudStyle.Warm : HudStyle.StsTealDeep);
            EndTurnControl.DrawRect(new Rect2(0.5f, 0.5f, s.X - 1f, s.Y - 1f), useGold ? HudStyle.Gold : HudStyle.StsRim, false, 1.5f);
        }

        string display = hiddenOnEnemyTurn
            ? (ko ? "적의 턴" : "Enemy Turn")
            : safetyGuard && enabled && !useGold && !canUnEndTurn
                ? "⚠ " + labelText
                : labelText;

        int px = Math.Clamp(fontSize + 2, 13, 19);
        var textDim = HudStyle.Bold.GetStringSize(display, HorizontalAlignment.Left, -1, px);
        if (textDim.X > s.X - 44f && px > 12) {
            px = Math.Max(12, px - 2);
            textDim = HudStyle.Bold.GetStringSize(display, HorizontalAlignment.Left, -1, px);
        }

        bool showHotkey = enabled && !hiddenOnEnemyTurn && !canUnEndTurn && (textDim.X + 36f < s.X - 40f);
        float keyW = showHotkey ? 18f : 0f;
        float gap = showHotkey ? 7f : 0f;
        float totalW = textDim.X + gap + keyW;
        float startX = (s.X - totalW) * 0.5f;
        float midY = s.Y * 0.5f;
        float baseY = midY + (HudStyle.Bold.GetAscent(px) - HudStyle.Bold.GetHeight(px) * 0.5f);

        Color ink = hiddenOnEnemyTurn ? new Color(HudStyle.Muted.R, HudStyle.Muted.G, HudStyle.Muted.B, 0.55f)
            : !enabled ? HudStyle.Muted
            : canUnEndTurn ? HudStyle.StsCream
            : useGold ? HudStyle.Gold.Lightened(.36f)
            : HudStyle.StsCream;

        EndTurnControl.DrawString(HudStyle.Bold, new Vector2(startX + 1.2f, baseY + 1.4f), display, HorizontalAlignment.Left, -1, px,
            new Color(0f, 0f, 0f, hiddenOnEnemyTurn ? 0.35f : 0.85f));
        EndTurnControl.DrawString(HudStyle.Bold, new Vector2(startX, baseY), display, HorizontalAlignment.Left, -1, px, ink);

        if (showHotkey) {
            float kx = startX + textDim.X + gap;
            float kh = 16f;
            var kRect = new Rect2(kx, midY - kh * 0.5f, keyW, kh);
            EndTurnControl.DrawRect(kRect, new Color(0.04f, 0.06f, 0.08f, 0.52f));
            EndTurnControl.DrawRect(kRect, new Color(HudStyle.StsCream.R, HudStyle.StsCream.G, HudStyle.StsCream.B, 0.28f), false, 1f);
            int kPx = 10;
            var kd = HudStyle.Bold.GetStringSize("E", HorizontalAlignment.Left, -1, kPx);
            float kBaseY = midY + (HudStyle.Bold.GetAscent(kPx) - HudStyle.Bold.GetHeight(kPx) * 0.5f);
            EndTurnControl.DrawString(HudStyle.Bold, new Vector2(kx + (keyW - kd.X) * 0.5f, kBaseY), "E", HorizontalAlignment.Left, -1, kPx,
                new Color(HudStyle.StsCream.R, HudStyle.StsCream.G, HudStyle.StsCream.B, 0.72f));
        }
    }
}
