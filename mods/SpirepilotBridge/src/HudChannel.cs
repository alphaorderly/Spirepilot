using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Threading;

namespace SpirepilotBridge;

// Only presentation fields cross the return channel. File access stays on the snapshot worker.
internal sealed class HudOption {
    public string Key { get; set; } = "";
    public string Badge { get; set; } = "";
    public string? Condition { get; set; }
    public string Metrics { get; set; } = "";
    public string Facts { get; set; } = "";
    // Absent on older v2 desktops, which send the display strings above.
    public HudStat[]? Stats { get; set; }
    public string? Tier { get; set; }
    public string[] TierDetails { get; set; } = Array.Empty<string>();
    public string? Reason { get; set; }
    public string? RouteSummary { get; set; }
}
internal sealed record HudStat(string Kind, string Label, string Value, double? Percent = null);
internal sealed class HudRouteStats {
    public int Fights { get; set; }
    public int Elites { get; set; }
    public int Rests { get; set; }
    public int Shops { get; set; }
    public int Unknowns { get; set; }
    public int Quests { get; set; }
    public int MaxNoRestCombats { get; set; }
    public double? MaxNoRestEstDamage { get; set; }
    public bool UsesBoots { get; set; }
}
internal sealed class HudRoute {
    public string Key { get; set; } = "";
    public string Name { get; set; } = "";
    public string? Reason { get; set; }
    public int[][] Nodes { get; set; } = Array.Empty<int[]>();
    public HudRouteStats? Stats { get; set; }
}
internal sealed class HudCombatOutcome {
    public bool Estimated { get; set; }
    public long ExpectedBlock { get; set; }
    public long ExpectedDamageTaken { get; set; }
    public int ExpectedKills { get; set; }
    public long EnergyLeft { get; set; }
}
internal sealed class HudAlternativePlan {
    public string Label { get; set; } = "";
    public string Reason { get; set; } = "";
    public HudStep[] Steps { get; set; } = Array.Empty<HudStep>();
    public HudCombatOutcome? Outcome { get; set; }
}
internal sealed class HudCardGuide {
    public string Key { get; set; } = "";
    public string Label { get; set; } = "";
    public string Role { get; set; } = "";
    public int Priority { get; set; }
    public string Target { get; set; } = "";
    public string TargetLabel { get; set; } = "";
    public string Note { get; set; } = "";
    public bool Playable { get; set; } = true;
}
internal sealed class HudBriefing {
    public string Headline { get; set; } = "";
    public string PlanStyle { get; set; } = "";
    public string Focus { get; set; } = "";
    public string Summary { get; set; } = "";
    public string PriorityTarget { get; set; } = "";
    public string PriorityTargetName { get; set; } = "";
    public string TargetReason { get; set; } = "";
    public HudCardGuide[] CardGuides { get; set; } = Array.Empty<HudCardGuide>();
    public string[] Contingencies { get; set; } = Array.Empty<string>();
    public string CoopNote { get; set; } = "";
    public HudStep[] OpeningSteps { get; set; } = Array.Empty<HudStep>();
    public int OpeningNext { get; set; }
    public bool OpeningStale { get; set; }
    public bool NeedsReassessment { get; set; }
    public int DrawnSince { get; set; }
    public string? StaleHint { get; set; }
}
internal sealed class HudLiveTactics {
    public Dictionary<string, string> CardPreviews { get; set; } = new();
    public HudCombatOutcome? LethalOutcome { get; set; }
    public long IncomingDamage { get; set; }
    public long CurrentBlock { get; set; }
    public long UnblockedIncoming { get; set; }
    public long MinDamageTaken { get; set; }
    public long MaxTotalBlock { get; set; }
    public long NextTurnGuaranteedDamage { get; set; }
    public long NextTurnMaxDamage { get; set; }
    public string[] KillableEnemies { get; set; } = Array.Empty<string>();
    public int AlliesActing { get; set; }
    public int AlliesTotal { get; set; }
    public bool LethalFound { get; set; }
    public HudStep[] LethalSteps { get; set; } = Array.Empty<HudStep>();
    public string? SafetyWarning { get; set; }
    public bool Estimated { get; set; }
    public string[] ExcludedCards { get; set; } = Array.Empty<string>();
}
internal sealed class HudPlan {
    public int Next { get; set; }
    public HudStep[] Steps { get; set; } = Array.Empty<HudStep>();
    public HudCombatOutcome? Outcome { get; set; }
    public HudAlternativePlan? Alternative { get; set; }
    public bool IsLocalLethal { get; set; }
    public string? SafetyWarning { get; set; }
    public HudBriefing? Briefing { get; set; }
}
internal sealed class HudStep {
    public string Key { get; set; } = "";
    public string Target { get; set; } = "";
    public string Label { get; set; } = "";
    public string Why { get; set; } = "";
}
internal sealed class HudPurchase {
    public bool Alternative { get; set; }
    public string[] Keys { get; set; } = Array.Empty<string>();
    public long Cost { get; set; }
    public long Remaining { get; set; }
}
internal sealed class Presentation {
    public string Source { get; set; } = "";
    // The provider and model alone, shown in the panel footer.
    public string Model { get; set; } = "";
    public HudPurchase[] Purchases { get; set; } = Array.Empty<HudPurchase>();
    public string Title { get; set; } = "";
    public string Tab { get; set; } = "";
    public string Summary { get; set; } = "";
    public string[] Notes { get; set; } = Array.Empty<string>();
    public string[] Ledger { get; set; } = Array.Empty<string>();
    public HudStat[]? Sources { get; set; }
    public HudOption[] Options { get; set; } = Array.Empty<HudOption>();
    public HudRoute[] Routes { get; set; } = Array.Empty<HudRoute>();
    public HudPlan? Plan { get; set; }
}
internal sealed class HudReply {
    public string? Screen { get; set; }
    public long? Request { get; set; }
    public Presentation? Presentation { get; set; }
    public int Protocol { get; set; }
    public string? Session { get; set; }
    public long Revision { get; set; }
    public int? CombatState { get; set; }
    public string? Client { get; set; }
    public string? Language { get; set; }
    public string? Position { get; set; }
    public int FontSize { get; set; } = 14;
    public bool Overlay { get; set; } = true;
    public bool Guide { get; set; } = true;
    public bool Hidden { get; set; }
    public string? Status { get; set; }
    public string? Choice { get; set; }
    /// <summary>Creature the highlighted play is aimed at; null for cards that pick no creature.</summary>
    public string? Target { get; set; }
    /// <summary>The briefing's focus enemy for the turn, independent of the highlighted card.</summary>
    public string? FocusTarget { get; set; }
    public string? SelectedRoute { get; set; }
    public string? CombatAutoMode { get; set; }
    public string? CombatFocus { get; set; }
    public bool StrategyPending { get; set; }
    public string? CombatGuard { get; set; }
    public HudLiveTactics? CombatTactics { get; set; }
    internal DateTime Written;
    internal bool Recent {
        get {
            var age = DateTime.UtcNow - Written;
            return age >= TimeSpan.FromSeconds(-1) && age < TimeSpan.FromSeconds(6);
        }
    }
    internal bool Fresh(string session, long revision) => Session == session && Revision == revision && Recent;
    internal bool Matches(string session, long revision, string screen, HudReply? settings, long? request) =>
        Protocol == 2 && Fresh(session, revision) && Screen == screen && settings?.Recent == true
        && !string.IsNullOrEmpty(Client) && Client == settings.Client && Request == request;
}

