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
    private readonly HudRevision revision = new();
    private readonly CombatUiHider hider = new();
    private readonly NativeHudCompactor topBarCompactor = new();
    private readonly TopBarWinRate topBarWinRate = new();
    private ulong escapeSwallowUntilMs;
    private Control? owner;
    private Window? window;
    private RunHudView? view;
    private CombatDockView? combatView;
    private HudReply? activeReply;
    private string screen = "", subscreen = "", session = "";
    private string? opened, requestClient, routeKey, hoveredMapRouteKey, lastDesktopRoute;
    private long requestRevision, requestNumber;
    private string requestAction = "explain";
    private bool rlEnabled = true, requestRlEnabled = true;
    private bool combatRlEnabled = true, requestCombatRlEnabled = true;
    private bool explainWaiting, combatCoopDisabled;
    private bool hidden, enabled, lastExternalHide, useAlternative, combatKo;
    private int previewPartyCount;
    private string? currentClient;
    private readonly List<(Control Node, string Key, string Name)> liveHandCards = new();
    private const string Guide = "guide";

    internal static IEnumerable<Fields> Rows(Fields f, string key) =>
        f.GetValueOrDefault(key) as IEnumerable<Fields> ?? Array.Empty<Fields>();
    private static string Str(Fields f, string key) => f.GetValueOrDefault(key)?.ToString() ?? "";
    private static bool Available(Fields f) => !Equals(f.GetValueOrDefault("enabled"),false) && !Equals(f.GetValueOrDefault("playable"),false);
    private static (int,int)? Coord(Fields? f) => f != null && f.TryGetValue("col",out var x) && f.TryGetValue("row",out var y)
        ? (Convert.ToInt32(x),Convert.ToInt32(y)) : null;

    public void SyncTopBar(Fields frame, string gameSession, HudChannel channel) {
        topBarWinRate.Sync(frame, gameSession, channel);
    }

    public bool Update(Fields frame, SceneIndex scene, string gameSession, HudChannel channel) {
        if (Time.GetTicksMsec() < escapeSwallowUntilMs)
            DeckInspectorModal.DismissLeakedPauseMenu();
        string next = Str(frame,"screen");
        var host = scene.DecisionOwner;
        if (host == null || !GodotObject.IsInstanceValid(host) || next == "idle" || !host.IsVisibleInTree()) {
            Close(); return false;
        }
        bool nextCombat = next == "combat";
        bool alive = nextCombat ? combatView?.Alive == true : view?.Alive == true;
        if (owner != host || screen != next || !alive) {
            Close();
            owner = host; screen = next; session = gameSession;
            if (nextCombat) combatView = new CombatDockView(host, OnExplainToggle, () => Toggle(Guide), () => opened = null, ToggleAlternative, OnCombatRlToggle);
            else {
                view = new RunHudView(host, OnRlToggle, OnExplainToggle, () => Toggle(Guide), () => opened = null, CycleRoute);
                var created = view;
                created.DrawRoute.Pressed += () => MapRouteDrawer.Draw(created.Marks.RouteNodes());
                created.ClearDrawing.Pressed += MapRouteDrawer.Clear;
            }
            window = host.GetWindow();
            if (window != null && GodotObject.IsInstanceValid(window))
                window.WindowInput += Input;
        }
        if (!IsCurrent()) {
            if (view?.Alive == true) { view.Root.Hide(); view.HoverPreview.Hide(); view.InfoTooltip.Hide(); view.DeckInspector.Close(); }
            if (combatView?.Alive == true) {
                combatView.Root.Hide();
                combatView.HoverPreview.Hide();
                combatView.InfoTooltip.Hide();
                combatView.DeckInspector.Close();
                combatView.PartyBar.ClearHighlight();
                combatView.Marks.SetAllyHighlight(null, "");
            }
            hider.Restore();
            topBarCompactor.Restore();
            frame["screen"] = "idle";
            frame["options"] = Array.Empty<Fields>();
            revision.Leave();
            activeReply = null;
            return false;
        }
        bool combat = screen == "combat";
        var prefs = channel.Settings;
        var reply = channel.Reply;
        frame["screenId"] = host.GetInstanceId().ToString();
        var previous = revision.Value;
        revision.Observe(frame);
        frame["hudRevision"] = revision.Value;
        frame["hudOwner"] = "mod";
        frame["hudProtocol"] = 2;
        if (previous != revision.Value) {
            hidden = false; routeKey = null; hoveredMapRouteKey = null; lastDesktopRoute = null; lastExternalHide = false; useAlternative = false;
            if (opened == Guide) opened = null;
        }
        currentClient = prefs?.Client;
        long? request = requestRevision == revision.Value && requestClient != null && requestClient == currentClient
            ? requestNumber : null;
        if (request.HasValue) {
            var req = new Fields {
                ["client"] = requestClient,
                ["number"] = requestNumber,
                ["revision"] = requestRevision,
                ["action"] = requestAction
            };
            if (requestAction == "setRlEnabled") req["enabled"] = requestRlEnabled;
            else if (requestAction == "setCombatRlEnabled") req["enabled"] = requestCombatRlEnabled;
            frame["hudRequest"] = req;
        }
        bool fresh = reply?.Matches(session, revision.Value, screen, prefs, request) == true;
        if (combat) {
            int board = HudRevision.CombatState(frame);
            frame["combatState"] = board;
            if (reply?.CombatState is int basis && basis != board) fresh = false;
        }
        var advice = fresh && prefs?.Guide != false ? reply : null;
        if (fresh && reply!.Hidden != lastExternalHide) hidden = reply.Hidden;
        lastExternalHide = fresh && reply!.Hidden;
        activeReply = advice;
        bool connected = prefs?.Recent == true;
        enabled = prefs?.Overlay != false && (combat || (connected && prefs!.Guide));
        if (combat) {
            var dock = combatView!;
            bool visible = enabled && !hidden;
            dock.Root.Visible = visible;
            if (!visible) {
                dock.HoverPreview.Hide();
                dock.InfoTooltip.Hide();
                dock.DeckInspector.Close();
                dock.PartyBar.ClearHighlight();
                dock.Marks.SetAllyHighlight(null, "");
                hider.Restore();
                topBarCompactor.Restore();
                return true;
            }
            topBarCompactor.Sync(compact: true, isCombat: true);
            RenderCombat(frame, prefs, advice, request.HasValue && !fresh);
            return true;
        }
        hider.Restore();
        var hud = view!;
        subscreen = Str(frame, "subscreen");
        hud.Root.Visible = enabled && !hidden;
        if (!hud.Root.Visible) { hud.HoverPreview.Hide(); hud.InfoTooltip.Hide(); hud.DeckInspector.Close(); topBarCompactor.Restore(); return true; }
        topBarCompactor.Sync(compact: true, isCombat: false);
        Render(frame, prefs, advice, request.HasValue && !fresh);
        return true;
    }

    private void Render(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var hud = view!;
        subscreen = Str(frame, "subscreen");
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame,"language") is "ko" or "kor";
        combatKo = ko;
        string L(string k,string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14,12,24);
        hud.SetStyle(font);
        if (RunReader.Current(out var runState, out var localPlayer)) {
            var selfSnap = InspectorPlayerSnapshot.FromPlayer(localPlayer, isSelf: true);
            var others = runState.Players.Where(p => p != localPlayer).ToArray();
            var allySnaps = others.Length > 0
                ? others.Select(p => InspectorPlayerSnapshot.FromPlayer(p, isSelf: false)).ToArray()
                : CombatPartyBar.BuildPreviewAllies(localPlayer, localPlayer.PlayerCombatState, previewPartyCount, ko, 0);
            var allSnaps = new InspectorPlayerSnapshot[1 + allySnaps.Length];
            allSnaps[0] = selfSnap;
            Array.Copy(allySnaps, 0, allSnaps, 1, allySnaps.Length);
            hud.DeckInspector.Sync(allSnaps, ko);
            hud.SyncDeckButton(selfSnap.Deck.Count, ko);
        } else {
            hud.DeckInspector.Sync(Array.Empty<InspectorPlayerSnapshot>(), ko);
            hud.SyncDeckButton(0, ko);
        }
        string sceneTitle = screen switch {
            "shop" => L("상점","Shop"), "map" => L("지도","Map"),
            "reward" => Str(frame,"subscreen") == "NRewardsScreen" ? L("전투 보상","Rewards") : L("카드 보상","Card reward"),
            "event" => L("이벤트","Event"),
            "ancient" => L("고대인","Ancient"), "rest" => L("휴식","Rest site"),
            "upgrade" => L("카드 강화","Upgrade"),
            "relic" => L("유물 선택","Relic choice"),
            "treasure" => L("보물상자","Treasure"),
            "potion_swap" => L("포션 교체","Potion swap"),
            _ => Str(frame, "subscreen") switch {
                "NDeckTransformSelectScreen" => L("카드 변환", "Transform a card"),
                "NDeckEnchantSelectScreen" => L("카드 부여", "Enchant a card"),
                "NCombatPileCardSelectScreen" => L("전투 카드 선택", "Combat card selection"),
                "NPlayerHand" => L("손패 카드 선택", "Hand card selection"),
                _ => L("카드 선택", "Card selection")
            }
        };
        var run = (Fields)frame["run"]!;
        bool inCombat = Equals(frame.GetValueOrDefault("inCombat"), true);
        bool isMultiplayer = run.TryGetValue("players", out var playersObj) && Convert.ToInt64(playersObj) > 1;
        bool coopCombat = isMultiplayer && inCombat;
        combatCoopDisabled = coopCombat;
        var data = coopCombat ? null : advice?.Presentation;
        var status = coopCombat ? "idle" : advice?.Status;
        bool pendingRlToggle = requesting && requestAction is "setRlEnabled" or "setCombatRlEnabled";
        if (!pendingRlToggle) {
            rlEnabled = advice?.RlEnabled ?? prefs?.RlEnabled ?? rlEnabled;
            combatRlEnabled = advice?.CombatRlEnabled ?? prefs?.CombatRlEnabled ?? combatRlEnabled;
        }
        bool recsOff = coopCombat || !rlEnabled || status == "off";
        var choice = recsOff ? null : advice?.Choice;
        var choices = recsOff || inCombat || screen == "combat"
            ? Array.Empty<string>()
            : (advice?.Choices ?? Array.Empty<string>());
        var explanation = recsOff ? null : data?.Explanation;
        bool waiting = !recsOff && ((requesting && requestAction == "explain") || status == "waiting");
        explainWaiting = waiting;
        bool rlSupported = !coopCombat && advice?.RlSupported == true;
        bool hasFallbackAdvice = !coopCombat && !rlSupported && (choice != null || status == "advice");
        string hero = recsOff
            ? sceneTitle
            : explanation != null && !string.IsNullOrWhiteSpace(explanation.Headline)
                ? explanation.Headline
                : status switch {
                    "advice" => data?.Title ?? sceneTitle,
                    "waiting" => data?.Title is { Length: > 0 } wt ? wt
                        : rlSupported ? L("AI 설명 생성 중…", "Generating AI explanation…") : L("AI 추천 생성 중…", "Generating AI advice…"),
                    "failed" => data?.Title is { Length: > 0 } ft ? ft
                        : rlSupported ? L("AI 설명 실패", "AI request failed") : L("AI 추천 실패", "AI request failed"),
                    _ => sceneTitle
                };
        string ribbon = data?.Tab ?? "";
        var options = Rows(frame,"options").ToArray();
        var graph = frame.GetValueOrDefault("map") as Fields ?? new Fields();
        if (screen == "map" && advice?.SelectedRoute != lastDesktopRoute) {
            lastDesktopRoute = advice?.SelectedRoute;
            routeKey = lastDesktopRoute;
        }
        var routes = data?.Routes ?? Array.Empty<HudRoute>();
        string? effectiveRouteKey = screen == "map"
            ? (hoveredMapRouteKey ?? routeKey ?? choice)
            : (routeKey ?? choice);
        var path = routes.FirstOrDefault(r => r.Key == effectiveRouteKey)
            ?? (screen == "map" ? routes.FirstOrDefault() : null);
        // Hide empty HUD while peeking at the map when there is no tracked route to display.
        if (screen == "map" && options.Length == 0 && path == null && status is null or "idle") {
            hud.SetPanelVisible(false);
            if (!hud.DeckInspector.IsOpen) {
                hud.Root.Hide();
                hud.HoverPreview.Hide();
                hud.InfoTooltip.Hide();
                return;
            }
            hud.DeckInspector.Place();
            hud.HoverPreview.RefreshPosition();
            hud.InfoTooltip.RefreshPosition();
            return;
        }
        hud.SetPanelVisible(true);
        string prompt = Str(frame,"prompt");
        bool preview = path != null && choice != null && path.Key != choice;
        bool isLocalPreview = path != null && choice == null;
        if (preview && options.FirstOrDefault(o => Str(o, "key") == path!.Key) is { } alternate) {
            ribbon = hoveredMapRouteKey != null ? L("미리보기", "Preview") : L("대안 경로", "Alternative route");
            hero = MapOptionName(alternate, options, ko);
        } else if (isLocalPreview && screen == "map" && options.FirstOrDefault(o => Str(o, "key") == path!.Key) is { } previewOpt) {
            if (status is null or "idle") {
                ribbon = L("참고 경로", "Reference");
                hero = MapOptionName(previewOpt, options, ko);
            }
        }
        // Events name their speaker above the pick; the model moves to the footer.
        string eventLine = string.Join(" · ", new[]{Str(frame,"eventName"), Str(frame,"eventEpithet")}.Where(s => s.Length > 0));
        string origin = eventLine.Length > 0 ? eventLine : sceneTitle == hero ? "" : sceneTitle;
        string note = coopCombat
            ? prompt
            : recsOff
                ? L("AI 추천이 꺼져 있습니다.", "AI recommendations are off.")
            : waiting
                ? (rlSupported ? L("AI 설명 생성 중…", "Generating AI explanation…") : L("AI 추천 생성 중…", "Generating AI advice…"))
                : status == "failed" && !string.IsNullOrWhiteSpace(advice?.Error)
                    ? advice!.Error!
                    : explanation != null && !string.IsNullOrWhiteSpace(explanation.Summary)
                        ? explanation.Summary
                        : screen == "map"
                            ? (preview
                                ? (!string.IsNullOrWhiteSpace(path?.Reason) ? path!.Reason! : path?.Name ?? "")
                                : (!string.IsNullOrWhiteSpace(data?.Summary) ? data!.Summary : path?.Name ?? ""))
                            : (string.IsNullOrEmpty(data?.Summary) ? prompt : data!.Summary);
        hud.Header(origin, ribbon, hero, note, choice != null && !preview);
        var picked = choice == null ? null : options.FirstOrDefault(o => Str(o, "key") == choice);
        var energyCost = "";
        if (screen == "reward" && picked != null && Str(picked,"kind") == "card") {
            if (Equals(picked.GetValueOrDefault("costX"),true)) energyCost = "X";
            else if (int.TryParse(Str(picked,"cost"),out int value) && value >= 0) energyCost = value.ToString();
        }
        hud.Portrait(picked == null ? null : HudBindings.Portrait(picked), energyCost, Str(run, "character"));
        UpdateMetrics(hud,frame,run,options,data,choice,path,ko);
        int routeIndex = path != null ? Math.Max(0, Array.FindIndex(routes, r => r.Key == path.Key)) : 0;
        hud.SetRouteSwitcher(screen == "map" && routes.Length > 1, routeIndex, routes.Length, ko);
        hud.SetMapDrawing(screen == "map", path != null && path.Nodes.Length > 0, ko);

        bool connected = prefs?.Recent == true && !string.IsNullOrEmpty(currentClient);
        hud.SyncRlToggle(rlEnabled, connected && !coopCombat, ko);
        bool aiAvailable = !coopCombat && connected && (advice?.AiAvailable ?? true);
        bool hasExp = !coopCombat && (advice?.HasExplanation == true || explanation != null);
        hud.ExplainBtn.Visible = !recsOff && options.Length > 0;
        hud.ExplainBtn.Disabled = !waiting && !aiAvailable;
        hud.ExplainBtn.Text = waiting
            ? L("취소", "Cancel")
            : status == "failed"
                ? L("다시 요청", "Retry")
                : !aiAvailable
                    ? L("AI 미설정", "AI off")
                    : !rlSupported
                        ? (hasFallbackAdvice ? L("AI 다시 추천", "Re-ask AI") : L("AI 직접 추천", "Ask AI"))
                        : hasExp ? L("AI 재설명", "Re-explain") : L("AI 설명", "AI Explain");
        HudIcons.SetButtonIcon(hud.ExplainBtn,
            waiting ? HudIcons.CloseX : !aiAvailable ? null : HudIcons.AiStrategist, 14);

        hud.Guide.Disabled = false;
        hud.Guide.Text = opened == Guide ? L("상세 닫기", "Close details") : L("상세", "Details");
        hud.Shortcuts(ko, waiting, status == "failed", data?.Model ?? "", screen == "map" && routes.Length > 1);
        string drawerTitle = sceneTitle, body = "";
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var nodes = new Dictionary<(int,int),Control>();
        foreach (var n in Rows(graph,"nodes"))
            if (Coord(n) is { } id && HudBindings.Bound(n) is { } point) nodes[id] = point;
        BuildChoices(options, data, nodes, choice, choices, ko, marks, obstacles, detailRows, evidence);
        if (screen == "map" && path != null) {
            foreach (var coord in path.Nodes.Take(5))
                if (coord.Length == 2 && nodes.TryGetValue((coord[0], coord[1]), out var wp) && !obstacles.Contains(wp))
                    obstacles.Add(wp);
        }
        if (opened != Guide) opened = null;
        if (opened == Guide) {
            var sections = new List<string>{ prompt, Str(frame,"description") };
            if (data != null) {
                if (screen == "map" && path != null) {
                    var routeLines = new List<string> { path.Name };
                    if (!string.IsNullOrWhiteSpace(path.Reason)) routeLines.Add(path.Reason);
                    sections.Add(string.Join("\n", routeLines));
                    foreach (var n in data.Notes) {
                        if (string.IsNullOrWhiteSpace(n)) continue;
                        if (n == path.Name || n == path.Reason) continue;
                        if (preview && n == data.Summary) continue;
                        sections.Add(n);
                    }
                } else {
                    sections.AddRange(data.Notes);
                    if (path != null) {
                        var routeLines = new List<string>();
                        if (preview || !data.Notes.Contains(path.Name)) routeLines.Add(path.Name);
                        if (!string.IsNullOrWhiteSpace(path.Reason) && !data.Notes.Contains(path.Reason)) routeLines.Add(path.Reason);
                        if (routeLines.Count > 0) sections.Add(string.Join("\n", routeLines));
                    }
                }
            }
            sections.AddRange(detailRows);
            if (data?.Sources != null && screen == "reward") evidence.AddRange(data.Sources);
            else if (data != null) sections.AddRange(data.Ledger);
            body = string.Join("\n\n",sections.Where(s => !string.IsNullOrWhiteSpace(s)));
            drawerTitle = hero;
        }
        hud.ShowDetails(opened,drawerTitle,body,ko,opened == Guide && routes.Length > 1,evidence);
        var protectedAreas = HudBindings.Protected().ToList();
        // Ancient options reach under the name banner, and scrollable screens (map, deck/pile card grids)
        // move their option controls while scrolling — keep the panel anchored at its corner instead of
        // letting moving controls drag it along. Map static pen tools are still avoided inside Place().
        bool fixedPanelCorner = screen is "ancient" or "map" or "upgrade"
            || (screen == "selection" && subscreen != "NPlayerHand");
        var panelObstacles = fixedPanelCorner
            ? new List<Control>()
            : (protectedAreas.Count > 0 ? obstacles.Concat(protectedAreas).Distinct().ToList() : obstacles);
        hud.Place(prefs?.Position, panelObstacles, map: screen == "map");
        // Claimed-reward buttons stack like event options, so their badges use the same corner layout.
        string layout = screen == "reward" && Str(frame,"subscreen") == "NRewardsScreen" ? "rewards" : screen;
        hud.Marks.Set(layout,marks,obstacles,font+1,nodes,Coord(graph.GetValueOrDefault("current") as Fields),path,preview || isLocalPreview,hud.TopBarBottom,protectedAreas);
        LayoutMarks(hud);
        SyncNonCombatHover(hud);
    }
    private void UpdateMetrics(RunHudView hud, Fields frame, Fields run, Fields[] options, Presentation? data, string? choice, HudRoute? path, bool ko) {
        string L(string k,string e) => ko ? k : e;
        var metrics = new List<(string,string,Color)>();
        if (screen == "map" && path?.Stats is { } st && (st.Fights + st.Elites + st.Rests + st.Shops + st.Unknowns + st.Quests > 0)) {
            metrics.Add((L("엘리트","Elites"), st.Elites.ToString(), st.Elites > 0 ? HudStyle.Danger.Lightened(.15f) : HudStyle.Muted));
            metrics.Add((L("휴식","Rests"), st.Rests.ToString(), st.Rests > 0 ? HudStyle.Positive : HudStyle.Muted));
            metrics.Add((L("상점","Shops"), st.Shops.ToString(), st.Shops > 0 ? HudStyle.Gold : HudStyle.Muted));
            if (st.MaxNoRestCombats > 0) {
                string stretch = st.MaxNoRestEstDamage is double dmg
                    ? $"{st.MaxNoRestCombats} (~{Math.Round(dmg):0})"
                    : st.MaxNoRestCombats.ToString();
                metrics.Add((L("무휴식","Stretch"), stretch, st.MaxNoRestCombats >= 4 ? HudStyle.Gold : HudStyle.Ink));
            }
        } else if (screen == "reward" && data?.Options.FirstOrDefault(o => o.Key == choice)?.Stats is { } stats) {
            foreach (var stat in stats.Where(s => s.Kind is "pick" or "win" or "delta")) {
                Color tone = stat.Kind == "win" ? HudStyle.Positive
                    : stat.Kind == "delta" ? HudStyle.DeltaColor(stat.Value)
                    : HudStyle.Ink;
                metrics.Add((stat.Label, stat.Value, tone));
            }
        } else if (screen == "shop") {
            metrics.Add((L("골드","Gold"),Str(run,"gold"),HudStyle.Gold));
            if (data?.Purchases.FirstOrDefault(p => !p.Alternative) is { } buy) {
                metrics.Add((L("구매 합계","Total"),buy.Cost.ToString(),HudStyle.Ink));
                metrics.Add((L("잔액","Remaining"),buy.Remaining.ToString(),HudStyle.Gold));
            }
        }
        else if (screen == "rest") {
            var heal = options.FirstOrDefault(o => o.ContainsKey("heal"));
            if (heal != null) metrics.Add((L("회복량","Heal"),"+" + Str(heal,"heal"),HudStyle.Positive));
        }
        hud.Metrics(metrics);
    }

    private static string MapOptionName(Fields option, Fields[] allOptions, bool ko) {
        string name = Str(option, "mapKind").ToLowerInvariant() switch {
            "monster" or "combat" => ko ? "전투" : "Fight", "restsite" or "rest_site" or "rest" => ko ? "휴식" : "Rest",
            "elite" => ko ? "엘리트" : "Elite", "treasure" => ko ? "보물" : "Treasure",
            "shop" or "merchant" => ko ? "상점" : "Shop", "unknown" => ko ? "물음표" : "?",
            "boss" => ko ? "보스" : "Boss", "ancient" => ko ? "고대인" : "Ancient", _ => Str(option,"name")
        };
        string label;
        if (Coord(option) is { } id) {
            var cols = allOptions.Select(Coord).Where(c => c.HasValue).Select(c => c!.Value.Item1).Distinct().OrderBy(x => x).ToArray();
            int pos = Array.IndexOf(cols, id.Item1);
            string? dir = cols.Length switch {
                2 => pos == 0 ? (ko ? "왼쪽" : "Left") : (ko ? "오른쪽" : "Right"),
                3 => pos == 0 ? (ko ? "왼쪽" : "Left") : pos == 1 ? (ko ? "가운데" : "Center") : (ko ? "오른쪽" : "Right"),
                _ => null
            };
            label = dir != null
                ? (ko ? $"{dir} ({id.Item1 + 1}열) · {name}" : $"{dir} (Col {id.Item1 + 1}) · {name}")
                : (ko ? $"{id.Item1 + 1}열 · {name}" : $"Column {id.Item1 + 1} · {name}");
        } else {
            label = name;
        }
        if (Equals(option.GetValueOrDefault("usesBoots"), true))
            label += ko ? " · 날개 장화" : " · Boots";
        return label;
    }

    private void BuildChoices(Fields[] options, Presentation? data, Dictionary<(int,int),Control> nodes, string? choice,
            string[] choices, bool ko, List<HudMarks.Mark> marks, List<Control> obstacles, List<string> detailRows,
            List<HudStat> evidence) {
        string L(string k,string e) => ko ? k : e;
        foreach (var option in options) {
            string key = Str(option,"key"), name = Str(option,"name");
            int pickIdx = choices.Length > 1 ? Array.IndexOf(choices, key) : -1;
            bool picked = choices.Length > 1 ? pickIdx >= 0 : choice == key;
            var node = HudBindings.Bound(option);
            if (screen == "map" && Coord(option) is { } id) {
                node = nodes.GetValueOrDefault(id);
                name = MapOptionName(option, options, ko);
            }
            if (Str(option,"kind") == "leave") name = L("나가기","Leave shop");
            if (Str(option,"kind") == "remove") name = L("카드 제거","Card removal");
            if (node != null) obstacles.Add(node);
            if (screen == "combat") {
                bool isEndTurn = key == "END_TURN";
                bool isPotion = Str(option, "kind") == "potion";
                string? markKind = isEndTurn ? "END_TURN" : isPotion ? "POTION" : null;
                var briefing = data?.Plan?.Briefing;
                if (briefing is { CardGuides.Length: > 0 } && (!picked || briefing.CardGuides.Any(g => g.Key == key))) {
                    var guide = briefing.CardGuides.FirstOrDefault(g => g.Key == key);
                    if (guide != null) {
                        string roleLabel = HudStyle.RoleTag(guide.Role, ko);
                        string roleKind = isPotion ? "POTION" : guide.Role switch {
                            "opener" => "ROLE_OPENER",
                            "defend" => "ROLE_DEFEND",
                            "finisher" => "ROLE_FINISHER",
                            "hold" => "ROLE_HOLD",
                            _ => "ROLE_CORE"
                        };
                        bool active = picked && Available(option);
                        marks.Add(new(node, roleLabel, active, Note: roleKind));
                    }
                    if (opened == Guide && Str(option, "description") is { Length: > 0 } bText)
                        detailRows.Add(name + "\n" + HudStyle.GameText(bText));
                    continue;
                }
                if (picked && Available(option)) {
                    string actionLabel = isEndTurn ? "✓" : L("추천", "PLAY");
                    marks.Add(new(node, actionLabel, true, Note: markKind));
                }
                if (opened == Guide && Str(option,"description") is { Length: > 0 } text)
                    detailRows.Add(name + "\n" + HudStyle.GameText(text));
                continue;
            }
            var ins = data?.Options.FirstOrDefault(i => i.Key == key);
            var caption = ins?.Badge ?? "";
            var condition = ins?.Condition;
            bool skip = (screen is "reward" or "selection" or "upgrade" or "potion_swap")
                && (Str(option,"kind") == "skip" || Str(option,"id").Equals("SKIP",StringComparison.OrdinalIgnoreCase));
            bool leave = screen == "shop"
                && (Str(option,"kind") == "leave" || Str(option,"id").Equals("LEAVE",StringComparison.OrdinalIgnoreCase));
            bool inBundle = screen == "shop" && data?.Purchases.Any(p => !p.Alternative && p.Keys.Contains(key)) == true;
            // On large deck grids or in-place hand selection, only badge the picked card so cards stay uncluttered.
            bool deckGrid = (screen is "upgrade" or "selection" && options.Length > 6)
                || (screen == "selection" && subscreen == "NPlayerHand");
            bool mapHoverAnchor = screen == "map" && Available(option) && node != null;
            if (Available(option) && (!deckGrid || picked || !string.IsNullOrEmpty(condition))
                && (picked || inBundle || caption.Length > 0 || mapHoverAnchor)) {
                // Older desktops append the condition to the badge; move it to hover tooltip instead of card clutter.
                if (!string.IsNullOrEmpty(condition) && caption.EndsWith(condition,StringComparison.Ordinal))
                    caption = caption[..^condition.Length].TrimEnd();
                if (skip && caption.Length == 0) caption = L("넘기기","Skip");
                if (leave) caption = caption.Length > 0 ? L("나가기", "Leave") + " · " + caption : L("상점 나가기", "Leave shop");
                if (inBundle && !picked) caption = L("세트", "Bundle") + (caption.Length > 0 ? " · " + caption : "");
                if (pickIdx >= 0) {
                    string orderTag = $"#{pickIdx + 1}";
                    caption = caption.Length > 0 ? $"{orderTag} · {caption}" : orderTag;
                }
                if (caption.Length == 0 && !mapHoverAnchor) caption = name;
                var hoverLines = new[] { ins?.RouteSummary, condition, ins?.Reason }
                    .Where(s => !string.IsNullOrWhiteSpace(s))
                    .Distinct()
                    .ToArray();
                string? hoverBody = hoverLines.Length > 0 ? string.Join("\n", hoverLines) : null;
                string? crest = picked && !skip && !leave && screen is "reward" or "upgrade" or "selection"
                    ? (pickIdx >= 0 ? L($"추천 #{pickIdx + 1}", $"PICK #{pickIdx + 1}") : L("추천", "PICK"))
                    : null;
                marks.Add(new(node, caption, picked || inBundle, Note: condition, Skip: skip || leave,
                    Row: (screen == "shop" && !(leave && picked)) ? null : (caption.Length > 0 ? (name + "  " + caption + (string.IsNullOrEmpty(condition) ? "" : "\n" + condition)) : null),
                    Tier: ins?.Tier, HoverTitle: name, HoverBody: hoverBody, OptionKey: key, Crest: crest));
            }
            if (opened != Guide) continue;
            string heading = (picked ? (pickIdx >= 0 ? $"[#{pickIdx + 1}] " : "[#1] ") : "") + name + (!Available(option) ? L(" · 선택 불가"," · Unavailable") : "");
            var facts = new List<string>();
            if (screen == "shop" && option.ContainsKey("cost"))
                facts.Add(Str(option,"cost") + " G" + (Equals(option.GetValueOrDefault("onSale"),true) ? L(" · 할인"," · Sale") : ""));
            if (option.ContainsKey("heal")) facts.Add(L("회복량 +","Heal +") + Str(option,"heal"));
            if (option.ContainsKey("upgradedCost")) facts.Add(L("비용 ","Cost ") + Str(option,"cost") + " → " + Str(option,"upgradedCost"));
            if (Str(option,"description") is { Length: >0 } desc && desc != name) facts.Add(HudStyle.GameText(desc));
            if (Str(option,"upgradedDescription") is { Length: >0 } upgraded) facts.Add("→ " + HudStyle.GameText(upgraded));
            if (screen == "reward" && data?.Sources != null) {
                evidence.Add(new(picked ? "recommended" : "heading",heading,""));
                if (ins?.Stats != null) evidence.AddRange(ins.Stats);
                facts.AddRange(new[]{ins?.Reason,condition}.OfType<string>());
                foreach (var line in facts.Where(s => s.Length > 0).Distinct()) evidence.Add(new("note",line,""));
                if (ins?.TierDetails.Length == 0 && ins.Tier is {Length: > 0} tier) evidence.Add(new("note",tier,""));
                foreach (var line in ins?.TierDetails ?? Array.Empty<string>()) evidence.Add(new("note",line,""));
                continue;
            }
            facts.Insert(0,heading);
            foreach (var fact in new[]{ins?.RouteSummary,condition,ins?.Metrics,ins?.Facts})
                if (!string.IsNullOrEmpty(fact)) facts.Add(fact);
            detailRows.Add(string.Join("\n",facts));
        }
    }

    private void SyncNonCombatHover(RunHudView hud) {
        if (hud.DeckInspector.IsOpen) {
            UpdateHoveredMapRoute(hud, null);
            return;
        }
        if (hud.DrawerOpen) {
            hud.InfoTooltip.Hide();
            UpdateHoveredMapRoute(hud, null);
            return;
        }
        var vp = hud.Root.GetViewport();
        if (vp == null) return;
        var mouse = vp.GetMousePosition();
        if (hud.PanelRect.HasPoint(mouse)) {
            hud.InfoTooltip.Hide();
            UpdateHoveredMapRoute(hud, null);
            return;
        }
        var hovered = hud.Marks.FindHovered(mouse);
        if (screen == "map") {
            var routes = activeReply?.Presentation?.Routes;
            string? nextHover = hovered?.OptionKey is { Length: > 0 } k && routes != null && routes.Any(r => r.Key == k)
                ? k : null;
            UpdateHoveredMapRoute(hud, nextHover);
        }
        if (hovered != null && !string.IsNullOrWhiteSpace(hovered.Body)) {
            List<Rect2>? avoidRects = null;
            if (screen == "shop") {
                avoidRects = new List<Rect2>(hud.Marks.ProtectedRects.Count + 1);
                avoidRects.AddRange(hud.Marks.ProtectedRects);
                if (hud.PanelRect.Size.X > 0f && hud.PanelRect.Size.Y > 0f) avoidRects.Add(hud.PanelRect);
            }
            hud.InfoTooltip.Show(hovered.Anchor, null, hovered.Title, hovered.Badge, hovered.Body, hovered.Accent, hovered.Anchor, rightOfDock: false, avoidRects: avoidRects);
        } else {
            hud.InfoTooltip.Hide();
        }
    }

    private void UpdateHoveredMapRoute(RunHudView hud, string? nextHover) {
        if (hoveredMapRouteKey == nextHover) return;
        hoveredMapRouteKey = nextHover;
        var routes = activeReply?.Presentation?.Routes;
        if (routes == null || routes.Length == 0) return;
        string? choice = activeReply?.Choice;
        var path = routes.FirstOrDefault(r => r.Key == (hoveredMapRouteKey ?? routeKey ?? choice))
            ?? routes.FirstOrDefault();
        bool preview = path != null && (choice == null || path.Key != choice);
        hud.Marks.SetRoute(path, preview);
        LayoutMarks(hud);
    }

    public void RefreshGeometry() {
        if (combatView is { Alive: true } dock && dock.Root.Visible) {
            if (!IsCurrent()) {
                dock.Root.Hide();
                dock.HoverPreview.Hide();
                dock.InfoTooltip.Hide();
                dock.EnemyIntel.SetHoveredEnemy(null);
                dock.DeckInspector.Close();
                dock.PartyBar.ClearHighlight();
                dock.Marks.SetAllyHighlight(null, "");
                hider.Restore();
                return;
            }
            hider.RefreshLayout(dock.EnergySlotRect, dock.HandSlotRect);
            Player? livePlayer = RunReader.Current(out _, out var lp) ? lp : null;
            dock.RefreshBottomBars(livePlayer, combatKo);
            dock.PartyBar.RefreshHighlight();
            dock.HoverPreview.RefreshPosition();
            SyncCombatHandHover(dock);
            SyncCombatEnemyHover(dock);
            dock.InfoTooltip.RefreshPosition();
            dock.Marks.SetAllyHighlight(dock.PartyBar.HoveredCreatureControl, dock.PartyBar.HoveredAllyName);
            dock.Marks.Layout(dock.PanelRect, dock.DrawerRect, dock.DrawerOpen);
            return;
        }
        if (view?.Alive != true || !view.Root.Visible) return;
        if (!IsCurrent()) { view.Root.Hide(); view.HoverPreview.Hide(); view.InfoTooltip.Hide(); view.DeckInspector.Close(); return; }
        view.HoverPreview.RefreshPosition();
        view.InfoTooltip.RefreshPosition();
        if (view.DeckInspector.IsOpen) {
            UpdateHoveredMapRoute(view, null);
            return;
        }
        LayoutMarks(view);
        SyncNonCombatHover(view);
    }
    private void LayoutMarks(RunHudView hud) {
        hud.Marks.Layout(hud.PanelRect,hud.DrawerRect,hud.DrawerOpen);
        hud.Compare(hud.DrawerOpen ? "" : hud.Marks.ListRows);
    }
    private bool IsCurrent() {
        if (owner == null || !GodotObject.IsInstanceValid(owner) || !owner.IsInsideTree() || !owner.IsVisibleInTree()) return false;
        if (owner.GetTree()?.Paused == true) return false;
        if (screen == "combat") return NCombatRoom.Instance is { } room && GodotObject.IsInstanceValid(room) && ActiveScreenContext.Instance.IsCurrent(room);
        var active = ActiveScreenContext.Instance.GetCurrentScreen();
        if (ReferenceEquals(active,owner)) return true;
        if (screen == "shop" && active is NMerchantRoom shop && GodotObject.IsInstanceValid(shop) && shop.IsAncestorOf(owner)) return true;
        if (screen == "selection" && NCombatRoom.Instance is { } combatRoom && GodotObject.IsInstanceValid(combatRoom)
            && ActiveScreenContext.Instance.IsCurrent(combatRoom)
            && (ReferenceEquals(owner, combatRoom.Ui) || combatRoom.IsAncestorOf(owner))) return true;
        return active == null && ReferenceEquals(NOverlayStack.Instance?.Peek(),owner);
    }
    private void CycleRoute() {
        var routes = activeReply?.Presentation?.Routes;
        if (routes == null || routes.Length < 2) return;
        string? choice = activeReply?.Choice;
        int i = Array.FindIndex(routes,r => r.Key == (routeKey ?? choice));
        if (i < 0) i = 0;
        var next = routes[(i+1)%routes.Length];
        routeKey = next.Key;
        hoveredMapRouteKey = null;
        if (view is { Alive: true } hud) {
            bool preview = choice == null || next.Key != choice;
            hud.Marks.SetRoute(next, preview);
            LayoutMarks(hud);
        }
    }
    private void ToggleAlternative() {
        if (activeReply?.Presentation?.Plan?.Alternative is { Steps.Length: > 0 })
            useAlternative = !useAlternative;
    }
    private void Input(InputEvent ev) => Diagnostics.Guard("runHud.input", () => {
        if (!enabled || window == null || !GodotObject.IsInstanceValid(window) || !window.HasFocus() || !IsCurrent()) return;
        if (ev is InputEventKey { Keycode: Key.Escape } && Time.GetTicksMsec() < escapeSwallowUntilMs) {
            window.SetInputAsHandled();
            return;
        }
        if (combatView is { Alive: true } dock && dock.Root.Visible && dock.DeckInspector.HandleInput(ev)) {
            if (ev is InputEventKey { Keycode: Key.Escape }) escapeSwallowUntilMs = Time.GetTicksMsec() + 260;
            window.SetInputAsHandled();
            return;
        }
        if (view is { Alive: true } hud && hud.Root.Visible && hud.DeckInspector.HandleInput(ev)) {
            if (ev is InputEventKey { Keycode: Key.Escape }) escapeSwallowUntilMs = Time.GetTicksMsec() + 260;
            window.SetInputAsHandled();
            return;
        }
        if (ev is not InputEventKey { Pressed:true, Echo:false, AltPressed:true, ShiftPressed:true } key
            || key.CtrlPressed || key.MetaPressed) return;
        switch (key.Keycode) {
            case Key.G: hidden = !hidden; break;
            case Key.V:
                hidden = false;
                ToggleDeckInspector();
                break;
            case Key.D:
                hidden = false;
                if (opened == null) opened = Guide;
                else if ((combatView?.NextPage() ?? view?.NextPage()) != true) opened = null;
                break;
            case Key.R when !hidden: OnExplainToggle(); break;
            case Key.T when !hidden && screen == "combat": ToggleAlternative(); break;
            case Key.T when !hidden && screen == "map": CycleRoute(); break;
            case Key.M:
                hidden = false;
                previewPartyCount = (previewPartyCount + 1) % 4;
                break;
            default: return;
        }
        window.SetInputAsHandled();
    });
    private void ToggleDeckInspector() {
        if (combatView is { Alive: true } dock) {
            dock.Root.Visible = true;
            dock.DeckInspector.ToggleSelf();
            return;
        }
        if (view is { Alive: true } hud) {
            if (!hud.DeckInspector.IsOpen && RunReader.Current(out var state, out var me)) {
                var all = new List<InspectorPlayerSnapshot> { InspectorPlayerSnapshot.FromPlayer(me, isSelf: true) };
                foreach (var p in state.Players)
                    if (p != me) all.Add(InspectorPlayerSnapshot.FromPlayer(p, isSelf: false));
                hud.DeckInspector.Sync(all.ToArray(), combatKo);
                hud.SyncDeckButton(all[0].Deck.Count, combatKo);
            }
            hud.Root.Visible = true;
            hud.DeckInspector.ToggleSelf();
        }
    }
    private void Toggle(string id) => opened = opened == id ? null : id;
    private void SendHudAction(string action) {
        var client = activeReply?.Client ?? currentClient;
        if (string.IsNullOrEmpty(client)) return;
        requestClient = client;
        requestRevision = revision.Value;
        requestAction = action;
        requestNumber++;
    }
    private void OnRlToggle() {
        bool next = !rlEnabled;
        rlEnabled = next;
        requestRlEnabled = next;
        SendHudAction("setRlEnabled");
    }
    private void OnCombatRlToggle() {
        bool active = rlEnabled && combatRlEnabled;
        bool next = !active;
        combatRlEnabled = next;
        if (next) rlEnabled = true;
        requestCombatRlEnabled = next;
        SendHudAction("setCombatRlEnabled");
    }
    private void OnExplainToggle() {
        if (combatCoopDisabled) return;
        bool active = screen == "combat" ? (rlEnabled && combatRlEnabled) : rlEnabled;
        if (!active) return;
        if (explainWaiting) {
            SendHudAction("cancel");
            return;
        }
        if (activeReply != null && !activeReply.AiAvailable) return;
        SendHudAction("explain");
    }
    public void Close() {
        var oldWindow = window;
        var oldView = view;
        var oldCombat = combatView;
        window = null; view = null; combatView = null;
        owner = null; activeReply = null;
        opened = null; hidden = false; enabled = false; lastExternalHide = false; useAlternative = false; previewPartyCount = 0;
        explainWaiting = false;
        combatCoopDisabled = false;
        liveHandCards.Clear();
        requestClient = null; currentClient = null; routeKey = null; hoveredMapRouteKey = null; lastDesktopRoute = null; revision.Leave();
        try { hider.Restore(); } catch (Exception) { }
        try { topBarCompactor.Restore(); } catch (Exception) { }
        try { if (oldWindow != null && GodotObject.IsInstanceValid(oldWindow)) oldWindow.WindowInput -= Input; } catch (Exception) { }
        try { oldView?.Dispose(); } catch (Exception) { }
        try { oldCombat?.Dispose(); } catch (Exception) { }
    }

    public void Shutdown() {
        Close();
        try { topBarWinRate.Dispose(); } catch (Exception) { }
    }
}
