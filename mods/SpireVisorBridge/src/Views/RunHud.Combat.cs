using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens.ScreenContext;
using MegaCrit.Sts2.Core.Nodes.Screens.Overlays;

namespace SpireVisorBridge;

internal sealed partial class RunHud {
    private void RenderCombat(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var dock = combatView!;
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame, "language") is "ko" or "kor";
        combatKo = ko;
        string L(string k, string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14, 12, 24);
        dock.SetStyle(font);

        var run = (Fields)frame["run"]!;
        long block = Convert.ToInt64(run.GetValueOrDefault("block"));
        var attacks = Rows(frame, "enemies").Where(e => e.ContainsKey("damage")).ToArray();
        long incoming = attacks.Sum(e => Math.Max(0, Convert.ToInt64(e["damage"])) * Math.Max(1, Convert.ToInt64(e.GetValueOrDefault("hits"))));

        Player? localPlayer = null;
        var others = Array.Empty<Player>();
        if (RunReader.Current(out var state, out var me) && me.PlayerCombatState is { } pcs) {
            localPlayer = me;
            string charId = me.Character.Id.Entry;
            dock.SyncRelics(me.Relics);
            dock.SyncDrawPile(pcs.DrawPile, ko, charId);
            dock.SyncDiscardPile(pcs.DiscardPile, pcs.ExhaustPile, ko, charId);
            int incomingAoe = (int)Math.Clamp(incoming, 0, 9999);
            others = state.Players.Where(p => p != me).ToArray();
            var selfSnap = InspectorPlayerSnapshot.FromPlayer(me, isSelf: true, incomingAoe);
            var allySnaps = others.Length > 0
                ? others.Select(p => InspectorPlayerSnapshot.FromPlayer(p, isSelf: false, incomingAoe)).ToArray()
                : CombatPartyBar.BuildPreviewAllies(me, pcs, previewPartyCount, ko, incomingAoe);
            var allSnaps = new InspectorPlayerSnapshot[1 + allySnaps.Length];
            allSnaps[0] = selfSnap;
            Array.Copy(allySnaps, 0, allSnaps, 1, allySnaps.Length);
            dock.DeckInspector.Sync(allSnaps, ko);
            dock.PartyBar.Sync(allySnaps, ko);
        } else {
            dock.DeckInspector.Sync(Array.Empty<InspectorPlayerSnapshot>(), ko);
            dock.PartyBar.Sync(Array.Empty<InspectorPlayerSnapshot>(), ko);
        }

        bool isMultiplayer = others.Length > 0
            || (run.TryGetValue("players", out var playersObj) && Convert.ToInt64(playersObj) > 1);
        combatCoopDisabled = isMultiplayer;

        var data = advice?.Presentation;
        var status = advice?.Status;
        var tactics = advice?.CombatTactics;
        bool pendingRlToggle = requesting && requestAction is "setRlEnabled" or "setCombatRlEnabled";
        if (!pendingRlToggle) {
            rlEnabled = advice?.RlEnabled ?? prefs?.RlEnabled ?? rlEnabled;
            combatRlEnabled = advice?.CombatRlEnabled ?? prefs?.CombatRlEnabled ?? combatRlEnabled;
        }
        bool combatRlActive = rlEnabled && combatRlEnabled;
        bool recsOff = isMultiplayer || !combatRlActive || status == "off";
        var plan = recsOff ? null : data?.Plan;
        var briefing = plan?.Briefing;
        var explanation = recsOff ? null : data?.Explanation;
        var alt = plan?.Alternative is { Steps.Length: > 0 } a ? a : null;
        if (alt == null) useAlternative = false;
        bool showingAlt = briefing == null && useAlternative && alt != null;
        var activeSteps = showingAlt ? alt!.Steps : (plan?.Steps ?? Array.Empty<HudStep>());
        int activeNext = showingAlt ? 0 : (plan?.Next ?? 0);
        var activeOutcome = showingAlt ? alt!.Outcome : plan?.Outcome;
        var activeChoice = recsOff ? null : (showingAlt ? alt!.Steps[0].Key : advice?.Choice);
        var activeTarget = recsOff ? null : (showingAlt ? alt!.Steps[0].Target : advice?.Target);
        var focusTarget = recsOff || showingAlt ? null : advice?.FocusTarget;
        bool isRlLethal = !recsOff && !showingAlt && plan?.IsLocalLethal == true;
        bool waiting = !recsOff && ((requesting && requestAction == "explain") || status == "waiting");
        explainWaiting = waiting;