internal sealed class HudChannel {
    private static readonly JsonSerializerOptions json = new() { PropertyNameCaseInsensitive = true };
    private sealed class Slot {
        private DateTime stamp;
        private HudReply? value;
        public HudReply? Value => Volatile.Read(ref value);
        public void Read(string path, long limit) {
            try {
                var info = new FileInfo(path);
                if (info.Exists && info.Length > 0 && info.Length <= limit) {
                    if (info.LastWriteTimeUtc == stamp) return;
                    using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                    var data = JsonSerializer.Deserialize<HudReply>(file, json);
                    if (data?.Protocol == 2) {
                        data.Written = info.LastWriteTimeUtc;
                        Volatile.Write(ref value, data);
                        stamp = info.LastWriteTimeUtc;
                        return;
                    }
                }
            } catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException) { }
            stamp = default;
            Volatile.Write(ref value, null);
        }
    }
    private readonly Slot settings = new(), reply = new();
    public HudReply? Settings => settings.Value;
    public HudReply? Reply => reply.Value;
    public void Poll(string directory) {
        settings.Read(Path.Combine(directory, "hud-settings-v2.json"), 8192);
        reply.Read(Path.Combine(directory, "hud-v2.json"), 1024 * 1024);
    }
}

// Keep a recommendation through card animations and ally plays in combat.
// Combat revisions are turn-scoped (combatId + turn + playerTurn) so Layer 2 briefings
// survive teammate actions, card plays, and brief pile/map peeks; non-combat screens stay snapshot-scoped.
internal sealed class HudRevision {
    private int? previous;
    private bool previousWasCombat;
    private int? lastCombatKey;
    private long lastCombatRevision;
    public long Value { get; private set; }

