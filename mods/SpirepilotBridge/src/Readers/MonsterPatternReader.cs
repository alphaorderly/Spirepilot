using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.CompilerServices;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Powers;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.MonsterMoves;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;
using MegaCrit.Sts2.Core.MonsterMoves.MonsterMoveStateMachine;

namespace SpirepilotBridge;

internal sealed record EnemyIntentGlyph(
    IntentType Type,
    Texture2D? Icon,
    int? Damage,
    int Hits,
    int? CardCount
);

internal sealed record EnemyMoveEffect(
    string Kind, // "buff", "debuff", "card", "block", "heal", "summon"
    string ModelId,
    Texture2D? Icon,
    string NameKo,
    string NameEn,
    int? Amount,
    string TargetKo,
    string TargetEn,
    string DescriptionRich,
    string DescriptionPlain
);

internal sealed record EnemyActivePower(
    string Id,
    Texture2D? Icon,
    string Title,
    string DescriptionRich,
    int Amount,
    PowerType Type
);

internal sealed record EnemyMoveSummary(
    string StateId,
    string Kind,
    int? Damage,
    int Hits,
    int? Prob,
    string? RuleKo,
    string? RuleEn,
    string? ConditionKo,
    string? ConditionEn,
    string[] Details,
    int TotalHits = 1,
    EnemyIntentGlyph[]? Intents = null,
    EnemyMoveEffect[]? Effects = null
);

internal sealed record EnemyCycleStep(
    string StateId,
    EnemyIntentGlyph[] Intents,
    string TextKo,
    string TextEn
);

internal sealed record EnemyCycleSummary(
    bool Deterministic,
    int CurrentIndex,
    string[] Steps,
    string[] StateIds,
    EnemyCycleStep[]? DetailedSteps = null
);

internal sealed record EnemyPatternSnapshot(
    string EnemyId,
    string EnemyName,
    string CurrentStateId,
    string CurrentMoveKo,
    string CurrentMoveEn,
    EnemyMoveSummary[] Next,
    EnemyCycleSummary? Cycle,
    int NextMaxDamage,
    bool NextGuaranteedAttack,
    bool NextNoAttack,
    bool NextHeavyDebuff,
    bool HasConditionalBranch,
    string? ThreatBadgeKo,
    string? ThreatBadgeEn,
    string[] ExpandedLinesKo,
    string[] ExpandedLinesEn,
    /// Some rounds of this enemy's moves were not observed (mod attached mid-fight, skipped frames):
    /// repeat rules cannot be checked, so every candidate is listed without probabilities.
    bool HistoryGap = false,
    int Hp = 0,
    int MaxHp = 0,
    int Block = 0,
    EnemyIntentGlyph[]? CurrentIntents = null,
    EnemyMoveEffect[]? CurrentEffects = null,
    EnemyActivePower[]? ActivePowers = null,
    Control? Hitbox = null
);

// Zero-hook runtime inspector for STS2's MonsterMoveStateMachine.
// Reads _initialState/_currentState via reflection, tracks per-turn move history on ProcessFrame,
// evaluates repeat/cooldown exclusions for exact next-turn probabilities, and scans MoveState._onPerform IL
// to surface concrete buff/debuff/status card names without Harmony patches or 2D graph layout overhead.
internal static class MonsterPatternReader {
    private sealed class MoveHistory {
        public int LastRound = -1;
        public string LastMoveId = "";
        public readonly List<string> Moves = new();
        public bool Gap;
    }

    private enum RawDetailKind { Power, Card, Block, Heal, Summon }
    private enum RawTargetHint { Auto, Self, AllEnemies, Player, AllPlayers }
    private sealed record RawMoveDetail(RawDetailKind Kind, Type? ModelType, int? Amount, RawTargetHint Target = RawTargetHint.Auto, PileType? DestPile = null);
    /// <summary>One decoded IL instruction; Target is the absolute offset a branch jumps to.</summary>
    internal sealed record IlInstr(OpCode OpCode, object? Operand, int Offset = 0, int? Target = null);

    private static readonly FieldInfo? InitialStateField =
        typeof(MonsterMoveStateMachine).GetField("_initialState", BindingFlags.NonPublic | BindingFlags.Instance);
    private static readonly FieldInfo? CurrentStateField =
        typeof(MonsterMoveStateMachine).GetField("_currentState", BindingFlags.NonPublic | BindingFlags.Instance);
    private static readonly FieldInfo? OnPerformField =
        typeof(MoveState).GetField("_onPerform", BindingFlags.NonPublic | BindingFlags.Instance);
    private static readonly PropertyInfo? ConditionalStatesProp =
        typeof(ConditionalBranchState).GetProperty("States", BindingFlags.NonPublic | BindingFlags.Instance);

    private static readonly ConditionalWeakTable<MonsterMoveStateMachine, MoveHistory> Histories = new();
    private static readonly ConditionalWeakTable<MoveState, List<RawMoveDetail>> IlDetailCache = new();
    private static readonly Dictionary<string, EnemyPatternSnapshot> LiveSnapshots = new();
    private static readonly List<EnemyPatternSnapshot> LiveOrder = new();

    private static readonly OpCode[] SingleByteOpCodes = new OpCode[0x100];
    private static readonly OpCode[] MultiByteOpCodes = new OpCode[0x100];

    // Minimal dictionary for vanilla ConditionalBranchState labels that cannot be inferred from lambdas.
    // Key format: "MonsterClass|BranchStateId|ChildStateId" (OrdinalIgnoreCase).
    private static readonly Dictionary<string, (string Ko, string En)> ConditionLabels = new(StringComparer.OrdinalIgnoreCase) {
        ["BowlbugRock|POST_HEADBUTT|DIZZY_MOVE"] = ("방어에 막힘", "Blocked"),
        ["BowlbugRock|POST_HEADBUTT|HEADBUTT_MOVE"] = ("그 외", "Otherwise"),
        ["Fabricator|fabricateBranch|RAND"] = ("소환수 0~2", "0-2 minions"),
        ["Fabricator|fabricateBranch|DISINTEGRATE_MOVE"] = ("그 외", "Otherwise"),
        ["FrogKnight|HALF_HEALTH|BEETLE_CHARGE"] = ("HP<50% (1회)", "HP<50% (1x)"),
        ["FrogKnight|HALF_HEALTH|TONGUE_LASH"] = ("그 외", "Otherwise"),
        ["KnowledgeDemon|CurseOfKnowledgeBranch|SLAP_MOVE"] = ("디버프 3회 후", "After 3 debuffs"),
        ["KnowledgeDemon|CurseOfKnowledgeBranch|CURSE_OF_KNOWLEDGE_MOVE"] = ("그 외", "Otherwise"),
        ["LagavulinMatriarch|SLEEP_BRANCH|SLASH_MOVE"] = ("깨어남", "Awake"),
        ["LagavulinMatriarch|SLEEP_BRANCH|SLEEP_MOVE"] = ("수면 중", "Asleep"),
        ["LivingShield|SHIELD_SLAM_BRANCH|SHIELD_SLAM_MOVE"] = ("아군 생존", "Ally alive"),
        ["LivingShield|SHIELD_SLAM_BRANCH|SMASH_MOVE"] = ("혼자 남음", "Alone"),
        ["Ovicopter|SUMMON_BRANCH_STATE|LAY_EGGS_MOVE"] = ("소환수 0~2", "0-2 minions"),
        ["Ovicopter|SUMMON_BRANCH_STATE|nutritional_paste_move"] = ("그 외", "Otherwise"),
        ["Queen|YOURE_MINE_NOW_BRANCH|BURN_BRIGHT_FOR_ME_MOVE"] = ("아군 생존", "Ally alive"),
        ["Queen|YOURE_MINE_NOW_BRANCH|OFF_WITH_YOUR_HEAD_MOVE"] = ("혼자 남음", "Alone"),
        ["Queen|BURN_BRIGHT_FOR_ME_BRANCH|BURN_BRIGHT_FOR_ME_MOVE"] = ("아군 생존", "Ally alive"),
        ["Queen|BURN_BRIGHT_FOR_ME_BRANCH|OFF_WITH_YOUR_HEAD_MOVE"] = ("혼자 남음", "Alone"),
        ["SlumberingBeetle|SNORE_NEXT|ROLL_OUT_MOVE"] = ("깨어남", "Awake"),
        ["SlumberingBeetle|SNORE_NEXT|SNORE_MOVE"] = ("수면 중", "Asleep"),
        ["TestSubject|REVIVE_BRANCH|MULTI_CLAW_MOVE"] = ("1차 부활", "1st revive"),
        ["TestSubject|REVIVE_BRANCH|PHASE3_LACERATE_MOVE"] = ("2차 부활", "2nd revive"),
    };