        bool rlSupported = !isMultiplayer && advice?.RlSupported == true;
        bool hasFallbackAdvice = !isMultiplayer && !rlSupported && (briefing != null || activeChoice != null || status == "advice");

        string hero = isMultiplayer
            ? L("협동 전투", "Co-op Combat")
            : recsOff
                ? (rlEnabled ? L("전투 AI 꺼짐", "Combat AI Off") : L("AI 추천 꺼짐", "AI Recs Off"))
                : showingAlt
                    ? $"{alt!.Label} · {alt.Steps[0].Label}"
                    : explanation != null && !string.IsNullOrWhiteSpace(explanation.Headline)
                        ? explanation.Headline
                        : briefing != null && !string.IsNullOrWhiteSpace(briefing.Headline)
                            ? briefing.Headline
                            : status switch {
                                "waiting" => data?.Title is { Length: > 0 } wt ? wt
                                    : rlSupported ? L("AI 설명 생성 중…", "Generating AI explanation…") : L("AI 추천 생성 중…", "Generating AI advice…"),
                                "advice" => data?.Title is { Length: > 0 } at ? at : (isRlLethal ? L("이번 턴 처치 (RL)", "RL Lethal") : L("RL 전투 추천", "RL Action")),
                                "failed" => data?.Title is { Length: > 0 } ft ? ft
                                    : rlSupported ? L("AI 설명 실패", "AI request failed") : L("AI 추천 실패", "AI request failed"),
                                _ => L("전투", "Combat")
                            };
        string badgeText = recsOff ? ""
            : isRlLethal ? L("킬각", "LETHAL")
            : advice?.RlWinRate is double wr ? $"WR {wr:0}%"
            : briefing != null ? L("AI", "AI")
            : activeSteps.Length > 1 ? $"{activeNext + 1}/{activeSteps.Length}" : "";
        string note = recsOff
            ? ""
            : showingAlt
                ? alt!.Reason
                : waiting
                    ? (rlSupported ? L("AI 설명 생성 중…", "Generating AI explanation…") : L("AI 추천 생성 중…", "Generating AI advice…"))
                    : status == "failed" && !string.IsNullOrWhiteSpace(advice?.Error)
                        ? advice!.Error!
                        : explanation != null && !string.IsNullOrWhiteSpace(explanation.Summary)
                            ? explanation.Summary
                            : briefing != null
                                ? (briefing.Contingencies.Length > 0 ? "• " + briefing.Contingencies[0] : briefing.Summary)
                                : (data?.Summary ?? "");
        string? altBtnText = alt == null ? null : showingAlt
            ? L("기본 플랜 보기", "Main plan")
            : (ko ? $"대안: {alt.Label}" : $"Alt: {alt.Label}");
        string? safetyWarning = explanation?.Caveat is { Length: > 0 } cav ? cav : plan?.SafetyWarning;

        dock.SyncAdvice(hero, badgeText, note, briefing, tactics, activeSteps, activeNext, activeOutcome, isRlLethal, altBtnText, safetyWarning, incoming, attacks.Length > 0, block, activeChoice, ko);

        bool connected = prefs?.Recent == true && !string.IsNullOrEmpty(currentClient);
        dock.SyncRlToggle(combatRlActive, connected && !isMultiplayer, ko);
        bool aiAvailable = !isMultiplayer && connected && (advice?.AiAvailable ?? true);
        bool hasExp = !isMultiplayer && (advice?.HasExplanation == true || explanation != null);

        dock.Guide.Visible = !recsOff;
        dock.Guide.Disabled = !waiting && !aiAvailable;
        dock.Guide.Text = waiting
            ? L("취소", "Cancel")
            : status == "failed"
                ? L("다시 요청", "Retry")
                : !aiAvailable
                    ? L("AI 미설정", "AI off")
                    : !rlSupported
                        ? (hasFallbackAdvice ? L("AI 다시 추천", "Re-ask AI") : L("AI 직접 추천", "Ask AI"))
                        : hasExp ? L("AI 재설명", "Re-explain") : L("AI 설명", "AI Explain");
        HudIcons.SetButtonIcon(dock.Guide,
            waiting ? HudIcons.CloseX
            : !aiAvailable ? null
            : HudIcons.AiStrategist, 14);
        dock.DetailsBtn.Visible = !isMultiplayer;
        dock.DetailsBtn.Text = opened == Guide ? L("닫기", "Close") : L("상세", "Info");
        HudIcons.SetButtonIcon(dock.DetailsBtn, opened == Guide ? HudIcons.CloseX : HudIcons.InfoBadge, 14);
        dock.SyncActionRowVisibility();
        dock.SyncShortcutTooltip(ko, waiting, hasExp, alt != null, isMultiplayer ? "" : (data?.Model ?? ""));

