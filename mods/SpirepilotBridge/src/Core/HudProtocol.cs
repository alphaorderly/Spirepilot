using System;
using System.Collections.Generic;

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
internal sealed class HudExplanation {
    public string Headline { get; set; } = "";
    public string Summary { get; set; } = "";
    public string AlternativeNote { get; set; } = "";
    public string Caveat { get; set; } = "";
    public string ModelLabel { get; set; } = "";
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
    public HudExplanation? Explanation { get; set; }
}
internal sealed class HudRlCandidate {
    public string Key { get; set; } = "";
    public string Label { get; set; } = "";
    public string? Target { get; set; }
    public double Prob { get; set; }
    public double? DeltaWr { get; set; }
    public double? DeltaLogit { get; set; }
    public bool Banned { get; set; }
    public bool Best { get; set; }
}
internal sealed class HudRlMetrics {
    public string Engine { get; set; } = "";
    public string Brain { get; set; } = "";
    public string Model { get; set; } = "";
    public double? WinRate { get; set; }
    public double? WinRateDelta { get; set; }
    public double? StateValue { get; set; }
    public double? ExpectedHp { get; set; }
    public double? FloorsPred { get; set; }
    public double? Entropy { get; set; }
    public double? EntropyNorm { get; set; }
    public bool IsCloseCall { get; set; }
    public int LatencyMs { get; set; }
    public HudRlCandidate[] Candidates { get; set; } = Array.Empty<HudRlCandidate>();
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
    public string[] Choices { get; set; } = Array.Empty<string>();
    /// <summary>Creature the highlighted play is aimed at; null for cards that pick no creature.</summary>
    public string? Target { get; set; }
    /// <summary>The briefing's focus enemy for the turn, independent of the highlighted card.</summary>
    public string? FocusTarget { get; set; }
    public string? SelectedRoute { get; set; }
    public bool AiAvailable { get; set; }
    public bool? RlEnabled { get; set; }
    public string? RlEngine { get; set; }
    public int? SpirenetResetFlags { get; set; }
    public string? SpirenetVocabDir { get; set; }
    public bool? CombatRlEnabled { get; set; }
    public bool? CoopAutoAi { get; set; }
    public bool? ShowTopbarWinrate { get; set; }
    public bool? ShowDetailedMetrics { get; set; }
    public bool RlSupported { get; set; }
    public double? RlWinRate { get; set; }
    public double? RlWinRateDelta { get; set; }
    public HudRlMetrics? RlMetrics { get; set; }
    public bool HasExplanation { get; set; }
    public string? Error { get; set; }
    public HudLiveTactics? CombatTactics { get; set; }
    private long writtenTicks;
    internal DateTime Written {
        get => new DateTime(System.Threading.Interlocked.Read(ref writtenTicks), DateTimeKind.Utc);
        set => System.Threading.Interlocked.Exchange(ref writtenTicks, value.ToUniversalTime().Ticks);
    }
    internal bool Recent {
        get {
            long ticks = System.Threading.Interlocked.Read(ref writtenTicks);
            if (ticks == 0) return false;
            var age = DateTime.UtcNow - new DateTime(ticks, DateTimeKind.Utc);
            return age >= TimeSpan.FromSeconds(-1) && age < TimeSpan.FromSeconds(6);
        }
    }
    internal bool Fresh(string session, long revision) => Session == session && Revision == revision && Recent;
    internal bool Matches(string session, long revision, string screen, HudReply? settings, long? request) =>
        Protocol == 2 && Fresh(session, revision) && Screen == screen && settings?.Recent == true
        && !string.IsNullOrEmpty(Client) && Client == settings.Client && Request == request;

    // Guard against explicit JSON nulls overwriting non-null default collections/strings.
    internal void Normalize() {
        Choices ??= Array.Empty<string>();
        if (Presentation is { } p) {
            p.Source ??= "";
            p.Model ??= "";
            p.Title ??= "";
            p.Tab ??= "";
            p.Summary ??= "";
            p.Purchases ??= Array.Empty<HudPurchase>();
            foreach (var purchase in p.Purchases) purchase.Keys ??= Array.Empty<string>();
            p.Notes ??= Array.Empty<string>();
            p.Ledger ??= Array.Empty<string>();
            p.Options ??= Array.Empty<HudOption>();
            foreach (var opt in p.Options) {
                opt.Key ??= "";
                opt.Badge ??= "";
                opt.Metrics ??= "";
                opt.Facts ??= "";
                opt.TierDetails ??= Array.Empty<string>();
            }
            p.Routes ??= Array.Empty<HudRoute>();
            foreach (var route in p.Routes) {
                route.Key ??= "";
                route.Name ??= "";
                route.Nodes ??= Array.Empty<int[]>();
            }
            if (p.Explanation is { } exp) {
                exp.Headline ??= "";
                exp.Summary ??= "";
                exp.AlternativeNote ??= "";
                exp.Caveat ??= "";
                exp.ModelLabel ??= "";
            }
            if (p.Plan is { } plan) {
                plan.Steps ??= Array.Empty<HudStep>();
                if (plan.Alternative is { } alt) {
                    alt.Label ??= "";
                    alt.Reason ??= "";
                    alt.Steps ??= Array.Empty<HudStep>();
                }
                if (plan.Briefing is { } b) {
                    b.Headline ??= "";
                    b.PlanStyle ??= "";
                    b.Focus ??= "";
                    b.Summary ??= "";
                    b.PriorityTarget ??= "";
                    b.PriorityTargetName ??= "";
                    b.TargetReason ??= "";
                    b.CardGuides ??= Array.Empty<HudCardGuide>();
                    b.Contingencies ??= Array.Empty<string>();
                    b.OpeningSteps ??= Array.Empty<HudStep>();
                }
            }
        }
        if (RlMetrics is { } m) {
            m.Engine ??= "";
            m.Brain ??= "";
            m.Model ??= "";
            m.Candidates ??= Array.Empty<HudRlCandidate>();
            foreach (var c in m.Candidates) {
                c.Key ??= "";
                c.Label ??= "";
            }
        }
        if (CombatTactics is { } t) {
            t.CardPreviews ??= new();
            t.KillableEnemies ??= Array.Empty<string>();
            t.LethalSteps ??= Array.Empty<HudStep>();
            t.ExcludedCards ??= Array.Empty<string>();
        }
    }
}