    static MonsterPatternReader() {
        foreach (var field in typeof(OpCodes).GetFields(BindingFlags.Public | BindingFlags.Static)) {
            if (field.GetValue(null) is not OpCode op) continue;
            var val = unchecked((ushort)op.Value);
            if (val < 0x100) SingleByteOpCodes[val] = op;
            else if ((val & 0xff00) == 0xfe00) MultiByteOpCodes[val & 0xff] = op;
        }
    }

    public static void BeginCombatSample() {
        LiveSnapshots.Clear();
        LiveOrder.Clear();
    }

    public static EnemyPatternSnapshot? GetLive(string enemyId) =>
        LiveSnapshots.TryGetValue(enemyId, out var snap) ? snap : null;

    public static IReadOnlyList<EnemyPatternSnapshot> GetAllLive() => LiveOrder;

    public static Fields? ReadAndCache(Creature enemy, ICombatState state, int playerHp, Control? hitbox = null) {
        try {
            var monster = enemy.Monster;
            var sm = monster?.MoveStateMachine;
            if (monster == null || sm == null) return null;

            string enemyId = CombatReader.Key(enemy);
            var history = Histories.GetOrCreateValue(sm);
            var currentMove = monster.NextMove;
            var currentState = currentMove ?? (CurrentStateField?.GetValue(sm) as MonsterState) ?? (InitialStateField?.GetValue(sm) as MonsterState);
            if (currentState == null) return null;

            // Prefer STS2's own MonsterMoveStateMachine.StateLog so summoned enemies (round > 1) and mid-fight joins
            // never get a false history gap; fall back to round-by-round observation only if StateLog is unavailable.
            int round = state.RoundNumber;
            if (sm.StateLog is { } stateLog) {
                history.Moves.Clear();
                foreach (var logged in stateLog) {
                    if (logged != null && !string.IsNullOrEmpty(logged.Id))
                        history.Moves.Add(logged.Id);
                }
                if (currentMove != null && (history.Moves.Count == 0 || history.Moves[^1] != currentMove.Id))
                    history.Moves.Add(currentMove.Id);
                history.LastRound = round;
                history.LastMoveId = currentMove?.Id ?? "";
                history.Gap = false;
            } else if (currentMove != null && (round != history.LastRound || history.Moves.Count == 0)) {
                // First seen after round 1, or a round was skipped: earlier moves are unknown.
                if (history.Moves.Count == 0 ? round > 1 : round > history.LastRound + 1) history.Gap = true;
                history.LastRound = round;
                history.LastMoveId = currentMove.Id;
                history.Moves.Add(currentMove.Id);
                if (history.Moves.Count > 64) history.Moves.RemoveAt(0);
            } else if (currentMove != null && history.Moves.Count > 0 && history.LastMoveId != currentMove.Id) {
                // Mid-turn move change (e.g. stunned / woken up / phase transition).
                history.LastMoveId = currentMove.Id;
                history.Moves[^1] = currentMove.Id;
            }

            string monsterTypeName = monster.GetType().Name;
            var nextMoves = ResolveNextMoves(enemy, state, sm, monsterTypeName, currentMove ?? currentState, history, depth: 0);
            if (history.Gap) nextMoves = nextMoves.Select(m => m with { Prob = null }).ToList();
            var cycle = currentMove != null ? DetectCycle(enemy, state, sm, currentMove) : null;

            int nextMaxDamage = 0;
            bool hasAttack = false;
            bool allAttack = nextMoves.Count > 0;
            bool allHeavyDebuff = nextMoves.Count > 0;
            bool hasConditional = false;
            int highProbHeavyAttack = 0;

            foreach (var m in nextMoves) {
                int total = (m.Damage ?? 0) * Math.Max(1, m.Hits);
                if (total > nextMaxDamage) nextMaxDamage = total;
                bool isAtk = total > 0 || m.Kind.Contains("Attack", StringComparison.OrdinalIgnoreCase);
                if (isAtk) hasAttack = true;
                else allAttack = false;

                if (isAtk && (m.Prob ?? 0) >= 50 && total > highProbHeavyAttack)
                    highProbHeavyAttack = total;

                bool isHeavyDebuff = m.Kind.Contains("DebuffStrong", StringComparison.OrdinalIgnoreCase)
                    || m.Kind.Contains("CardDebuff", StringComparison.OrdinalIgnoreCase)
                    || m.Kind.Contains("DeathBlow", StringComparison.OrdinalIgnoreCase)
                    || m.Kind.Contains("StatusCard", StringComparison.OrdinalIgnoreCase);
                if (!isHeavyDebuff) allHeavyDebuff = false;

                if (!string.IsNullOrEmpty(m.ConditionEn)) hasConditional = true;
            }

            bool nextNoAttack = nextMoves.Count > 0 && !hasAttack;
            bool nextGuaranteedAttack = allAttack && !hasConditional;
            bool nextHeavyDebuff = allHeavyDebuff && !hasConditional;

            int heavyThreshold = Math.Max(16, (int)Math.Ceiling(Math.Max(1, playerHp) * 0.25));
            string? threatKo = null, threatEn = null;
            if (nextGuaranteedAttack && nextMaxDamage >= heavyThreshold) {
                threatKo = $"다음 공격 {nextMaxDamage}";
                threatEn = $"Next {nextMaxDamage}";
            } else if (highProbHeavyAttack >= Math.Max(22, heavyThreshold + 4)) {
                threatKo = $"다음 공격 {highProbHeavyAttack}?";
                threatEn = $"Next {highProbHeavyAttack}?";
            } else if (nextHeavyDebuff) {
                threatKo = "다음 강한 약화";
                threatEn = "Next Debuff";
            }

            var (curKo, curEn) = currentMove != null
                ? FormatMoveShortPair(enemy, state, currentMove)
                : ("?", "?");

            var currentIntents = currentMove != null
                ? BuildIntentGlyphs(enemy, state, currentMove, isLiveCurrent: true)
                : Array.Empty<EnemyIntentGlyph>();
            var currentEffects = currentMove != null
                ? ResolveMoveEffects(currentMove, state)
                : Array.Empty<EnemyMoveEffect>();
            var activePowers = enemy.Powers.Where(p => p.IsVisible).Select(p => {
                Texture2D? pIcon = null;
                try { pIcon = p.Icon; } catch (Exception) { }
                var pType = PowerType.None;
                try { pType = p.TypeForCurrentAmount; } catch (Exception) { }
                return new EnemyActivePower(
                    p.Id.Entry,
                    pIcon,
                    RunReader.Text(() => p.Title.GetFormattedText(), p.Id.Entry),
                    RunReader.PowerRawDescription(p),
                    p.DisplayAmount,
                    pType);
            }).ToArray();

            var (expKo, expEn) = BuildExpandedSummary(enemy, state, sm, monsterTypeName, currentMove?.Id ?? currentState.Id);

            var snap = new EnemyPatternSnapshot(
                EnemyId: enemyId,
                EnemyName: enemy.Name,
                CurrentStateId: currentMove?.Id ?? currentState.Id,
                CurrentMoveKo: curKo,
                CurrentMoveEn: curEn,
                Next: nextMoves.ToArray(),
                Cycle: cycle,
                NextMaxDamage: nextMaxDamage,
                NextGuaranteedAttack: nextGuaranteedAttack,
                NextNoAttack: nextNoAttack,
                NextHeavyDebuff: nextHeavyDebuff,
                HasConditionalBranch: hasConditional,
                ThreatBadgeKo: threatKo,
                ThreatBadgeEn: threatEn,
                ExpandedLinesKo: expKo,
                ExpandedLinesEn: expEn,
                HistoryGap: history.Gap,
                Hp: enemy.CurrentHp,
                MaxHp: enemy.MaxHp,
                Block: enemy.Block,
                CurrentIntents: currentIntents,
                CurrentEffects: currentEffects,
                ActivePowers: activePowers,
                Hitbox: hitbox
            );
            LiveSnapshots[enemyId] = snap;
            LiveOrder.Add(snap);
            return ToFields(snap);
        } catch (Exception) {
            return null;
        }
    }