        var options = Rows(frame, "options").ToArray();
        liveHandCards.Clear();
        foreach (var opt in options) {
            if (Str(opt, "kind") != "card") continue;
            if (HudBindings.Bound(opt) is not { } node) continue;
            liveHandCards.Add((node, Str(opt, "key"), Str(opt, "name")));
        }

        // Re-anchor END_TURN option onto our compact custom End Turn banner so END_TURN & GUARD marks align cleanly.
        if (options.FirstOrDefault(o => Str(o, "key") == "END_TURN") is { } customEndOpt)
            HudBindings.Anchor(customEndOpt, dock.EndTurnMarkTarget);

        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var emptyNodes = new Dictionary<(int, int), Control>();
        BuildChoices(options, recsOff ? null : data, emptyNodes, activeChoice, Array.Empty<string>(), ko, marks, obstacles, detailRows, evidence);
        var actors = Rows(frame, "enemies").Concat(Rows(frame, "allies")).ToArray();
        if (activeTarget is { Length: > 0 } target &&
            actors.FirstOrDefault(a => Str(a, "id") == target) is { } actor)
            marks.Add(new(HudBindings.Bound(actor), L("목표", "TARGET"), true, Target: true));
        if (focusTarget is { Length: > 0 } focus && focus != activeTarget &&
            actors.FirstOrDefault(a => Str(a, "id") == focus) is { } focusActor)
            marks.Add(new(HudBindings.Bound(focusActor), L("집중", "FOCUS"), false, Note: "FOCUS"));

        // Preview hovered card guide or future step's card/potion -> target arc live in-game!
        if (!string.IsNullOrEmpty(dock.HoveredCardKey)) {
            var hOpt = options.FirstOrDefault(o => Str(o, "key") == dock.HoveredCardKey);
            if (hOpt != null && HudBindings.Bound(hOpt) is { } hNode) {
                string hKind = Str(hOpt, "kind") == "potion" ? "POTION" : "CARD";
                marks.Add(new(hNode, hKind, false, Note: "PREVIEW_CARD"));
            }
            if (!string.IsNullOrEmpty(dock.HoveredTargetId) &&
                actors.FirstOrDefault(a => Str(a, "id") == dock.HoveredTargetId) is { } hActor &&
                HudBindings.Bound(hActor) is { } hTargetNode) {
                marks.Add(new(hTargetNode, "", false, Note: "PREVIEW_TARGET"));
            }
        }

        // End-turn safety guard halo whenever Layer 1 detects avoidable damage / unused 0-cost
        bool showEndTurnGuard = !string.IsNullOrWhiteSpace(safetyWarning) && tactics?.LethalFound != true;
        if (showEndTurnGuard &&
            options.FirstOrDefault(o => Str(o, "key") == "END_TURN") is { } endOpt &&
            HudBindings.Bound(endOpt) is { } endNode) {
            marks.Add(new(endNode, "", false, Note: "GUARD"));
        }

        // Enemy next-turn pattern hover anchors + Layer 1 0ms killable & threat micro-badges + top-right EnemyIntelPanel
        var killableSet = tactics?.KillableEnemies is { Length: > 0 } ke
            ? new HashSet<string>(ke, StringComparer.Ordinal)
            : null;
        dock.EnemyIntel.Sync(MonsterPatternReader.GetAllLive(), killableSet, ko);
        foreach (var enemy in Rows(frame, "enemies")) {
            string eid = Str(enemy, "id");
            if (HudBindings.Bound(enemy) is not { } eNode) continue;
            bool killable = killableSet?.Contains(eid) == true;
            var snap = MonsterPatternReader.GetLive(eid);
            string patternBadge = snap != null ? ((ko ? snap.ThreatBadgeKo : snap.ThreatBadgeEn) ?? "") : "";
            string badge = killable
                ? (patternBadge.Length > 0 ? $"{L("킬", "KILL")} · {patternBadge}" : L("킬 가능", "KILLABLE"))
                : patternBadge;
            bool highDanger = snap is { NextGuaranteedAttack: true } or { NextHeavyDebuff: true };
            if (snap != null || badge.Length > 0)
                marks.Add(new(eNode, badge, highDanger, Note: "ENEMY_PATTERN", Row: eid));
        }

        foreach (var unit in actors)
            if (HudBindings.Bound(unit) is { } bound) obstacles.Add(bound);

