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

namespace SpirepilotBridge;

internal sealed class RunHud {
    private readonly HudRevision revision = new();
    private readonly CombatUiHider hider = new();
    private Control? owner;
    private Window? window;
    private RunHudView? view;
    private CombatDockView? combatView;
    private HudReply? activeReply;
    private string screen = "", session = "";
    private string? opened, requestClient, routeKey, hoveredMapRouteKey, lastDesktopRoute;
    private long requestRevision, requestNumber;
    private string combatFocus = "balanced", lastSyncedFocus = "", combatAutoMode = "danger";
    private string requestAction = "request", requestFocus = "balanced", requestMode = "";
    private bool requestForce, hasMultiplayerAllies, combatWaiting;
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

    public bool Update(Fields frame, SceneIndex scene, string gameSession, HudChannel channel) {
        string next = Str(frame,"screen");
        var host = scene.DecisionOwner;
        if (host == null || next == "idle" || !host.IsVisibleInTree()) {
            Close(); return false;
        }
        bool nextCombat = next == "combat";
        bool alive = nextCombat ? combatView?.Alive == true : view?.Alive == true;
        if (owner != host || screen != next || !alive) {
            Close();
            owner = host; screen = next; session = gameSession;
            if (nextCombat) combatView = new CombatDockView(host, OnCombatPrimary, () => Toggle(Guide), () => opened = null, ToggleAlternative, OnCombatFocus, OnCombatAutoModeToggle);
            else {
                view = new RunHudView(host, OnGuide, () => opened = null, CycleRoute);
                var created = view;
                created.DrawRoute.Pressed += () => MapRouteDrawer.Draw(created.Marks.RouteNodes());
                created.ClearDrawing.Pressed += MapRouteDrawer.Clear;
            }
            window = host.GetWindow();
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
                ["action"] = requestAction,
                ["focus"] = requestFocus,
                ["force"] = requestForce
            };
            if (!string.IsNullOrEmpty(requestMode)) req["mode"] = requestMode;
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
                return true;
            }
            RenderCombat(frame, prefs, advice, request.HasValue && !fresh);
            return true;
        }
        hider.Restore();
        var hud = view!;
        hud.Root.Visible = enabled && !hidden;
        if (!hud.Root.Visible) { hud.HoverPreview.Hide(); hud.InfoTooltip.Hide(); hud.DeckInspector.Close(); return true; }
        Render(frame, prefs, advice, request.HasValue && !fresh);
        return true;
    }

    private void Render(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var hud = view!;
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame,"language") is "ko" or "kor";
        combatKo = ko;
        string L(string k,string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14,12,24);
        hud.SetStyle(font);
        if (RunReader.Current(out var runState, out var localPlayer)) {
            var selfSnap = InspectorPlayerSnapshot.FromPlayer(localPlayer, isSelf: true);
            var allySnaps = runState.Players.Where(p => p != localPlayer)
                .Select(p => InspectorPlayerSnapshot.FromPlayer(p, isSelf: false)).ToArray();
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
            _ => Str(frame, "subscreen") switch {
                "NDeckTransformSelectScreen" => L("카드 변환", "Transform a card"),
                "NDeckEnchantSelectScreen" => L("카드 부여", "Enchant a card"),
                "NCombatPileCardSelectScreen" => L("전투 카드 선택", "Combat card selection"),
                _ => L("카드 선택", "Card selection")
            }
        };
        var data = advice?.Presentation;
        var status = advice?.Status;
        var choice = advice?.Choice;
        string hero = status switch {
            "advice" => data?.Title ?? sceneTitle,
            "waiting" => L("AI 계산 중…","Waiting for AI…"),
            "setup" => L("앱에서 AI 연결 필요","Connect AI in the app"),
            "failed" => L("추천 요청 실패","Recommendation failed"),
            _ => sceneTitle
        };
        string ribbon = data?.Tab ?? "";
        var options = Rows(frame,"options").ToArray();
        var graph = frame.GetValueOrDefault("map") as Fields ?? new Fields();
        var run = (Fields)frame["run"]!;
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
        // Map shows the AI's actual reason in the main panel (falling back to path sequence before AI answers).
        string note = screen == "map"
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
        hud.Guide.Disabled = requesting;
        hud.Guide.Text = requesting ? L("요청 중…","Requesting…") : status switch {
            "ready" => L("연계 요청","Request combat plan"),
            "failed" => L("다시 요청","Retry"),
            _ when opened == Guide => L("상세 닫기","Close details"),
            _ => L("선택지 상세","Choice details")
        };
        hud.Shortcuts(ko, false, status == "failed", data?.Model ?? "", screen == "map" && routes.Length > 1);
        string drawerTitle = sceneTitle, body = "";
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var nodes = new Dictionary<(int,int),Control>();
        foreach (var n in Rows(graph,"nodes"))
            if (Coord(n) is { } id && HudBindings.Bound(n) is { } point) nodes[id] = point;
        BuildChoices(options, data, nodes, choice, ko, marks, obstacles, detailRows, evidence);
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
        var panelObstacles = screen == "ancient"
            ? new List<Control>()
            : (protectedAreas.Count > 0 ? obstacles.Concat(protectedAreas).Distinct().ToList() : obstacles);
        // Ancient option controls reach under the name banner, so they never push the panel off its corner.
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
            bool ko, List<HudMarks.Mark> marks, List<Control> obstacles, List<string> detailRows,
            List<HudStat> evidence) {
        string L(string k,string e) => ko ? k : e;
        foreach (var option in options) {
            string key = Str(option,"key"), name = Str(option,"name");
            bool picked = choice == key;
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
                var lethalSteps = activeReply?.CombatTactics is { LethalFound: true, LethalSteps.Length: > 0 } lt
                    ? lt.LethalSteps : null;
                // A verified kill line numbers the hand instead of the briefing's role badges.
                bool lethalMarks = lethalSteps != null && !useAlternative;
                if (!lethalMarks && briefing is { CardGuides.Length: > 0 } && (!picked || briefing.CardGuides.Any(g => g.Key == key))) {
                    var guide = briefing.CardGuides.FirstOrDefault(g => g.Key == key);
                    if (guide != null) {
                        string roleLabel = guide.Role switch {
                            "opener" => L("선행", "OPEN"),
                            "core" => L("핵심", "CORE"),
                            "finisher" => L("마무리", "KILL"),
                            "defend" => L("방어", "BLOCK"),
                            "hold" => L("보류", "HOLD"),
                            _ => L("선택", "OPT")
                        };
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
                var steps = lethalMarks ? lethalSteps : data?.Plan?.Steps is { Length: > 0 } ps ? ps : lethalSteps;
                int nextIdx = !lethalMarks && data?.Plan?.Steps is { Length: > 0 } ? (data?.Plan?.Next ?? 0) : 0;
                if (useAlternative && data?.Plan?.Alternative is { Steps.Length: > 0 } alt) {
                    steps = alt.Steps;
                    nextIdx = 0;
                }
                if (picked && Available(option)) {
                    string stepLabel = steps is { Length: > 1 } ? (nextIdx + 1).ToString() : "1";
                    marks.Add(new(node, stepLabel, true, Note: markKind));
                } else if (!isEndTurn && steps is { Length: > 1 }) {
                    int upcoming = Array.FindIndex(steps, Math.Min(nextIdx + 1, steps.Length), s => s.Key == key);
                    if (upcoming >= 0) marks.Add(new(node, (upcoming + 1).ToString(), false, Note: markKind));
                }
                if (opened == Guide && Str(option,"description") is { Length: > 0 } text)
                    detailRows.Add(name + "\n" + HudStyle.GameText(text));
                continue;
            }
            var ins = data?.Options.FirstOrDefault(i => i.Key == key);
            var caption = ins?.Badge ?? "";
            var condition = ins?.Condition;
            bool skip = screen == "reward" && (Str(option,"kind") == "skip" || Str(option,"id").Equals("SKIP",StringComparison.OrdinalIgnoreCase));
            bool inBundle = screen == "shop" && data?.Purchases.Any(p => !p.Alternative && p.Keys.Contains(key)) == true;
            // On large deck grids (upgrade/selection), only badge the picked card so 20+ cards do not flood the overlay.
            bool deckGrid = screen is "upgrade" or "selection" && options.Length > 6;
            bool mapHoverAnchor = screen == "map" && Available(option) && node != null;
            if (Available(option) && (!deckGrid || picked || !string.IsNullOrEmpty(condition))
                && (picked || inBundle || caption.Length > 0 || mapHoverAnchor)) {
                // Older desktops append the condition to the badge; move it to hover tooltip instead of card clutter.
                if (!string.IsNullOrEmpty(condition) && caption.EndsWith(condition,StringComparison.Ordinal))
                    caption = caption[..^condition.Length].TrimEnd();
                if (skip && caption.Length == 0) caption = L("넘기기","Skip");
                if (inBundle && !picked) caption = L("세트", "Bundle") + (caption.Length > 0 ? " · " + caption : "");
                if (caption.Length == 0 && !mapHoverAnchor) caption = name;
                var hoverLines = new[] { ins?.RouteSummary, condition, ins?.Reason }
                    .Where(s => !string.IsNullOrWhiteSpace(s))
                    .Distinct()
                    .ToArray();
                string? hoverBody = hoverLines.Length > 0 ? string.Join("\n", hoverLines) : null;
                marks.Add(new(node, caption, picked || inBundle, Note: condition, Skip: skip,
                    Row: screen == "shop" ? null : (caption.Length > 0 ? (name + "  " + caption + (string.IsNullOrEmpty(condition) ? "" : "\n" + condition)) : null),
                    Tier: ins?.Tier, HoverTitle: name, HoverBody: hoverBody, OptionKey: key));
            }
            if (opened != Guide) continue;
            string heading = (picked ? "[#1] " : "") + name + (!Available(option) ? L(" · 선택 불가"," · Unavailable") : "");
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
        var mouse = hud.Root.GetViewport().GetMousePosition();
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

    private void RenderCombat(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var dock = combatView!;
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame, "language") is "ko" or "kor";
        combatKo = ko;
        string L(string k, string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14, 12, 24);
        dock.SetStyle(font);

        var data = advice?.Presentation;
        var status = advice?.Status;
        var tactics = advice?.CombatTactics;
        string mode = advice?.CombatAutoMode ?? prefs?.CombatAutoMode ?? combatAutoMode;
        combatAutoMode = mode;
        bool aiOff = status == "off" || mode == "off";
        if (!requesting && !string.IsNullOrEmpty(advice?.CombatFocus) && advice!.CombatFocus != lastSyncedFocus) {
            combatFocus = advice.CombatFocus!;
            lastSyncedFocus = combatFocus;
        }
        var plan = data?.Plan;
        var briefing = plan?.Briefing;
        var alt = plan?.Alternative is { Steps.Length: > 0 } a ? a : null;
        if (alt == null) useAlternative = false;
        bool showingAlt = briefing == null && useAlternative && alt != null;
        var activeSteps = showingAlt ? alt!.Steps : (plan?.Steps ?? Array.Empty<HudStep>());
        int activeNext = showingAlt ? 0 : (plan?.Next ?? 0);
        var activeOutcome = showingAlt ? alt!.Outcome : plan?.Outcome;
        var lethalSteps = tactics is { LethalFound: true, LethalSteps.Length: > 0 } ? tactics.LethalSteps : null;
        // A verified kill line takes over the dock: its steps replace the briefing's guide list.
        bool lethalActive = !showingAlt && lethalSteps != null;
        if (lethalActive) {
            activeSteps = lethalSteps!;
            activeNext = 0;
            activeOutcome = tactics?.LethalOutcome;
        }
        var activeChoice = showingAlt
            ? alt!.Steps[0].Key
            : lethalActive ? lethalSteps![0].Key
            : advice?.Choice;
        var activeTarget = showingAlt
            ? alt!.Steps[0].Target
            : lethalActive ? (string.IsNullOrEmpty(lethalSteps![0].Target) ? null : lethalSteps[0].Target)
            : advice?.Target;
        // The focus enemy is drawn as its own hint; it is never borrowed as the target of an untargeted card.
        var focusTarget = lethalActive || showingAlt ? null : advice?.FocusTarget;
        bool isLocalLethal = !showingAlt && (plan?.IsLocalLethal == true || lethalActive);
        var dockBriefing = lethalActive ? null : briefing;
        bool waiting = !aiOff && ((requesting && requestAction is not ("cancel" or "setAutoMode")) || status == "waiting");
        bool strategyPending = !aiOff && advice?.StrategyPending == true;
        combatWaiting = waiting;

        string hero = showingAlt
            ? $"{alt!.Label} · {alt.Steps[0].Label}"
            : waiting
                ? L("AI 브리핑 분석 중…", "Analyzing turn…")
                : lethalActive
                    ? L("확정 킬각", "Guaranteed Lethal")
                : briefing != null
                    ? briefing.Headline
                    : status switch {
                        "off" => L("전투 전술", "Combat tactics"),
                        "advice" => isLocalLethal ? L("확정 킬각", "Guaranteed Lethal") : (data?.Title ?? L("턴 전략 브리핑", "Turn briefing")),
                        "setup" => L("앱에서 AI 연결 필요", "Connect AI in the app"),
                        "failed" => L("브리핑 요청 실패", "Briefing failed"),
                        "ready" => L("전투 전술", "Combat tactics"),
                        _ => L("전투", "Combat")
                    };
        string badgeText = lethalActive ? L("킬각", "LETHAL")
            : briefing != null
            ? (briefing.PlanStyle switch {
                "defensive" => L("방어", "DEFEND"),
                "aggressive" => L("공세", "OFFENSE"),
                "setup" => L("세팅", "SETUP"),
                "coop" => L("협동", "CO-OP"),
                _ => L("브리핑", "BRIEF")
            })
            : isLocalLethal ? L("킬각", "LETHAL")
            : activeSteps.Length > 0 ? $"{activeNext + 1}/{activeSteps.Length}" : "";
        string note = showingAlt
            ? alt!.Reason
            : lethalActive
                ? (briefing != null ? L("AI 브리핑보다 우선: ", "Overrides AI briefing: ") + briefing.Headline : "")
            : briefing != null
                ? (briefing.Contingencies.Length > 0 ? "• " + briefing.Contingencies[0] : briefing.Summary)
                : (status == "advice" ? "" : data?.Summary ?? "");
        string? altBtnText = alt == null ? null : showingAlt
            ? L("기본 플랜 보기", "Main plan")
            : (ko ? $"대안: {alt.Label}" : $"Alt: {alt.Label}");
        string? safetyWarning = advice?.CombatGuard ?? tactics?.SafetyWarning ?? plan?.SafetyWarning;

        var run = (Fields)frame["run"]!;
        long block = Convert.ToInt64(run.GetValueOrDefault("block"));
        var attacks = Rows(frame, "enemies").Where(e => e.ContainsKey("damage")).ToArray();
        long incoming = attacks.Sum(e => Math.Max(0, Convert.ToInt64(e["damage"])) * Math.Max(1, Convert.ToInt64(e.GetValueOrDefault("hits"))));
        dock.SyncAdvice(hero, badgeText, note, dockBriefing, tactics, activeSteps, activeNext, activeOutcome, isLocalLethal, altBtnText, safetyWarning, incoming, attacks.Length > 0, block, activeChoice, strategyPending, ko);

        var others = Array.Empty<Player>();
        if (RunReader.Current(out var state, out var me) && me.PlayerCombatState is { } pcs) {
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

        hasMultiplayerAllies = others.Length > 0 || (tactics?.AlliesTotal ?? 0) > 0;
        if (!hasMultiplayerAllies && combatFocus == "coop") combatFocus = "balanced";
        bool connected = prefs?.Recent == true && !string.IsNullOrEmpty(currentClient);
        bool aiAvailable = !aiOff && status != "setup" && connected;
        dock.SyncFocusRow(combatFocus, hasMultiplayerAllies, aiAvailable, ko);
        dock.SyncAutoModeButton(mode, connected && status != "setup", ko);

        dock.Guide.Visible = !aiOff;
        dock.Guide.Disabled = !waiting && (!aiAvailable || status == "setup");
        dock.Guide.Text = waiting
            ? L("취소", "Cancel")
            : status switch {
                "failed" => L("다시 요청", "Retry"),
                "setup" => L("AI 연결 필요", "Setup AI"),
                _ when briefing != null || status == "advice" => L("재분석", "Re-analyze"),
                _ => L("전략 브리핑", "Turn briefing")
            };
        HudIcons.SetButtonIcon(dock.Guide,
            waiting ? HudIcons.CloseX
            : status == "setup" ? null
            : (briefing != null || status == "advice" || status == "failed") ? HudIcons.AutoSync
            : HudIcons.AiStrategist, 14);
        dock.DetailsBtn.Text = opened == Guide ? L("닫기", "Close") : L("상세", "Info");
        HudIcons.SetButtonIcon(dock.DetailsBtn, opened == Guide ? HudIcons.CloseX : HudIcons.InfoBadge, 14);
        dock.SyncShortcutTooltip(ko, waiting, briefing != null, alt != null, data?.Model ?? "");

        var options = Rows(frame, "options").ToArray();
        liveHandCards.Clear();
        foreach (var opt in options) {
            if (Str(opt, "kind") != "card") continue;
            if (HudBindings.Bound(opt) is not { } node) continue;
            liveHandCards.Add((node, Str(opt, "key"), Str(opt, "name")));
        }

        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var emptyNodes = new Dictionary<(int, int), Control>();
        BuildChoices(options, data, emptyNodes, activeChoice, ko, marks, obstacles, detailRows, evidence);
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
        if (!string.IsNullOrWhiteSpace(safetyWarning) && tactics?.LethalFound != true &&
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
        if (opened == Guide) {
            var sections = new List<string>();
            if (briefing != null) {
                sections.Add(briefing.Headline + "\n" + briefing.Summary);
                if (!string.IsNullOrWhiteSpace(briefing.CoopNote))
                    sections.Add((ko ? "협동 · " : "Co-op · ") + briefing.CoopNote);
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
        SyncCombatHandHover(dock);
        dock.Place();
        dock.PartyBar.RefreshHighlight();
        hider.Sync(true, others.Length > 0, dock.EnergySlotRect, dock.EndTurnSlotRect, dock.HandSlotRect, dock.EnergyAnchorScale, dock.EndTurnAnchorScale);
        dock.ReserveEnergyHeight(hider.ResourceGroupSize.Y);
        dock.ReserveEndTurnHeight(hider.EndTurnGroupSize.Y);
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
        var mouse = dock.Root.GetViewport().GetMousePosition();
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
        var mouse = dock.Root.GetViewport().GetMousePosition();
        if (dock.PanelRect.HasPoint(mouse) || (dock.PartyBar.Visible && dock.PartyBar.Rect.HasPoint(mouse))) {
            dock.EnemyIntel.SetHoveredEnemy(null);
            return;
        }
        var hovered = dock.Marks.FindCombatEnemyHover(mouse);
        dock.EnemyIntel.SetHoveredEnemy(hovered?.EnemyId);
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
            hider.RefreshRelocation(dock.EnergySlotRect, dock.EndTurnSlotRect, dock.HandSlotRect, dock.EnergyAnchorScale, dock.EndTurnAnchorScale);
            dock.ReserveEndTurnHeight(hider.EndTurnGroupSize.Y);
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
        if (owner == null || !GodotObject.IsInstanceValid(owner) || !owner.IsVisibleInTree() || owner.GetTree().Paused) return false;
        if (screen == "combat") return NCombatRoom.Instance is { } room && ActiveScreenContext.Instance.IsCurrent(room);
        var active = ActiveScreenContext.Instance.GetCurrentScreen();
        if (ReferenceEquals(active,owner)) return true;
        if (screen == "shop" && active is NMerchantRoom shop && shop.IsAncestorOf(owner)) return true;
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
    private void Input(InputEvent ev) {
        if (!enabled || window == null || !window.HasFocus() || !IsCurrent()) return;
        if (combatView is { Alive: true } dock && dock.Root.Visible && dock.DeckInspector.HandleInput(ev)) {
            window.SetInputAsHandled();
            return;
        }
        if (view is { Alive: true } hud && hud.Root.Visible && hud.DeckInspector.HandleInput(ev)) {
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
            case Key.R when !hidden && screen == "combat": OnCombatPrimary(); break;
            case Key.R when !hidden && CanRequest(): OnGuide(); break;
            case Key.Key1 when !hidden && screen == "combat": OnCombatFocus("balanced"); break;
            case Key.Key2 when !hidden && screen == "combat": OnCombatFocus("defensive"); break;
            case Key.Key3 when !hidden && screen == "combat": OnCombatFocus("aggressive"); break;
            case Key.Key4 when !hidden && screen == "combat" && hasMultiplayerAllies: OnCombatFocus("coop"); break;
            case Key.T when !hidden && screen == "combat": ToggleAlternative(); break;
            case Key.T when !hidden && screen == "map": CycleRoute(); break;
            case Key.M when screen == "combat":
                hidden = false;
                previewPartyCount = (previewPartyCount + 1) % 4;
                break;
            default: return;
        }
        window.SetInputAsHandled();
    }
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
    private bool CanRequest() => activeReply is { Client: not null } a
        && (a.Status is "ready" or "failed" || a.Presentation?.Plan?.IsLocalLethal == true)
        && a.Client == currentClient && a.Fresh(session, revision.Value);
    private void SendCombatRequest(string action, string focus, bool force, string mode = "") {
        var client = activeReply?.Client ?? currentClient;
        if (string.IsNullOrEmpty(client)) return;
        requestClient = client;
        requestRevision = revision.Value;
        requestAction = action;
        requestFocus = focus;
        requestMode = mode;
        requestForce = force;
        requestNumber++;
    }
    private void OnCombatPrimary() {
        if (combatAutoMode == "off" || activeReply?.Status == "off") return;
        if (combatWaiting) {
            SendCombatRequest("cancel", combatFocus, false);
            return;
        }
        if (activeReply?.Status == "setup") return;
        bool hasBriefing = activeReply?.Presentation?.Plan != null || activeReply?.Status == "advice";
        SendCombatRequest(hasBriefing ? "reanalyze" : "request", combatFocus, hasBriefing || activeReply?.Status == "failed");
    }
    private void OnCombatFocus(string focus) {
        if (combatAutoMode == "off" || activeReply?.Status == "off") return;
        if (focus == "coop" && !hasMultiplayerAllies) return;
        bool changed = !string.Equals(combatFocus, focus, StringComparison.OrdinalIgnoreCase);
        combatFocus = focus;
        lastSyncedFocus = focus;
        if (activeReply?.Status == "setup") return;
        bool hasBriefing = activeReply?.Presentation?.Plan != null || activeReply?.Status == "advice";
        if (changed && (hasBriefing || combatWaiting))
            SendCombatRequest("reanalyze", combatFocus, true);
    }
    private void OnCombatAutoModeToggle() {
        string next = combatAutoMode is "always" or "danger" ? "manual" : "always";
        combatAutoMode = next;
        SendCombatRequest("setAutoMode", combatFocus, false, next);
    }
    private void OnGuide() {
        if (!CanRequest()) { Toggle(Guide); return; }
        requestClient = activeReply!.Client;
        requestRevision = revision.Value;
        requestAction = "request";
        requestFocus = combatFocus;
        requestForce = false;
        requestNumber++;
        activeReply = null;
        if (view != null) view.Guide.Disabled = true;
    }
    public void Close() {
        var oldWindow = window;
        var oldView = view;
        var oldCombat = combatView;
        window = null; view = null; combatView = null;
        owner = null; activeReply = null;
        opened = null; hidden = false; enabled = false; lastExternalHide = false; useAlternative = false; previewPartyCount = 0;
        combatWaiting = false; hasMultiplayerAllies = false; lastSyncedFocus = ""; requestMode = "";
        liveHandCards.Clear();
        requestClient = null; currentClient = null; routeKey = null; hoveredMapRouteKey = null; lastDesktopRoute = null; revision.Leave();
        try { hider.Restore(); } catch (Exception) { }
        try { if (oldWindow != null && GodotObject.IsInstanceValid(oldWindow)) oldWindow.WindowInput -= Input; } catch (Exception) { }
        try { oldView?.Dispose(); } catch (Exception) { }
        try { oldCombat?.Dispose(); } catch (Exception) { }
    }
}