    public void Leave() {
        previous = null;
        previousWasCombat = false;
    }

    public void Observe(Fields frame) {
        if (Equals(frame.GetValueOrDefault("screen"), "combat")) {
            var hash = new HashCode();
            hash.Add("combat");
            Add(ref hash, frame.GetValueOrDefault("screenId"));
            if (frame.GetValueOrDefault("run") is Fields run)
                Add(ref hash, run.GetValueOrDefault("turn"));
            if (frame.GetValueOrDefault("combatTurn") is Fields turn) {
                Add(ref hash, turn.GetValueOrDefault("combatId"));
                Add(ref hash, turn.GetValueOrDefault("playerTurn"));
            }
            int current = hash.ToHashCode();
            if (!previousWasCombat && lastCombatKey == current && lastCombatRevision > 0) {
                Value = lastCombatRevision;
            } else if (previous != current || !previousWasCombat) {
                Value++;
                lastCombatKey = current;
                lastCombatRevision = Value;
            }
            previous = current;
            previousWasCombat = true;
            return;
        }
        var nonCombat = new HashCode();
        foreach (var key in new[] { "screen", "screenId", "subscreen", "prompt", "description", "eventId", "inCombat", "run", "combatTurn", "options", "enemies", "allies", "map" })
            Add(ref nonCombat, frame.GetValueOrDefault(key));
        if (frame["screen"] is "selection" or "upgrade" or "reward" or "shop")
            foreach (var option in RunHud.Rows(frame,"options"))
                nonCombat.Add(HudBindings.Bound(option)?.GetInstanceId());
        int currentNonCombat = nonCombat.ToHashCode();
        if (previous != currentNonCombat || previousWasCombat) Value++;
        previous = currentNonCombat;
        previousWasCombat = false;
    }

    // Turn revisions keep requests alive. This separate stamp prevents rendering last board's answer
    // during the round trip to the desktop process, including changes within that same turn.
    public static int CombatState(Fields frame) {
        var hash = new HashCode();
        foreach (var key in new[] { "combatTurn", "options", "enemies", "allies", "combatModifiers", "dominion" })
            Add(ref hash, frame.GetValueOrDefault(key));
        if (frame.GetValueOrDefault("run") is Fields run)
            foreach (var key in new[] {
                "hp", "block", "energy", "stars", "powers", "relics", "endTurnBlock",
                "orbs", "orbCapacity", "osty", "ostySoak", "ostyPreBlockSoak",
                "arrows", "availableArrows", "payEnergyWithStars", "penNibActive",
                "tungstenRod", "orichalcumBlock", "beatingRemnantLeft",
                "enemyVulnerableMultiplier", "enemyWeakMultiplier"
            })
                Add(ref hash, run.GetValueOrDefault(key));
        return hash.ToHashCode();
    }

    private static void Add(ref HashCode hash, object? data) {
        switch (data) {
            case Fields fields:
                foreach (var (key, value) in fields) {
                    if (key is "savePath" or "profile" or "seed") continue;
                    hash.Add(key);
                    Add(ref hash, value);
                }
                break;
            case IEnumerable sequence when data is not string:
                foreach (var value in sequence) Add(ref hash, value);
                hash.Add(-1);
                break;
            default: hash.Add(data); break;
        }
    }
}