        string body = "";
        if (!isMultiplayer && opened == Guide) {
            var sections = new List<string>();
            if (briefing != null) {
                sections.Add(briefing.Headline + "\n" + briefing.Summary);
                if (briefing.Contingencies.Length > 0)
                    sections.Add(string.Join("\n", briefing.Contingencies.Select(c => "• " + c)));
            }
            if (data != null) {
                sections.AddRange(data.Notes.Where(n => briefing == null || !n.StartsWith(briefing.Headline, StringComparison.Ordinal)));
                sections.AddRange(data.Ledger);
            }
            sections.AddRange(detailRows);
            body = string.Join("\n\n", sections.Where(s => !string.IsNullOrWhiteSpace(s)));
        } else {
            opened = null;
        }
        dock.ShowDetails(opened, L("전투 브리핑과 근거", "Combat briefing & details"), body, ko, evidence);
        dock.SyncBottomBars(localPlayer, ko, activeChoice == "END_TURN", showEndTurnGuard);
        SyncCombatHandHover(dock);
        dock.Place();
        dock.PartyBar.RefreshHighlight();
        hider.Sync(true, others.Length > 0, dock.EnergySlotRect, dock.HandSlotRect);
        dock.Marks.Set("combat", marks, obstacles, font + 1, emptyNodes, null, null, false);
        dock.Marks.SetAllyHighlight(dock.PartyBar.HoveredCreatureControl, dock.PartyBar.HoveredAllyName);
        dock.Marks.Layout(dock.PanelRect, dock.DrawerRect, dock.DrawerOpen);
        SyncCombatEnemyHover(dock);
    }

    // Layer 1 0ms What-If preview when hovering any card in hand during combat
    private void SyncCombatHandHover(CombatDockView dock) {
        if (dock.DrawerOpen || dock.DeckInspector.IsOpen || liveHandCards.Count == 0) {
            dock.SyncHoverWhatIf(null);
            return;
        }
        var vp = dock.Root.GetViewport();
        if (vp == null) { dock.SyncHoverWhatIf(null); return; }
        var mouse = vp.GetMousePosition();
        if (dock.PanelRect.HasPoint(mouse)) {
            dock.SyncHoverWhatIf(null);
            return;
        }
        Control? focusedHitbox = null;
        try { focusedHitbox = NPlayerHand.Instance?.FocusedHolder?.Hitbox; } catch (Exception) { }
        (Control Node, string Key, string Name)? hoveredCard = null;
        if (focusedHitbox != null && GodotObject.IsInstanceValid(focusedHitbox)) {
            foreach (var card in liveHandCards) {
                if (!ReferenceEquals(card.Node, focusedHitbox)) continue;
                var rect = dock.Marks.Bounds(card.Node);
                if (rect is Rect2 r && r.HasPoint(mouse)) { hoveredCard = card; break; }
            }
        }
        if (hoveredCard == null) {
            foreach (var card in liveHandCards) {
                var rect = dock.Marks.Bounds(card.Node);
                if (rect is not Rect2 r || !r.HasPoint(mouse)) continue;
                hoveredCard = card;
                break;
            }
        }
        if (hoveredCard is { } hc) {
            var parts = new List<string>();
            if (activeReply?.CombatTactics?.CardPreviews.TryGetValue(hc.Key, out var preview) == true)
                parts.Add(preview);
            var guide = activeReply?.Presentation?.Plan?.Briefing?.CardGuides?.FirstOrDefault(g => g.Key == hc.Key);
            if (guide != null && !string.IsNullOrWhiteSpace(guide.Note))
                parts.Add(guide.Note);
            dock.SyncHoverWhatIf(parts.Count > 0 ? $"{hc.Name}: {string.Join(" · ", parts)}" : null);
            return;
        }
        dock.SyncHoverWhatIf(null);
    }

    private void SyncCombatEnemyHover(CombatDockView dock) {
        if (dock.DrawerOpen || dock.DeckInspector.IsOpen) {
            dock.EnemyIntel.SetHoveredEnemy(null);
            return;
        }
        var vp = dock.Root.GetViewport();
        if (vp == null) { dock.EnemyIntel.SetHoveredEnemy(null); return; }
        var mouse = vp.GetMousePosition();
        if (dock.PanelRect.HasPoint(mouse) || (dock.PartyBar.Visible && dock.PartyBar.Rect.HasPoint(mouse))) {
            dock.EnemyIntel.SetHoveredEnemy(null);
            return;
        }
        var hovered = dock.Marks.FindCombatEnemyHover(mouse);
        dock.EnemyIntel.SetHoveredEnemy(hovered?.EnemyId);
    }

}