    private static Fields ToFields(EnemyPatternSnapshot snap) {
        var nextList = new List<Fields>(snap.Next.Length);
        foreach (var m in snap.Next) {
            var item = new Fields {
                ["stateId"] = m.StateId,
                ["kind"] = m.Kind,
            };
            if (m.Damage.HasValue) {
                item["damage"] = m.Damage.Value;
                item["hits"] = m.Hits;
                if (m.TotalHits > m.Hits) item["totalHits"] = m.TotalHits;
            }
            if (m.Prob.HasValue) item["prob"] = m.Prob.Value;
            if (!string.IsNullOrEmpty(m.RuleEn)) item["rule"] = m.RuleEn;
            if (!string.IsNullOrEmpty(m.ConditionEn)) item["condition"] = m.ConditionEn;
            if (m.Details.Length > 0) item["details"] = m.Details;
            nextList.Add(item);
        }

        var threat = new Fields {
            ["nextMaxDamage"] = snap.NextMaxDamage,
            ["nextGuaranteedAttack"] = snap.NextGuaranteedAttack,
            ["nextNoAttack"] = snap.NextNoAttack,
            ["nextHeavyDebuff"] = snap.NextHeavyDebuff,
            ["hasConditionalBranch"] = snap.HasConditionalBranch,
            // Single source of the heavy-threat rule: the coach uses this instead of its own threshold.
            ["heavy"] = snap.ThreatBadgeEn != null,
            ["historyGap"] = snap.HistoryGap,
        };

        var root = new Fields {
            ["currentStateId"] = snap.CurrentStateId,
            ["next"] = nextList,
            ["threat"] = threat,
        };

        if (snap.CurrentEffects is { Length: > 0 } curEff) {
            root["currentEffects"] = curEff.Select(e => {
                var f = new Fields {
                    ["kind"] = e.Kind,
                    ["modelId"] = e.ModelId,
                    ["nameKo"] = e.NameKo,
                    ["nameEn"] = e.NameEn,
                    ["targetKo"] = e.TargetKo,
                    ["targetEn"] = e.TargetEn,
                    ["description"] = e.DescriptionPlain,
                };
                if (e.Amount.HasValue) f["amount"] = e.Amount.Value;
                return f;
            }).ToArray();
        }

        if (snap.Cycle != null) {
            root["cycle"] = new Fields {
                ["deterministic"] = snap.Cycle.Deterministic,
                ["currentIndex"] = snap.Cycle.CurrentIndex,
                ["steps"] = snap.Cycle.Steps,
            };
        }
        return root;
    }

    private static List<EnemyMoveSummary> ResolveNextMoves(
        Creature enemy, ICombatState state, MonsterMoveStateMachine sm, string monsterType,
        MonsterState fromState, MoveHistory history, int depth) {
        var result = new List<EnemyMoveSummary>();
        if (depth > 4) return result;

        MonsterState? target = fromState is MoveState ms ? ms.FollowUpState : fromState;
        if (target == null) return result;

        ResolveStateCandidates(enemy, state, sm, monsterType, target, history, depth + 1, probScale: 100f,
            ruleKo: null, ruleEn: null, condKo: null, condEn: null, result);
        return result;
    }

