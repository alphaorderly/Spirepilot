using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens.ScreenContext;
using MegaCrit.Sts2.Core.Nodes.Screens.Overlays;

namespace SpiresmithBridge;

internal sealed class RunHud {
    private readonly HudRevision revision = new();
    private Control? owner;
    private Window? window;
    private RunHudView? view;
    private HudReply? activeReply;
    private string screen = "", session = "";
    private string? opened, requestClient, routeKey;
    private long requestRevision, requestNumber;
    private bool hidden, enabled, lastExternalHide;
    private string? currentClient;
    private const string Draw = "draw", Guide = "guide";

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
        if (owner != host || screen != next || view?.Alive != true) {
            Close();
            owner = host; screen = next; session = gameSession;
            view = new RunHudView(host, () => Toggle(Draw), OnGuide, () => opened = null, CycleRoute);
            window = host.GetWindow();
            window.WindowInput += Input;
        }
        if (!IsCurrent()) {
            view!.Root.Hide();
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
            hidden = false; routeKey = null; lastExternalHide = false;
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
        enabled = prefs?.Overlay != false && (combat || prefs?.Guide != false);
        var hud = view!;
        hud.Root.Visible = enabled && !hidden;
        if (!hud.Root.Visible) return true;
        Render(frame, prefs, advice);
        return true;
    }

