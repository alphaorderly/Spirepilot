using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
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
    private string? opened, requestClient, routeKey;
    private long requestRevision, requestNumber;
    private bool hidden, enabled, lastExternalHide, useAlternative;
    private int previewPartyCount;
    private string? currentClient;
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
            if (nextCombat) combatView = new CombatDockView(host, OnGuide, () => opened = null, ToggleAlternative);
            else view = new RunHudView(host, OnGuide, () => opened = null, CycleRoute);
            window = host.GetWindow();
            window.WindowInput += Input;
        }
        if (!IsCurrent()) {
            if (view?.Alive == true) { view.Root.Hide(); view.InfoTooltip.Hide(); }
            if (combatView?.Alive == true) { combatView.Root.Hide(); combatView.HoverPreview.Hide(); combatView.InfoTooltip.Hide(); }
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
            hidden = false; routeKey = null; lastExternalHide = false; useAlternative = false;
            if (opened == Guide) opened = null;
        }
        currentClient = prefs?.Client;
        long? request = requestRevision == revision.Value && requestClient != null && requestClient == currentClient
            ? requestNumber : null;
        if (request.HasValue)
            frame["hudRequest"] = new Fields { ["client"]=requestClient, ["number"]=requestNumber, ["revision"]=requestRevision };
        bool fresh = reply?.Matches(session, revision.Value, screen, prefs, request) == true;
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
                hider.Restore();
                return true;
            }
            RenderCombat(frame, prefs, advice, request.HasValue && !fresh);
            return true;
        }
        hider.Restore();
        var hud = view!;
        hud.Root.Visible = enabled && !hidden;
        if (!hud.Root.Visible) { hud.InfoTooltip.Hide(); return true; }
        Render(frame, prefs, advice, request.HasValue && !fresh);
        return true;
    }

    private void Render(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var hud = view!;
        bool combat = screen == "combat";
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame,"language") is "ko" or "kor";
        string L(string k,string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14,12,24);
        hud.SetStyle(font);
        string sceneTitle = screen switch {
            "combat" => L("전투","Combat"), "shop" => L("상점","Shop"), "map" => L("지도","Map"),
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
            "ready" => L("전투 연계","Combat plan"),
            _ => sceneTitle
        };
        string ribbon = data?.Tab ?? "";
        if (data?.Plan is { Steps.Length: > 0 } plan) ribbon += $"  {plan.Next + 1}/{plan.Steps.Length}";
        var options = Rows(frame,"options").ToArray();
        var graph = frame.GetValueOrDefault("map") as Fields ?? new Fields();
        var run = (Fields)frame["run"]!;
        var path = data?.Routes.FirstOrDefault(r => r.Key == (routeKey ?? choice));
        string prompt = Str(frame,"prompt");
        bool preview = path != null && path.Key != choice;
        if (preview && options.FirstOrDefault(o => Str(o, "key") == path!.Key) is { } alternate) {
            ribbon = L("대안 경로", "Alternative route");
            hero = MapOptionName(alternate, ko);
        }
        // Events name their speaker above the pick; the model moves to the footer.
        string eventLine = string.Join(" · ", new[]{Str(frame,"eventName"), Str(frame,"eventEpithet")}.Where(s => s.Length > 0));
        string origin = eventLine.Length > 0 ? eventLine : sceneTitle == hero ? "" : sceneTitle;
        // Combat shows encounter statistics until a plan replaces them.
        string note = path?.Name ?? (combat ? (status == "advice" ? "" : data?.Summary ?? "")
            : string.IsNullOrEmpty(data?.Summary) ? prompt : data!.Summary);
        hud.Header(origin, ribbon, hero, note, choice != null && !preview);
        var picked = choice == null ? null : options.FirstOrDefault(o => Str(o, "key") == choice);
        var energyCost = "";
        if (screen == "reward" && picked != null && Str(picked,"kind") == "card") {
            if (Equals(picked.GetValueOrDefault("costX"),true)) energyCost = "X";
            else if (int.TryParse(Str(picked,"cost"),out int value) && value >= 0) energyCost = value.ToString();
        }
        hud.Portrait(picked == null ? null : HudBindings.Portrait(picked),energyCost);
        UpdateMetrics(hud,frame,run,options,data,choice,ko);
        hud.Guide.Disabled = requesting;
        hud.Guide.Text = requesting ? L("요청 중…","Requesting…") : status switch {
            "ready" => L("연계 요청","Request combat plan"),
            "failed" => L("다시 요청","Retry"),
            _ when opened == Guide => L("상세 닫기","Close details"),
            _ when combat && status == "advice" => L("연계·근거 보기","Plan & evidence"),
            _ => combat ? L("전투 상세","Combat details") : L("선택지 상세","Choice details")
        };
        hud.Shortcuts(ko, combat && status == "ready", status == "failed", data?.Model ?? "");
        string drawerTitle = sceneTitle, body = "";
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var nodes = new Dictionary<(int,int),Control>();
        foreach (var n in Rows(graph,"nodes"))
            if (Coord(n) is { } id && HudBindings.Bound(n) is { } point) nodes[id] = point;
        BuildChoices(options, data, nodes, choice, ko, marks, obstacles, detailRows, evidence);
        if (opened != Guide) opened = null;
        if (opened == Guide) {
            var sections = new List<string>{ prompt, Str(frame,"description") };
            if (data != null) {
                sections.AddRange(data.Notes);
                if (path != null) {
                    var routeLines = new List<string>();
                    if (preview || !data.Notes.Contains(path.Name)) routeLines.Add(path.Name);
                    if (!string.IsNullOrWhiteSpace(path.Reason) && !data.Notes.Contains(path.Reason)) routeLines.Add(path.Reason);
                    if (routeLines.Count > 0) sections.Add(string.Join("\n", routeLines));
                }
            }
            sections.AddRange(detailRows);
            if (data?.Sources != null && screen == "reward") evidence.AddRange(data.Sources);
            else if (data != null) sections.AddRange(data.Ledger);
            body = string.Join("\n\n",sections.Where(s => !string.IsNullOrWhiteSpace(s)));
            drawerTitle = hero;
        }
        hud.ShowDetails(opened,drawerTitle,body,ko,opened == Guide && data?.Routes.Length > 1,evidence);
        // Ancient option controls reach under the name banner, so they never push the panel off its corner.
        hud.Place(prefs?.Position, screen == "ancient" ? new List<Control>() : obstacles);
        // Claimed-reward buttons stack like event options, so their badges use the same corner layout.
        string layout = screen == "reward" && Str(frame,"subscreen") == "NRewardsScreen" ? "rewards" : screen;
        hud.Marks.Set(layout,marks,obstacles,font+1,nodes,Coord(graph.GetValueOrDefault("current") as Fields),path,preview);
        LayoutMarks(hud);
        SyncNonCombatHover(hud);
    }
    private void UpdateMetrics(RunHudView hud, Fields frame, Fields run, Fields[] options, Presentation? data, string? choice, bool ko) {
        string L(string k,string e) => ko ? k : e;
        var metrics = new List<(string,string,Color)>();
        if (screen == "reward" && data?.Options.FirstOrDefault(o => o.Key == choice)?.Stats is { } stats) {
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

    private static string MapOptionName(Fields option, bool ko) {
        string name = Str(option, "mapKind").ToLowerInvariant() switch {
            "monster" or "combat" => ko ? "전투" : "Fight", "restsite" or "rest_site" or "rest" => ko ? "휴식" : "Rest",
            "elite" => ko ? "엘리트" : "Elite", "treasure" => ko ? "보물" : "Treasure",
            "shop" or "merchant" => ko ? "상점" : "Shop", "unknown" => ko ? "물음표" : "?",
            "boss" => ko ? "보스" : "Boss", "ancient" => ko ? "고대인" : "Ancient", _ => Str(option,"name")
        };
        return Coord(option) is { } id ? (ko ? $"{id.Item1+1}열" : $"Column {id.Item1+1}") + " · " + name : name;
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
                name = MapOptionName(option, ko);
            }
            if (Str(option,"kind") == "leave") name = L("나가기","Leave shop");
            if (Str(option,"kind") == "remove") name = L("카드 제거","Card removal");
            if (node != null) obstacles.Add(node);
            if (screen == "combat") {
                bool isEndTurn = key == "END_TURN";
                bool isPotion = Str(option, "kind") == "potion";
                string? markKind = isEndTurn ? "END_TURN" : isPotion ? "POTION" : null;
                var steps = data?.Plan?.Steps;
                int nextIdx = data?.Plan?.Next ?? 0;
                if (useAlternative && data?.Plan?.Alternative is { Steps.Length: > 0 } alt) {
                    steps = alt.Steps;
                    nextIdx = 0;
                }
                if (picked && Available(option)) {
                    string stepLabel = steps is { Length: > 1 } ? (nextIdx + 1).ToString() : "★";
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
            if (Available(option) && (!deckGrid || picked || !string.IsNullOrEmpty(condition))
                && (picked || inBundle || caption.Length > 0)) {
                // Older desktops append the condition to the badge; move it to hover tooltip instead of card clutter.
                if (!string.IsNullOrEmpty(condition) && caption.EndsWith(condition,StringComparison.Ordinal))
                    caption = caption[..^condition.Length].TrimEnd();
                if (skip && caption.Length == 0) caption = L("넘기기","Skip");
                if (inBundle && !picked) caption = L("세트", "Bundle") + (caption.Length > 0 ? " · " + caption : "");
                if (picked) caption = "★" + (caption.Length > 0 ? " " + caption : "");
                if (caption.Length == 0) caption = name;
                var hoverLines = new[] { condition, ins?.Reason }
                    .Where(s => !string.IsNullOrWhiteSpace(s))
                    .Distinct()
                    .ToArray();
                string? hoverBody = hoverLines.Length > 0 ? string.Join("\n", hoverLines) : null;
                marks.Add(new(node, caption, picked || inBundle, Note: condition, Skip: skip,
                    Row: name + "  " + caption + (string.IsNullOrEmpty(condition) ? "" : "\n" + condition),
                    Tier: ins?.Tier, HoverTitle: name, HoverBody: hoverBody));
            }
            if (opened != Guide) continue;
            string heading = (picked ? "★ " : "") + name + (!Available(option) ? L(" · 선택 불가"," · Unavailable") : "");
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
            foreach (var fact in new[]{condition,ins?.Metrics,ins?.Facts})
                if (!string.IsNullOrEmpty(fact)) facts.Add(fact);
            detailRows.Add(string.Join("\n",facts));
        }
    }

    private void SyncNonCombatHover(RunHudView hud) {
        if (hud.DrawerOpen) { hud.InfoTooltip.Hide(); return; }
        var mouse = hud.Root.GetViewport().GetMousePosition();
        if (hud.PanelRect.HasPoint(mouse)) { hud.InfoTooltip.Hide(); return; }
        var hovered = hud.Marks.FindHovered(mouse);
        if (hovered != null)
            hud.InfoTooltip.Show(hovered.Anchor, null, hovered.Title, hovered.Badge, hovered.Body, hovered.Accent, hovered.Anchor, rightOfDock: false);
        else
            hud.InfoTooltip.Hide();
    }

    private void RenderCombat(Fields frame, HudReply? prefs, HudReply? advice, bool requesting) {
        var dock = combatView!;
        bool ko = prefs?.Language is string lang ? lang == "ko" : Str(frame, "language") is "ko" or "kor";
        string L(string k, string e) => ko ? k : e;
        int font = Math.Clamp(prefs?.FontSize ?? 14, 12, 24);
        dock.SetStyle(font);

        var data = advice?.Presentation;
        var status = advice?.Status;
        var plan = data?.Plan;
        var alt = plan?.Alternative is { Steps.Length: > 0 } a ? a : null;
        if (alt == null) useAlternative = false;
        bool showingAlt = useAlternative && alt != null;
        var activeSteps = showingAlt ? alt!.Steps : (plan?.Steps ?? Array.Empty<HudStep>());
        int activeNext = showingAlt ? 0 : (plan?.Next ?? 0);
        var activeOutcome = showingAlt ? alt!.Outcome : plan?.Outcome;
        var activeChoice = showingAlt ? alt!.Steps[0].Key : advice?.Choice;
        var activeTarget = showingAlt ? alt!.Steps[0].Target : advice?.Target;
        bool isLocalLethal = !showingAlt && plan?.IsLocalLethal == true;

        string hero = showingAlt
            ? $"{alt!.Label} · {alt.Steps[0].Label}"
            : status switch {
                "advice" => isLocalLethal ? L("★ 확정 킬각", "★ Guaranteed Lethal") : (data?.Title ?? L("전투 연계", "Combat plan")),
                "waiting" => L("AI 계산 중…", "Waiting for AI…"),
                "setup" => L("앱에서 AI 연결 필요", "Connect AI in the app"),
                "failed" => L("추천 요청 실패", "Recommendation failed"),
                "ready" => L("전투 연계", "Combat plan"),
                _ => L("전투", "Combat")
            };
        string stepProgress = activeSteps.Length > 0 ? $"{activeNext + 1}/{activeSteps.Length}" : "";
        string note = showingAlt ? alt!.Reason : (status == "advice" ? "" : data?.Summary ?? "");
        string? altBtnText = alt == null ? null : showingAlt
            ? L("◂ 기본 플랜 보기", "◂ Main plan")
            : (ko ? $"대안: {alt.Label}" : $"Alt: {alt.Label}");
        string? safetyWarning = advice?.CombatGuard ?? plan?.SafetyWarning;

        var run = (Fields)frame["run"]!;
        long block = Convert.ToInt64(run.GetValueOrDefault("block"));
        var attacks = Rows(frame, "enemies").Where(e => e.ContainsKey("damage")).ToArray();
        long incoming = attacks.Sum(e => Math.Max(0, Convert.ToInt64(e["damage"])) * Math.Max(1, Convert.ToInt64(e.GetValueOrDefault("hits"))));
        dock.SyncAdvice(hero, stepProgress, note, activeSteps, activeNext, activeOutcome, isLocalLethal, altBtnText, safetyWarning, incoming, attacks.Length > 0, block, activeChoice != null, ko);

        dock.Guide.Disabled = requesting;
        dock.Guide.Text = requesting ? L("요청 중…", "Requesting…") : status switch {
            "ready" => L("연계 요청", "Request combat plan"),
            "failed" => L("다시 요청", "Retry"),
            _ when isLocalLethal && opened != Guide => L("AI 플랜 요청", "Ask AI instead"),
            _ when opened == Guide => L("상세 닫기", "Close details"),
            _ when status == "advice" => L("연계·근거 보기", "Plan & evidence"),
            _ => L("전투 상세", "Combat details")
        };
        dock.SyncShortcutTooltip(ko, status == "ready" || isLocalLethal, status == "failed", alt != null, data?.Model ?? "");

        var others = Array.Empty<Player>();
        if (RunReader.Current(out var state, out var me) && me.PlayerCombatState is { } pcs) {
            dock.SyncRelics(me.Relics);
            dock.SyncDrawPile(pcs.DrawPile, ko);
            dock.SyncDiscardPile(pcs.DiscardPile, ko);
            others = state.Players.Where(p => p != me).ToArray();
            if (others.Length > 0) dock.PartyBar.Sync(others, ko);
            else dock.PartyBar.SyncPreview(me, pcs, previewPartyCount, ko);
        } else {
            dock.PartyBar.Sync(others, ko);
        }

        var options = Rows(frame, "options").ToArray();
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

        // Preview hovered future step's card/potion -> target arc live in-game!
        if (dock.HoveredStepIndex is int hi && hi >= 0 && hi < activeSteps.Length && hi != activeNext) {
            var hStep = activeSteps[hi];
            var hOpt = options.FirstOrDefault(o => Str(o, "key") == hStep.Key);
            if (hOpt != null && HudBindings.Bound(hOpt) is { } hNode) {
                string hKind = Str(hOpt, "kind") == "potion" ? "POTION" : "CARD";
                marks.Add(new(hNode, hKind, false, Note: "PREVIEW_CARD"));
            }
            if (!string.IsNullOrEmpty(hStep.Target) &&
                actors.FirstOrDefault(a => Str(a, "id") == hStep.Target) is { } hActor &&
                HudBindings.Bound(hActor) is { } hTargetNode) {
                marks.Add(new(hTargetNode, "", false, Note: "PREVIEW_TARGET"));
            }
        }

        // End-turn safety guard halo when no active card plan is guiding the player
        if (!string.IsNullOrWhiteSpace(safetyWarning) && activeSteps.Length == 0 &&
            options.FirstOrDefault(o => Str(o, "key") == "END_TURN") is { } endOpt &&
            HudBindings.Bound(endOpt) is { } endNode) {
            marks.Add(new(endNode, "", false, Note: "GUARD"));
        }

        foreach (var unit in actors)
            if (HudBindings.Bound(unit) is { } bound) obstacles.Add(bound);

        string body = "";
        if (opened == Guide) {
            var sections = new List<string>();
            if (data != null) {
                sections.AddRange(data.Notes);
                sections.AddRange(data.Ledger);
            }
            sections.AddRange(detailRows);
            body = string.Join("\n\n", sections.Where(s => !string.IsNullOrWhiteSpace(s)));
        } else {
            opened = null;
        }
        dock.ShowDetails(opened, L("연계와 근거", "Plan & evidence"), body, ko, evidence);
        dock.Place();
        hider.Sync(true, others.Length > 0, dock.EnergyAnchorCenter, dock.EnergyAnchorScale);
        dock.Marks.Set("combat", marks, obstacles, font + 1, emptyNodes, null, null, false);
        dock.Marks.Layout(dock.PanelRect, dock.DrawerRect, dock.DrawerOpen);
    }

    public void RefreshGeometry() {
        if (combatView is { Alive: true } dock && dock.Root.Visible) {
            if (!IsCurrent()) { dock.Root.Hide(); dock.HoverPreview.Hide(); dock.InfoTooltip.Hide(); hider.Restore(); return; }
            hider.RefreshRelocation(dock.EnergyAnchorCenter, dock.EnergyAnchorScale);
            dock.HoverPreview.RefreshPosition();
            dock.InfoTooltip.RefreshPosition();
            dock.Marks.Layout(dock.PanelRect, dock.DrawerRect, dock.DrawerOpen);
            return;
        }
        if (view?.Alive != true || !view.Root.Visible) return;
        if (!IsCurrent()) { view.Root.Hide(); view.InfoTooltip.Hide(); return; }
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
        int i = Array.FindIndex(routes,r => r.Key == (routeKey ?? activeReply?.Choice));
        routeKey = routes[(i+1)%routes.Length].Key;
    }
    private void ToggleAlternative() {
        if (activeReply?.Presentation?.Plan?.Alternative is { Steps.Length: > 0 })
            useAlternative = !useAlternative;
    }
    private void Input(InputEvent ev) {
        if (!enabled || window == null || !window.HasFocus() || !IsCurrent()
            || ev is not InputEventKey { Pressed:true, Echo:false, AltPressed:true, ShiftPressed:true } key
            || key.CtrlPressed || key.MetaPressed) return;
        switch (key.Keycode) {
            case Key.G: hidden = !hidden; break;
            case Key.D:
                hidden = false;
                if (opened == null) opened = Guide;
                else if ((combatView?.NextPage() ?? view?.NextPage()) != true) opened = null;
                break;
            case Key.R when !hidden && CanRequest(): OnGuide(); break;
            case Key.T when !hidden && screen == "combat": ToggleAlternative(); break;
            case Key.M when screen == "combat":
                hidden = false;
                previewPartyCount = (previewPartyCount + 1) % 4;
                break;
            default: return;
        }
        window.SetInputAsHandled();
    }
    private void Toggle(string id) => opened = opened == id ? null : id;
    private bool CanRequest() => activeReply is { Client: not null } a
        && (a.Status is "ready" or "failed" || a.Presentation?.Plan?.IsLocalLethal == true)
        && a.Client == currentClient && a.Fresh(session, revision.Value);
    private void OnGuide() {
        if (!CanRequest()) { Toggle(Guide); return; }
        requestClient = activeReply!.Client;
        requestRevision = revision.Value;
        requestNumber++;
        activeReply = null;
        if (view != null) view.Guide.Disabled = true;
        if (combatView != null) combatView.Guide.Disabled = true;
    }
    public void Close() {
        var oldWindow = window;
        var oldView = view;
        var oldCombat = combatView;
        window = null; view = null; combatView = null;
        owner = null; activeReply = null;
        opened = null; hidden = false; enabled = false; lastExternalHide = false; useAlternative = false; previewPartyCount = 0;
        requestClient = null; currentClient = null; routeKey = null; revision.Leave();
        try { hider.Restore(); } catch (Exception) { }
        try { if (oldWindow != null && GodotObject.IsInstanceValid(oldWindow)) oldWindow.WindowInput -= Input; } catch (Exception) { }
        try { oldView?.Dispose(); } catch (Exception) { }
        try { oldCombat?.Dispose(); } catch (Exception) { }
    }
}