    private static void ResolveStateCandidates(
        Creature enemy, ICombatState state, MonsterMoveStateMachine sm, string monsterType,
        MonsterState target, MoveHistory history, int depth, float probScale,
        string? ruleKo, string? ruleEn, string? condKo, string? condEn,
        List<EnemyMoveSummary> output) {
        if (depth > 6 || output.Count >= 8) return;

        if (target is MoveState move) {
            int? prob = condEn == null ? Math.Clamp((int)MathF.Round(probScale), 1, 100) : null;
            output.Add(BuildMoveSummary(enemy, state, move, prob, ruleKo, ruleEn, condKo, condEn));
            return;
        }

        if (target is RandomBranchState randomBranch) {
            var eligible = new List<(string StateId, float Weight, MoveRepeatType Repeat, int MaxTimes, int Cooldown)>();
            foreach (var branch in randomBranch.States) {
                float weight = Math.Max(0f, branch.GetWeight());
                if (weight <= 0f) continue;
                if (!IsBranchEligible(branch.stateId, branch.repeatType, branch.maxTimes, branch.cooldown, history))
                    continue;
                eligible.Add((branch.stateId, weight, branch.repeatType, branch.maxTimes, branch.cooldown));
            }
            // Fallback: if all filtered out (e.g. unexpected history desync), include all positive-weight branches.
            if (eligible.Count == 0) {
                foreach (var branch in randomBranch.States) {
                    float weight = Math.Max(0f, branch.GetWeight());
                    if (weight > 0f) eligible.Add((branch.stateId, weight, branch.repeatType, branch.maxTimes, branch.cooldown));
                }
            }
            float sum = eligible.Sum(b => b.Weight);
            if (sum <= 0f) return;

            foreach (var b in eligible.OrderByDescending(x => x.Weight)) {
                if (!TryFindState(sm, b.StateId, out var child) || child == null) continue;
                var (rk, re) = FormatRepeatRule(b.Repeat, b.MaxTimes, b.Cooldown);
                float nextProb = probScale * (b.Weight / sum);
                ResolveStateCandidates(enemy, state, sm, monsterType, child, history, depth + 1, nextProb,
                    rk ?? ruleKo, re ?? ruleEn, condKo, condEn, output);
            }
            return;
        }

        if (target is ConditionalBranchState condBranch) {
            if (condBranch.Id == "INIT_MOVE") {
                var evaluatedId = EvaluateConditionalState(condBranch);
                if (evaluatedId != null && TryFindState(sm, evaluatedId, out var evalState) && evalState != null) {
                    ResolveStateCandidates(enemy, state, sm, monsterType, evalState, history, depth + 1, probScale,
                        ruleKo, ruleEn, condKo, condEn, output);
                    return;
                }
            }
            var childIds = GetConditionalStateIds(condBranch);
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var cid in childIds) {
                if (!seen.Add(cid) || !TryFindState(sm, cid, out var child) || child == null) continue;
                var (ck, ce) = ResolveConditionLabel(monsterType, condBranch.Id, cid);
                ResolveStateCandidates(enemy, state, sm, monsterType, child, history, depth + 1, probScale,
                    ruleKo, ruleEn, ck, ce, output);
            }
        }
    }

    private static bool IsBranchEligible(string stateId, MoveRepeatType repeatType, int maxTimes, int cooldown, MoveHistory history) {
        if (history.Moves.Count == 0 || history.Gap) return true;
        if (repeatType == MoveRepeatType.UseOnlyOnce && history.Moves.Contains(stateId))
            return false;

        if (cooldown > 0) {
            int checkStart = Math.Max(0, history.Moves.Count - cooldown);
            for (int i = checkStart; i < history.Moves.Count; i++) {
                if (history.Moves[i] == stateId) return false;
            }
        }

        int maxRepeat = repeatType switch {
            MoveRepeatType.CannotRepeat => 1,
            MoveRepeatType.CanRepeatXTimes => maxTimes,
            MoveRepeatType.UseOnlyOnce => 1,
            _ => 0,
        };
        if (maxRepeat > 0) {
            int trailing = 0;
            for (int i = history.Moves.Count - 1; i >= 0 && history.Moves[i] == stateId; i--) trailing++;
            if (trailing >= maxRepeat) return false;
        }
        return true;
    }

    private static EnemyMoveSummary BuildMoveSummary(
        Creature enemy, ICombatState state, MoveState move,
        int? prob, string? ruleKo, string? ruleEn, string? condKo, string? condEn) {
        var kinds = new List<string>();
        int? totalDmg = null;
        int hits = 1;
        int totalHits = 0;
        int attackCount = 0;
        int multiAttackSum = 0;

        foreach (var intent in move.Intents) {
            kinds.Add(intent.IntentType.ToString());
            if (intent is AttackIntent atk) {
                int single = GetAttackDamage(atk, enemy, state);
                int r = Math.Max(1, atk.Repeats);
                attackCount++;
                totalHits += r;
                if (attackCount == 1) {
                    totalDmg = single;
                    hits = r;
                    multiAttackSum = single * r;
                } else {
                    multiAttackSum += single * r;
                    totalDmg = multiAttackSum;
                    hits = 1;
                }
            }
        }

        string kind = kinds.Count > 0 ? string.Join(" + ", kinds) : "Unknown";
        var intents = BuildIntentGlyphs(enemy, state, move, isLiveCurrent: false);
        var effects = ResolveMoveEffects(move, state);
        var details = FormatEffectDetails(effects);
        return new EnemyMoveSummary(
            StateId: move.Id,
            Kind: kind,
            Damage: totalDmg,
            Hits: hits,
            Prob: prob,
            RuleKo: ruleKo,
            RuleEn: ruleEn,
            ConditionKo: condKo,
            ConditionEn: condEn,
            Details: details,
            TotalHits: Math.Max(1, totalHits),
            Intents: intents,
            Effects: effects
        );
    }

    private static EnemyIntentGlyph[] BuildIntentGlyphs(Creature enemy, ICombatState state, MoveState move, bool isLiveCurrent) {
        var list = new List<EnemyIntentGlyph>(move.Intents.Count);
        foreach (var intent in move.Intents) {
            if (intent is AttackIntent atk) {
                int dmg = GetAttackDamage(atk, enemy, state);
                int hits = Math.Max(1, atk.Repeats);
                int total = dmg * hits;
                var icon = isLiveCurrent
                    ? HudIcons.IntentFromLive(atk, state.PlayerCreatures, enemy, total)
                    : HudIcons.Intent(IntentType.Attack, total);
                list.Add(new EnemyIntentGlyph(IntentType.Attack, icon, dmg, hits, null));
            } else {
                int? cardCount = intent is StatusIntent si && si.CardCount > 0 ? si.CardCount : null;
                var icon = isLiveCurrent
                    ? HudIcons.IntentFromLive(intent, state.PlayerCreatures, enemy)
                    : HudIcons.Intent(intent.IntentType);
                list.Add(new EnemyIntentGlyph(intent.IntentType, icon, null, 1, cardCount));
            }
        }
        return list.ToArray();
    }

    private static EnemyCycleSummary? DetectCycle(Creature enemy, ICombatState state, MonsterMoveStateMachine sm, MoveState currentMove) {
        // Walk pure FollowUpState links (resolving INIT_MOVE) to detect clean deterministic cycles (length 1..6).
        var ordered = new List<MoveState>();
        var indexById = new Dictionary<string, int>(StringComparer.Ordinal);
        MonsterState? cursor = currentMove;
        for (int step = 0; step < 8 && cursor != null; step++) {
            if (cursor is ConditionalBranchState cb && cb.Id == "INIT_MOVE") {
                var evalId = EvaluateConditionalState(cb);
                if (evalId == null || !TryFindState(sm, evalId, out cursor)) return null;
                continue;
            }
            if (cursor is not MoveState ms) return null;
            if (indexById.TryGetValue(ms.Id, out int loopStart)) {
                if (loopStart == 0 && ordered.Count >= 1 && ordered.Count <= 6) {
                    var tokens = ordered.Select(m => FormatCompactToken(enemy, state, m)).ToArray();
                    var ids = ordered.Select(m => m.Id).ToArray();
                    var detailed = ordered.Select(m => {
                        var (mk, me) = FormatMoveShortPair(enemy, state, m);
                        return new EnemyCycleStep(m.Id, BuildIntentGlyphs(enemy, state, m, isLiveCurrent: false), mk, me);
                    }).ToArray();
                    return new EnemyCycleSummary(true, 0, tokens, ids, detailed);
                }
                return null;
            }
            indexById[ms.Id] = ordered.Count;
            ordered.Add(ms);
            cursor = ms.FollowUpState;
        }
        return null;
    }

    private static (string[] Ko, string[] En) BuildExpandedSummary(
        Creature enemy, ICombatState state, MonsterMoveStateMachine sm, string monsterType, string currentStateId) {
        var ko = new List<string>();
        var en = new List<string>();
        var visited = new HashSet<string>(StringComparer.Ordinal);

        void Visit(MonsterState? node, int depth, string prefixKo, string prefixEn) {
            if (node == null || depth > 5 || ko.Count >= 10) return;
            if (!visited.Add(node.Id)) return;

            if (node is MoveState ms) {
                var (mk, me) = FormatMoveShortPair(enemy, state, ms);
                string mark = ms.Id == currentStateId ? "▸ " : "• ";
                string nextHintKo = ms.FollowUpState is MoveState f1 && visited.Contains(f1.Id) ? " ↻" : "";
                string nextHintEn = nextHintKo;
                ko.Add($"{mark}{prefixKo}{mk}{nextHintKo}");
                en.Add($"{mark}{prefixEn}{me}{nextHintEn}");
                if (ms.FollowUpState != null) Visit(ms.FollowUpState, depth + 1, "", "");
                return;
            }

            if (node is RandomBranchState rb) {
                float sum = rb.States.Sum(s => Math.Max(0f, s.GetWeight()));
                if (sum <= 0f) return;
                ko.Add("• 무작위 분기:");
                en.Add("• Random branch:");
                foreach (var b in rb.States.OrderByDescending(s => s.GetWeight())) {
                    if (b.GetWeight() <= 0f || !TryFindState(sm, b.stateId, out var child) || child == null) continue;
                    int pct = Math.Clamp((int)MathF.Round(b.GetWeight() / sum * 100f), 1, 100);
                    var (rk, re) = FormatRepeatRule(b.repeatType, b.maxTimes, b.cooldown);
                    string rSuffixKo = rk != null ? $", {rk}" : "";
                    string rSuffixEn = re != null ? $", {re}" : "";
                    if (child is MoveState cms) {
                        var (mk, me) = FormatMoveShortPair(enemy, state, cms);
                        string mark = cms.Id == currentStateId ? "  ▸ " : "  - ";
                        ko.Add($"{mark}{pct}%{rSuffixKo}: {mk}");
                        en.Add($"{mark}{pct}%{rSuffixEn}: {me}");
                        visited.Add(cms.Id);
                    } else {
                        Visit(child, depth + 1, $"{pct}%: ", $"{pct}%: ");
                    }
                }
                return;
            }

            if (node is ConditionalBranchState cb) {
                if (cb.Id == "INIT_MOVE") {
                    var evalId = EvaluateConditionalState(cb);
                    if (evalId != null && TryFindState(sm, evalId, out var evalState)) {
                        Visit(evalState, depth, prefixKo, prefixEn);
                        return;
                    }
                }
                ko.Add("• 조건 분기:");
                en.Add("• Conditional branch:");
                foreach (var cid in GetConditionalStateIds(cb).Distinct()) {
                    if (!TryFindState(sm, cid, out var child) || child == null) continue;
                    var (ck, ce) = ResolveConditionLabel(monsterType, cb.Id, cid);
                    if (child is MoveState cms) {
                        var (mk, me) = FormatMoveShortPair(enemy, state, cms);
                        string mark = cms.Id == currentStateId ? "  ▸ " : "  - ";
                        ko.Add($"{mark}{ck}: {mk}");
                        en.Add($"{mark}{ce}: {me}");
                        visited.Add(cms.Id);
                    } else {
                        Visit(child, depth + 1, $"{ck}: ", $"{ce}: ");
                    }
                }
            }
        }

        var initial = InitialStateField?.GetValue(sm) as MonsterState;
        Visit(initial, 0, "", "");

        // Surface disconnected special phase states (e.g. STUN_MOVE / RESPAWN_MOVE) if present.
        foreach (var kv in sm.States) {
            if (ko.Count >= 10) break;
            if (kv.Key is "STUN_MOVE" or "RESPAWN_MOVE" && !visited.Contains(kv.Key)) {
                ko.Add("• 특수 페이즈:");
                en.Add("• Special phase:");
                Visit(kv.Value, 0, "", "");
            }
        }
        return (ko.ToArray(), en.ToArray());
    }

    private static (string Ko, string En) FormatMoveShortPair(Creature enemy, ICombatState state, MoveState move) {
        var koParts = new List<string>();
        var enParts = new List<string>();
        foreach (var intent in move.Intents) {
            if (intent is AttackIntent atk) {
                int dmg = GetAttackDamage(atk, enemy, state);
                string txt = atk.Repeats > 1 ? $"{dmg}×{atk.Repeats}" : $"{dmg}";
                koParts.Add("공격 " + txt);
                enParts.Add("Atk " + txt);
            } else {
                var (k, e) = IntentLabel(intent.IntentType, intent is StatusIntent si ? si.CardCount : (int?)null);
                koParts.Add(k);
                enParts.Add(e);
            }
        }
        var details = FormatEffectDetails(ResolveMoveEffects(move, state));
        string detailSuffix = details.Length > 0 ? $" ({string.Join(", ", details)})" : "";
        string ko = (koParts.Count > 0 ? string.Join(" + ", koParts) : "?") + detailSuffix;
        string en = (enParts.Count > 0 ? string.Join(" + ", enParts) : "?") + detailSuffix;
        return (ko, en);
    }

    private static string FormatCompactToken(Creature enemy, ICombatState state, MoveState move) {
        var parts = new List<string>();
        foreach (var intent in move.Intents) {
            if (intent is AttackIntent atk) {
                int dmg = GetAttackDamage(atk, enemy, state);
                parts.Add(atk.Repeats > 1 ? $"{dmg}×{atk.Repeats}" : $"{dmg}");
            } else {
                parts.Add(intent.IntentType switch {
                    IntentType.Defend => "Def",
                    IntentType.Buff => "Buff",
                    IntentType.Debuff => "Debuff",
                    IntentType.DebuffStrong => "Debuff!",
                    IntentType.CardDebuff => "CardDebuff",
                    IntentType.StatusCard => "Status",
                    IntentType.Heal => "Heal",
                    IntentType.Summon => "Summon",
                    IntentType.Sleep => "Sleep",
                    IntentType.Stun => "Stun",
                    IntentType.Escape => "Escape",
                    IntentType.DeathBlow => "Fatal",
                    _ => "?"
                });
            }
        }
        return parts.Count > 0 ? string.Join("+", parts) : "?";
    }

    internal static (string Ko, string En) IntentLabel(IntentType type, int? count = null) => type switch {
        IntentType.Attack => ("공격", "Attack"),
        IntentType.Defend => ("방어", "Defend"),
        IntentType.Buff => ("강화", "Buff"),
        IntentType.Debuff => ("약화", "Debuff"),
        IntentType.DebuffStrong => ("강한 약화", "Strong Debuff"),
        IntentType.CardDebuff => ("카드 약화", "Card Debuff"),
        IntentType.StatusCard => count > 0 ? ($"상태이상 ×{count}", $"Status ×{count}") : ("상태이상", "Status"),
        IntentType.Heal => ("회복", "Heal"),
        IntentType.Summon => ("소환", "Summon"),
        IntentType.Sleep => ("수면", "Sleep"),
        IntentType.Stun => ("기절", "Stun"),
        IntentType.Escape => ("도주", "Escape"),
        IntentType.DeathBlow => ("즉사기", "Death Blow"),
        _ => ("미상", "Unknown")
    };

    private static (string? Ko, string? En) FormatRepeatRule(MoveRepeatType repeat, int maxTimes, int cooldown) {
        if (cooldown > 0) return ($"쿨{cooldown}", $"CD{cooldown}");
        return repeat switch {
            MoveRepeatType.UseOnlyOnce => ("1회", "1x"),
            MoveRepeatType.CannotRepeat => ("≤1", "≤1"),
            MoveRepeatType.CanRepeatXTimes when maxTimes > 0 => ($"≤{maxTimes}", $"≤{maxTimes}"),
            _ => (null, null)
        };
    }

    private static (string Ko, string En) ResolveConditionLabel(string monsterType, string branchId, string childId) {
        if (ConditionLabels.TryGetValue($"{monsterType}|{branchId}|{childId}", out var label))
            return label;
        return ("조건 분기", "Conditional");
    }

    private static int GetAttackDamage(AttackIntent atk, Creature enemy, ICombatState state) {
        try {
            return Math.Max(0, atk.GetSingleDamage(state.PlayerCreatures, enemy));
        } catch (Exception) {
            try { return Math.Max(0, (int)(atk.DamageCalc?.Invoke() ?? 0)); }
            catch (Exception) { return 0; }
        }
    }

    private static bool TryFindState(MonsterMoveStateMachine sm, string id, out MonsterState? found) {
        if (sm.States.TryGetValue(id, out found)) return true;
        found = sm.States.Values.FirstOrDefault(s => s.Id == id);
        return found != null;
    }

    private static List<string> GetConditionalStateIds(ConditionalBranchState branch) {
        var result = new List<string>();
        try {
            if (ConditionalStatesProp?.GetValue(branch) is IList list) {
                foreach (var item in list) {
                    var id = item?.GetType().GetField("id", BindingFlags.Public | BindingFlags.Instance)?.GetValue(item) as string;
                    if (!string.IsNullOrEmpty(id)) result.Add(id);
                }
            }
        } catch (Exception) { }
        return result;
    }

    private static string? EvaluateConditionalState(ConditionalBranchState branch) {
        try {
            if (ConditionalStatesProp?.GetValue(branch) is IList list) {
                foreach (var item in list) {
                    var eval = item?.GetType().GetMethod("Evaluate", BindingFlags.Public | BindingFlags.Instance)?.Invoke(item, null);
                    if (eval is float f && f > 0f)
                        return item?.GetType().GetField("id", BindingFlags.Public | BindingFlags.Instance)?.GetValue(item) as string;
                }
            }
        } catch (Exception) { }
        return null;
    }

    // -----------------------------------------------------------------------
    // Extended IL scanner for PowerCmd.Apply, CardPileCmd, CreatureCmd.GainBlock/Heal/Add
    // -----------------------------------------------------------------------

    private static string[] FormatEffectDetails(EnemyMoveEffect[] effects) {
        if (effects.Length == 0) return Array.Empty<string>();
        var list = new List<string>(effects.Length);
        foreach (var e in effects) {
            if (e.Kind == "card")
                list.Add(e.Amount > 1 ? $"{e.NameKo}×{e.Amount}" : e.NameKo);
            else if (e.Amount is int amt && amt != 0)
                list.Add($"{e.NameKo} {amt}");
            else
                list.Add(e.NameKo);
        }
        return list.Distinct().Take(6).ToArray();
    }

    private static EnemyMoveEffect[] ResolveMoveEffects(MoveState move, ICombatState state) {
        bool interesting = move.Intents.Any(i => i.IntentType is
            IntentType.Buff or IntentType.Debuff or IntentType.DebuffStrong or IntentType.CardDebuff
            or IntentType.StatusCard or IntentType.Defend or IntentType.Heal or IntentType.Summon);
        if (!interesting) return Array.Empty<EnemyMoveEffect>();
        try {
            var raw = IlDetailCache.GetValue(move, ScanMoveIl);
            if (raw.Count == 0) return Array.Empty<EnemyMoveEffect>();
            var effects = new List<EnemyMoveEffect>(raw.Count);
            var seen = new HashSet<string>(StringComparer.Ordinal);
            int? statusCount = move.Intents.OfType<StatusIntent>().FirstOrDefault()?.CardCount;
            bool isMulti = state.Players.Count > 1;
            foreach (var item in raw) {
                switch (item.Kind) {
                    case RawDetailKind.Power when item.ModelType != null: {
                        var power = ModelDb.GetByIdOrNull<PowerModel>(ModelDb.GetId(item.ModelType));
                        string id = power?.Id.Entry ?? item.ModelType.Name;
                        string name = RunReader.Text(() => power?.Title?.GetFormattedText() ?? "", item.ModelType.Name);
                        if (string.IsNullOrEmpty(name)) name = item.ModelType.Name;
                        Texture2D? icon = null;
                        try { icon = power?.Icon; } catch (Exception) { }
                        var pType = PowerType.None;
                        try { pType = power?.Type ?? PowerType.None; } catch (Exception) { }
                        string kind = pType == PowerType.Debuff ? "debuff" : "buff";
                        int? amt = item.Amount;
                        var (tKo, tEn) = ResolveTargetLabels(item.Target, kind == "debuff", isMulti);
                        string rich = power != null ? RunReader.PowerRawDescription(power, amt) : "";
                        string plain = HudStyle.GameText(rich);
                        string dedupe = $"P:{id}:{amt}:{tEn}";
                        if (seen.Add(dedupe))
                            effects.Add(new EnemyMoveEffect(kind, id, icon, name, name, amt, tKo, tEn, rich, plain));
                        break;
                    }
                    case RawDetailKind.Card when item.ModelType != null: {
                        var card = ModelDb.GetByIdOrNull<CardModel>(ModelDb.GetId(item.ModelType));
                        string id = card?.Id.Entry ?? item.ModelType.Name;
                        string name = !string.IsNullOrEmpty(card?.Title) ? card.Title : item.ModelType.Name;
                        Texture2D? icon = null;
                        try { icon = card?.Portrait; } catch (Exception) { }
                        icon ??= HudIcons.CardIcon;
                        int? cnt = item.Amount ?? statusCount;
                        string pileKo = item.DestPile switch {
                            PileType.Draw => "뽑을 더미",
                            PileType.Hand => "손패",
                            PileType.Deck => "덱",
                            _ => "버린 더미"
                        };
                        string pileEn = item.DestPile switch {
                            PileType.Draw => "Draw",
                            PileType.Hand => "Hand",
                            PileType.Deck => "Deck",
                            _ => "Discard"
                        };
                        string rich = card != null ? RunReader.Text(() => card.GetDescriptionForPile(PileType.Discard, null), "") : "";
                        string plain = HudStyle.GameText(rich);
                        string dedupe = $"C:{id}:{cnt}:{pileEn}";
                        if (seen.Add(dedupe))
                            effects.Add(new EnemyMoveEffect("card", id, icon, name, name, cnt, pileKo, pileEn, rich, plain));
                        break;
                    }
                    case RawDetailKind.Block: {
                        int? amt = item.Amount;
                        var (tKo, tEn) = ResolveTargetLabels(item.Target, false, isMulti);
                        string desc = amt is int b && b > 0
                            ? $"[blue]{b}[/blue] 방어도를 얻습니다."
                            : "방어도를 얻습니다.";
                        string dedupe = $"B:{amt}:{tEn}";
                        if (seen.Add(dedupe))
                            effects.Add(new EnemyMoveEffect("block", "BLOCK", HudIcons.Block, "방어도", "Block", amt, tKo, tEn, desc, HudStyle.GameText(desc)));
                        break;
                    }
                    case RawDetailKind.Heal: {
                        int? amt = item.Amount;
                        var (tKo, tEn) = ResolveTargetLabels(item.Target, false, isMulti);
                        string desc = amt is int h && h > 0
                            ? $"체력을 [green]{h}[/green] 회복합니다."
                            : "체력을 회복합니다.";
                        string dedupe = $"H:{amt}:{tEn}";
                        if (seen.Add(dedupe))
                            effects.Add(new EnemyMoveEffect("heal", "HEAL", HudIcons.Intent(IntentType.Heal), "체력 회복", "Heal", amt, tKo, tEn, desc, HudStyle.GameText(desc)));
                        break;
                    }
                    case RawDetailKind.Summon when item.ModelType != null: {
                        var mModel = ModelDb.GetByIdOrNull<MonsterModel>(ModelDb.GetId(item.ModelType));
                        string id = mModel?.Id.Entry ?? item.ModelType.Name;
                        string name = RunReader.Text(() => mModel?.Title?.GetFormattedText() ?? "", item.ModelType.Name);
                        if (string.IsNullOrEmpty(name)) name = item.ModelType.Name;
                        string desc = $"[gold]{name}[/gold] 소환";
                        string dedupe = $"S:{id}";
                        if (seen.Add(dedupe))
                            effects.Add(new EnemyMoveEffect("summon", id, HudIcons.Intent(IntentType.Summon), name, name, item.Amount, "소환", "Summon", desc, HudStyle.GameText(desc)));
                        break;
                    }
                }
            }
            return effects.ToArray();
        } catch (Exception) {
            return Array.Empty<EnemyMoveEffect>();
        }
    }

    private static (string Ko, string En) ResolveTargetLabels(RawTargetHint hint, bool isDebuff, bool isMultiplayer) => hint switch {
        RawTargetHint.Self => ("자신", "Self"),
        RawTargetHint.AllEnemies => ("적 전체", "All enemies"),
        RawTargetHint.AllPlayers => isMultiplayer ? ("아군 전원", "All players") : ("플레이어", "Player"),
        RawTargetHint.Player => isMultiplayer ? ("아군 대상", "Player") : ("플레이어", "Player"),
        _ => isDebuff
            ? (isMultiplayer ? ("아군 전원", "Players") : ("플레이어", "Player"))
            : ("자신", "Self")
    };

    private static List<RawMoveDetail> ScanMoveIl(MoveState move) {
        var result = new List<RawMoveDetail>();
        try {
            if (OnPerformField?.GetValue(move) is not Delegate del) return result;
            ScanMethodIl(del.Method, del.Target, result, new HashSet<MethodInfo>());
        } catch (Exception) { }
        return result;
    }

    private static void ScanMethodIl(MethodInfo method, object? target, List<RawMoveDetail> dest, HashSet<MethodInfo> visited) {
        if (!visited.Add(method)) return;
        var asyncType = method.GetCustomAttribute<AsyncStateMachineAttribute>()?.StateMachineType;
        if (asyncType != null) {
            var moveNext = asyncType.GetMethod("MoveNext", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
            if (moveNext != null && moveNext != method) {
                ScanMethodIl(moveNext, target, dest, visited);
                return;
            }
        }

        var instrs = ReadIl(method);
        var powerCandidates = new List<(Type Type, bool Used)>();
        for (int i = 0; i < instrs.Count; i++) {
            if (instrs[i].Operand is not MethodInfo called) continue;
            var owner = called.DeclaringType?.FullName;
            if (owner == "MegaCrit.Sts2.Core.Models.ModelDb" && called.Name == "Power" && called.IsGenericMethod) {
                var args = called.GetGenericArguments();
                if (args.Length > 0) powerCandidates.Add((args[0], false));
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.PowerCmd" && called.Name == "Apply") {
                Type? powerType = null;
                if (called.IsGenericMethod) {
                    var args = called.GetGenericArguments();
                    if (args.Length > 0) powerType = args[0];
                } else {
                    for (int c = powerCandidates.Count - 1; c >= 0; c--) {
                        if (powerCandidates[c].Used) continue;
                        powerType = powerCandidates[c].Type;
                        powerCandidates[c] = (powerType, true);
                        break;
                    }
                }
                if (powerType != null) {
                    var pm = ModelDb.GetByIdOrNull<PowerModel>(ModelDb.GetId(powerType));
                    int? amt = pm?.StackType == PowerStackType.Counter ? ScanDecimalAmountBefore(instrs, i, target) : null;
                    var hint = InferTargetHintBefore(instrs, i);
                    dest.Add(new RawMoveDetail(RawDetailKind.Power, powerType, amt, hint));
                }
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.CardPileCmd"
                && called.Name is "AddToCombatAndPreview" or "AddGeneratedCardToCombat" or "AddGeneratedCardsToCombat" or "AddCurseToDeck" or "AddCursesToDeck"
                && called.IsGenericMethod) {
                var args = called.GetGenericArguments();
                if (args.Length > 0) {
                    var pile = called.Name.Contains("Deck", StringComparison.Ordinal) ? PileType.Deck : InferPileTypeBefore(instrs, i);
                    int? cnt = ScanSimpleCountBefore(instrs, i, target);
                    dest.Add(new RawMoveDetail(RawDetailKind.Card, args[0], cnt, RawTargetHint.AllPlayers, pile));
                }
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.CreatureCmd") {
                if (called.Name == "GainBlock") {
                    int? amt = ScanDecimalAmountBefore(instrs, i, target);
                    var hint = InferTargetHintBefore(instrs, i);
                    dest.Add(new RawMoveDetail(RawDetailKind.Block, null, amt, hint == RawTargetHint.Auto ? RawTargetHint.Self : hint));
                } else if (called.Name == "Heal") {
                    int? amt = ScanDecimalAmountBefore(instrs, i, target);
                    var hint = InferTargetHintBefore(instrs, i);
                    dest.Add(new RawMoveDetail(RawDetailKind.Heal, null, amt, hint == RawTargetHint.Auto ? RawTargetHint.Self : hint));
                } else if (called.Name == "Add" && called.IsGenericMethod) {
                    var args = called.GetGenericArguments();
                    if (args.Length > 0) dest.Add(new RawMoveDetail(RawDetailKind.Summon, args[0], null, RawTargetHint.Self));
                }
            }
        }
    }

    private static RawTargetHint InferTargetHintBefore(List<IlInstr> instrs, int callIdx) {
        int start = Math.Max(0, callIdx - 28);
        bool sawCreature = false;
        bool sawPlayers = false;
        bool sawAllEnemies = false;
        for (int i = callIdx - 1; i >= start; i--) {
            if (instrs[i].Operand is MethodInfo mi) {
                string n = mi.Name;
                if (n.Contains("HittableEnemies", StringComparison.Ordinal) || n.Contains("Enemies", StringComparison.Ordinal) || n.Contains("Teammates", StringComparison.Ordinal))
                    sawAllEnemies = true;
                else if (n.Contains("PlayerCreatures", StringComparison.Ordinal) || n.Contains("Players", StringComparison.Ordinal))
                    sawPlayers = true;
                else if (n == "get_Creature")
                    sawCreature = true;
            } else if (instrs[i].Operand is FieldInfo fi) {
                string fn = fi.Name;
                if (fn.Contains("targets", StringComparison.OrdinalIgnoreCase))
                    sawPlayers = true;
            }
        }
        if (sawAllEnemies) return RawTargetHint.AllEnemies;
        if (sawPlayers) return RawTargetHint.AllPlayers;
        if (sawCreature) return RawTargetHint.Self;
        return RawTargetHint.Auto;
    }

    private static PileType InferPileTypeBefore(List<IlInstr> instrs, int callIdx) {
        int start = Math.Max(0, callIdx - 16);
        for (int i = callIdx - 1; i >= start; i--) {
            if (TryGetConstInt(instrs[i], out int val) && val is >= 1 and <= 5) {
                var pt = (PileType)val;
                if (pt is PileType.Draw or PileType.Hand or PileType.Discard or PileType.Deck)
                    return pt;
            }
        }
        return PileType.Discard;
    }

    private static int? ScanSimpleCountBefore(List<IlInstr> instrs, int callIdx, object? target) {
        int start = Math.Max(0, callIdx - 12);
        for (int i = callIdx - 1; i >= start; i--) {
            if (TryEvalSimpleInt(instrs, i, target, out int v) && v is >= 1 and <= 10)
                return v;
        }
        return null;
    }

    private static int? ScanDecimalAmountBefore(List<IlInstr> instrs, int callIdx, object? target) {
        int start = Math.Max(0, callIdx - 32);
        for (int i = callIdx - 1; i >= start; i--) {
            if (instrs[i].Operand is FieldInfo df && df.DeclaringType == typeof(decimal) && df.IsStatic) {
                try {
                    if (df.GetValue(null) is decimal d && d == decimal.Truncate(d) && d is >= int.MinValue and <= int.MaxValue)
                        return (int)d;
                } catch (Exception) { }
            }
            if (instrs[i].Operand is MethodBase mb && mb.DeclaringType == typeof(decimal)
                && mb.GetParameters().Length == 1 && mb.GetParameters()[0].ParameterType == typeof(int)
                && (instrs[i].OpCode == OpCodes.Newobj || mb.Name == "op_Implicit")) {
                if (i - 1 >= 0 && TryEvalSimpleInt(instrs, i - 1, target, out int val))
                    return val;
            }
        }
        return null;
    }

    private static bool TryEvalSimpleInt(List<IlInstr> instrs, int idx, object? target, out int value) {
        var ins = instrs[idx];
        if (TryGetConstInt(ins, out value)) return true;
        if (ins.Operand is MethodInfo mi && (ins.OpCode == OpCodes.Call || ins.OpCode == OpCodes.Callvirt)
            && mi.IsSpecialName && mi.Name.StartsWith("get_", StringComparison.Ordinal) && mi.GetParameters().Length == 0) {
            object? inst = mi.IsStatic ? null : (target != null && mi.DeclaringType?.IsInstanceOfType(target) == true ? target : null);
            if (!mi.IsStatic && inst == null) { value = 0; return false; }
            try { return ToInt(mi.Invoke(inst, null), out value); } catch (Exception) { value = 0; return false; }
        }
        if (ins.Operand is FieldInfo fi) {
            object? inst = fi.IsStatic ? null : (target != null && fi.DeclaringType?.IsInstanceOfType(target) == true ? target : null);
            if (!fi.IsStatic && inst == null) { value = 0; return false; }
            try { return ToInt(fi.GetValue(inst), out value); } catch (Exception) { value = 0; return false; }
        }
        value = 0;
        return false;
    }

    private static bool ToInt(object? v, out int result) {
        switch (v) {
            case int i: result = i; return true;
            case decimal d when d == decimal.Truncate(d) && d is >= int.MinValue and <= int.MaxValue: result = (int)d; return true;
            default: result = 0; return false;
        }
    }

    private static bool TryGetConstInt(IlInstr ins, out int value) {
        if (ins.OpCode == OpCodes.Ldc_I4_M1) { value = -1; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_0) { value = 0; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_1) { value = 1; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_2) { value = 2; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_3) { value = 3; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_4) { value = 4; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_5) { value = 5; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_6) { value = 6; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_7) { value = 7; return true; }
        if (ins.OpCode == OpCodes.Ldc_I4_8) { value = 8; return true; }
        if ((ins.OpCode == OpCodes.Ldc_I4 || ins.OpCode == OpCodes.Ldc_I4_S) && ins.Operand is int n) {
            value = n;
            return true;
        }
        value = 0;
        return false;
    }

    internal static List<IlInstr> ReadIl(MethodInfo method) {
        var il = method.GetMethodBody()?.GetILAsByteArray();
        var list = new List<IlInstr>();
        if (il == null) return list;
        var typeArgs = method.DeclaringType?.IsGenericType == true ? method.DeclaringType.GetGenericArguments() : Type.EmptyTypes;
        var methodArgs = method.IsGenericMethod ? method.GetGenericArguments() : Type.EmptyTypes;
        int offset = 0;
        while (offset < il.Length) {
            int start = offset;
            int? branchTarget = null;
            byte b = il[offset++];
            OpCode op;
            if (b == 0xfe) {
                if (offset >= il.Length) break;
                op = MultiByteOpCodes[il[offset++]];
            } else {
                op = SingleByteOpCodes[b];
            }
            object? operand = null;
            try {
                switch (op.OperandType) {
                    case OperandType.InlineNone: break;
                    case OperandType.ShortInlineBrTarget:
                        branchTarget = offset + 1 + (sbyte)il[offset];
                        offset += 1;
                        break;
                    case OperandType.ShortInlineVar: operand = (int)il[offset++]; break;
                    case OperandType.ShortInlineI: operand = (int)(sbyte)il[offset++]; break;
                    case OperandType.InlineVar: operand = (int)BitConverter.ToUInt16(il, offset); offset += 2; break;
                    case OperandType.InlineBrTarget:
                        branchTarget = offset + 4 + BitConverter.ToInt32(il, offset);
                        offset += 4;
                        break;
                    case OperandType.ShortInlineR: offset += 4; break;
                    case OperandType.InlineI: operand = BitConverter.ToInt32(il, offset); offset += 4; break;
                    case OperandType.InlineI8:
                    case OperandType.InlineR: offset += 8; break;
                    case OperandType.InlineSwitch:
                        int count = BitConverter.ToInt32(il, offset);
                        offset += 4 + count * 4;
                        break;
                    case OperandType.InlineString: offset += 4; break;
                    case OperandType.InlineSig: offset += 4; break;
                    case OperandType.InlineMethod:
                        operand = method.Module.ResolveMethod(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineField:
                        operand = method.Module.ResolveField(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineType:
                        operand = method.Module.ResolveType(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineTok:
                        operand = method.Module.ResolveMember(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                }
            } catch (Exception) { break; }
            list.Add(new IlInstr(op, operand, start, branchTarget));
        }
        return list;
    }

    // -----------------------------------------------------------------------
    // Compact tooltip text formatter for InfoHoverTooltip (zero-hook hover)
    // -----------------------------------------------------------------------

    public static string FormatTooltipBody(EnemyPatternSnapshot snap, bool ko, bool expanded) {
        var lines = new List<string>();
        string L(string k, string e) => ko ? k : e;

        // 1. Next turn 1-step lookahead (always shown first)
        if (snap.Next.Length == 0) {
            lines.Add(L("다음 턴: 패턴 정보 없음", "Next turn: No transition data"));
        } else if (snap.Next.Length == 1 && snap.Next[0].ConditionEn == null) {
            var m = snap.Next[0];
            lines.Add(L("다음 턴 (확정): ", "Next turn (100%): ") + FormatMoveEntry(m, ko));
        } else {
            lines.Add(snap.HistoryGap
                ? L("다음 턴 후보 (기록 불완전, 확률 미표시):", "Next turn candidates (incomplete history, no odds):")
                : L("다음 턴 예상:", "Next turn:"));
            foreach (var m in snap.Next.Take(4)) {
                string tag = m.ConditionEn != null
                    ? (ko ? m.ConditionKo! : m.ConditionEn!)
                    : m.Prob is int prob ? $"{prob}%" : L("후보", "maybe");
                string rule = ko ? (m.RuleKo ?? "") : (m.RuleEn ?? "");
                string rulePart = rule.Length > 0 ? $" ({rule})" : "";
                lines.Add($"• {tag}{rulePart} — {FormatMoveEntry(m, ko)}");
            }
        }

        // 2. Compact 1-line deterministic cycle strip (takes almost zero space!)
        if (snap.Cycle is { Steps.Length: > 0 } cyc) {
            var parts = new string[cyc.Steps.Length];
            for (int i = 0; i < cyc.Steps.Length; i++)
                parts[i] = i == cyc.CurrentIndex ? $"[{cyc.Steps[i]}]" : cyc.Steps[i];
            lines.Add("");
            lines.Add(L("패턴 순환: ", "Cycle: ") + string.Join(" → ", parts) + " ↻");
        }

        // 3. Expanded multi-turn / multi-phase view on Alt hold
        var exp = ko ? snap.ExpandedLinesKo : snap.ExpandedLinesEn;
        if (expanded && exp.Length > 0) {
            lines.Add("");
            lines.Add(L("전체 패턴:", "Full pattern:"));
            lines.AddRange(exp);
        } else if (exp.Length > 1 && snap.Cycle == null) {
            lines.Add("");
            lines.Add(L("Alt 길게 누르면 전체 패턴 보기", "Hold Alt for full pattern"));
        }

        return string.Join("\n", lines);
    }

    private static string FormatMoveEntry(EnemyMoveSummary m, bool ko) {
        string head;
        if (m.Damage.HasValue) {
            string dmg = m.Hits > 1 ? $"{(ko ? "공격 " : "Atk ")}{m.Damage.Value}×{m.Hits}" : $"{(ko ? "공격 " : "Atk ")}{m.Damage.Value}";
            // Check if there are additional non-attack intents combined
            var extraKinds = m.Kind.Split(" + ", StringSplitOptions.RemoveEmptyEntries)
                .Where(k => !k.Equals("Attack", StringComparison.OrdinalIgnoreCase))
                .Select(k => Enum.TryParse<IntentType>(k, out var it) ? (ko ? IntentLabel(it).Ko : IntentLabel(it).En) : k)
                .ToArray();
            head = extraKinds.Length > 0 ? $"{dmg} + {string.Join(" + ", extraKinds)}" : dmg;
        } else {
            var kinds = m.Kind.Split(" + ", StringSplitOptions.RemoveEmptyEntries)
                .Select(k => Enum.TryParse<IntentType>(k, out var it) ? (ko ? IntentLabel(it).Ko : IntentLabel(it).En) : k)
                .ToArray();
            head = kinds.Length > 0 ? string.Join(" + ", kinds) : m.Kind;
        }
        return m.Details.Length > 0 ? $"{head} [{string.Join(", ", m.Details)}]" : head;
    }
}