    private void Render(Fields frame, HudReply? prefs, HudReply? advice) {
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
        hud.Guide.Disabled = false;
        hud.Guide.Text = status switch {
            "ready" => L("연계 요청","Request combat plan"),
            "failed" => L("다시 요청","Retry"),
            _ when opened == Guide => L("상세 닫기","Close details"),
            _ when combat && status == "advice" => L("연계·근거 보기","Plan & evidence"),
            _ => combat ? L("전투 상세","Combat details") : L("선택지 상세","Choice details")
        };
        hud.Shortcuts(ko, combat && status is ("ready" or "failed"), data?.Model ?? "");
        hud.Draw.Visible = combat && run.ContainsKey("drawCount");
        hud.Draw.Text = L("뽑을 카드  ","Draw pile  ") + Str(run,"drawCount");
        string drawerTitle = sceneTitle, body = "";
        var detailRows = new List<string>();
        var evidence = new List<HudStat>();
        var marks = new List<HudMarks.Mark>();
        var obstacles = new List<Control>();
        var nodes = new Dictionary<(int,int),Control>();
        foreach (var n in Rows(graph,"nodes"))
            if (Coord(n) is { } id && HudBindings.Bound(n) is { } point) nodes[id] = point;
        BuildChoices(options, data, nodes, choice, ko, marks, obstacles, detailRows, evidence);
        UpdateParty(frame, advice, hud, ko, marks, ref drawerTitle, ref body);
        if (opened == Guide) {
            var sections = new List<string>{ prompt, Str(frame,"description") };
            if (data != null) {
                sections.AddRange(data.Notes);
                if (path != null) sections.Add(path.Name + "\n" + path.Reason);
            }
            sections.AddRange(detailRows);
            if (data?.Sources != null && screen == "reward") evidence.AddRange(data.Sources);
            else if (data != null) sections.AddRange(data.Ledger);
            body = string.Join("\n\n",sections.Where(s => !string.IsNullOrWhiteSpace(s)));
            drawerTitle = combat ? L("연계와 근거","Plan & evidence") : hero;
        }
        hud.ShowDetails(opened,drawerTitle,body,ko,opened == Guide && data?.Routes.Length > 1,evidence);
        if (combat) {
            if (NCombatRoom.Instance?.Ui?.EnergyCounterContainer is { } gem) obstacles.Add(gem);
            foreach (var actor in Rows(frame, "enemies").Concat(Rows(frame, "allies")))
                if (HudBindings.Bound(actor) is { } bound) obstacles.Add(bound);
        }
        // Ancient option controls reach under the name banner, so they never push the panel off its corner.
        hud.Place(prefs?.Position,combat,screen == "ancient" ? new List<Control>() : obstacles);
        // Claimed-reward buttons stack like event options, so their badges use the same corner layout.
        string layout = screen == "reward" && Str(frame,"subscreen") == "NRewardsScreen" ? "rewards" : screen;
        hud.Marks.Set(layout,marks,obstacles,font+1,nodes,Coord(graph.GetValueOrDefault("current") as Fields),path,preview);
        LayoutMarks(hud);
    }
    private void UpdateMetrics(RunHudView hud, Fields frame, Fields run, Fields[] options, Presentation? data, string? choice, bool ko) {
        string L(string k,string e) => ko ? k : e;
        var metrics = new List<(string,string,Color)>();
        if (screen == "combat") {
            long block = Convert.ToInt64(run.GetValueOrDefault("block"));
            var attacks = Rows(frame,"enemies").Where(e => e.ContainsKey("damage")).ToArray();
            if (attacks.Length > 0) {
                long incoming = attacks.Sum(e => Math.Max(0, Convert.ToInt64(e["damage"]))
                    * Math.Max(1, Convert.ToInt64(e.GetValueOrDefault("hits"))));
                metrics.Add((L("예고 피해","Incoming"), incoming.ToString(), incoming > block ? HudStyle.Danger : HudStyle.Positive));
            }
            if (run.ContainsKey("block")) metrics.Add((L("방어도","Block"),block.ToString(),HudStyle.Ink));
            if (run.ContainsKey("energy")) metrics.Add((L("에너지","Energy"),Str(run,"energy"),HudStyle.Gold));
        } else if (screen == "reward" && data?.Options.FirstOrDefault(o => o.Key == choice)?.Stats is { } stats) {
            foreach (var stat in stats.Where(s => s.Kind is "pick" or "win" or "delta"))
                metrics.Add((stat.Label,stat.Value,stat.Kind == "win" ? HudStyle.Positive : HudStyle.Ink));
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
                if (picked && Available(option)) marks.Add(new(node,L("추천 플레이","PLAY"),true));
                if (opened == Guide && Str(option,"description") is { Length: > 0 } text)
                    detailRows.Add(name + "\n" + HudStyle.GameText(text));
                continue;
            }
            var ins = data?.Options.FirstOrDefault(i => i.Key == key);
            var caption = ins?.Badge ?? "";
            var condition = ins?.Condition;
            bool skip = screen == "reward" && (Str(option,"kind") == "skip" || Str(option,"id").Equals("SKIP",StringComparison.OrdinalIgnoreCase));
            bool inBundle = screen == "shop" && data?.Purchases.Any(p => !p.Alternative && p.Keys.Contains(key)) == true;
            if (Available(option) && (picked || inBundle || caption.Length > 0 || (skip && data != null))) {
                // Older desktops append the condition to the badge; it is drawn as the note instead.
                if (!string.IsNullOrEmpty(condition) && caption.EndsWith(condition,StringComparison.Ordinal))
                    caption = caption[..^condition.Length].TrimEnd();
                if (skip) caption = L("넘기기","Skip") + (caption.Length > 0 ? "  |  " + caption : "");
                if (inBundle && !picked) caption = L("함께 구매", "Buy together") + (caption.Length > 0 ? " · " + caption : "");
                if (picked) caption = "★" + (caption.Length > 0 ? " " + caption : "");
                if (caption.Length == 0) caption = name;
                marks.Add(new(node,caption,picked || inBundle,Note:condition,Skip:skip,
                    Row:name + "  " + caption + (string.IsNullOrEmpty(condition) ? "" : "\n" + condition)));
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

    private void UpdateParty(Fields frame, HudReply? advice, RunHudView hud, bool ko, List<HudMarks.Mark> marks,
            ref string drawerTitle, ref string body) {
        string L(string k,string e) => ko ? k : e;
        var others = Array.Empty<Player>();
        if (screen == "combat" && RunReader.Current(out var state,out var me) && me.PlayerCombatState is { } pcs) {
            var draw = pcs.DrawPile.Cards;
            hud.Draw.Visible = true;
            hud.Draw.Text = L($"뽑을 카드  {draw.Count}",$"Draw pile  {draw.Count}");
            hud.Draw.SetPressedNoSignal(opened == Draw);
            others = state.Players.Where(p => p != me).ToArray();
            hud.SyncParty(others,Toggle,opened,ko);
            if (opened == Draw) {
                drawerTitle = L("뽑을 카드","Draw pile");
                body = CardList(draw,L("남은 카드가 없습니다.","No cards remaining."));
            } else if (others.FirstOrDefault(p => p.NetId.ToString() == opened) is { } ally) {
                drawerTitle = hud.PartyName(ally);
                var cards = ally.PlayerCombatState?.Hand.Cards;
                body = RunHudView.PowerText(ally) + "\n" + (cards == null ? L("손패 확인 불가","Hand unavailable")
                    : CardList(cards,L("빈 손패","Empty hand")));
            } else if (opened != Guide) opened = null;
        } else hud.SyncParty(others,Toggle,opened,ko);
        if (screen == "combat" && advice?.Target is { Length: > 0 } target &&
            Rows(frame,"enemies").Concat(Rows(frame,"allies")).FirstOrDefault(a => Str(a,"id") == target) is { } actor)
            marks.Add(new(HudBindings.Bound(actor),L("목표","TARGET") + "  |  HP " + Str(actor,"hp"),true,Target:true));
    }

    public void RefreshGeometry() {
        if (view?.Alive != true || !view.Root.Visible) return;
        if (!IsCurrent()) { view.Root.Hide(); return; }
        LayoutMarks(view);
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
    private void Input(InputEvent ev) {
        if (!enabled || window == null || !window.HasFocus() || !IsCurrent()
            || ev is not InputEventKey { Pressed:true, Echo:false, AltPressed:true, ShiftPressed:true } key
            || key.CtrlPressed || key.MetaPressed) return;
        switch (key.Keycode) {
            case Key.G: hidden = !hidden; break;
            case Key.D:
                hidden = false;
                if (opened == null) opened = Guide;
                else if (view?.NextPage() != true) opened = null;
                break;
            case Key.R when !hidden && screen == "combat" && CanRequest(): OnGuide(); break;
            default: return;
        }
        window.SetInputAsHandled();
    }
    private void Toggle(string id) => opened = opened == id ? null : id;
    private bool CanRequest() => activeReply is { Status: "ready" or "failed", Client: not null } a
        && a.Client == currentClient && a.Fresh(session,revision.Value);
    private void OnGuide() {
        if (!CanRequest()) { Toggle(Guide); return; }
        requestClient = activeReply!.Client;
        requestRevision = revision.Value;
        requestNumber++;
        activeReply = null;
        if (view != null) view.Guide.Disabled = true;
    }
    private static string CardList(IEnumerable<CardModel> cards,string empty) {
        var rows = cards.GroupBy(c => c.Title).OrderBy(g => g.Key,StringComparer.CurrentCulture)
            .Select(g => $"{g.Key}    ×{g.Count()}").ToArray();
        return rows.Length == 0 ? empty : string.Join("\n",rows);
    }
    public void Close() {
        if (window != null && GodotObject.IsInstanceValid(window)) window.WindowInput -= Input;
        window = null; view?.Dispose(); view = null; owner = null; activeReply = null;
        opened = null; hidden = false; enabled = false; lastExternalHide = false;
        requestClient = null; currentClient = null; routeKey = null; revision.Leave();
    }
}
