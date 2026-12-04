using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.CompilerServices;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Hooks;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Localization.DynamicVars;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Models.Powers;
using MegaCrit.Sts2.Core.Models.Relics;
using MegaCrit.Sts2.Core.Runs;
using MegaCrit.Sts2.Core.ValueProps;

namespace SpirepilotBridge;

/// <summary>
/// Exports what the coach's turn simulator needs to replay a card or potion in any order:
/// how its damage is built per enemy (additive part, multiplier, cap) and which powers, energy and
/// self HP loss it causes. Effects come from scanning the OnPlay / OnUse IL for PowerCmd.Apply&lt;T&gt;,
/// PlayerCmd.GainEnergy and CreatureCmd.Damage on the owner, so the simulator follows the game's own
/// code instead of parsing descriptions.
/// </summary>
internal static class CardEffectReader {
    /// <summary>
    /// One PowerCmd.Apply call: who receives it, whether a branch can skip it, whether the amount is negated,
    /// and whether the amount comes from the card's DynamicVars (constants such as `-1m` are not readable).
    /// </summary>
    internal sealed record ScannedApply(Type Power, string To, bool Conditional, bool Negative, bool VarAmount);
    internal sealed record ScannedEffects(ScannedApply[] Applies, bool GainsEnergy, bool EnergyConditional, bool DamagesSelf, bool XHits, bool GainsStars, bool Incomplete);

    private static readonly Dictionary<Type, ScannedEffects> Cache = new();
    private const decimal ProbeDamage = 10000m;

    /// <summary>Adds damageModel / powered / applies / energyGain / selfHpLoss fields to a hand card row.</summary>
    public static void Describe(Fields row, CardModel card, Creature dealer, IEnumerable<Creature> enemies) {
        try {
            if (card.DynamicVars.TryGetValue("Damage", out var v) && v is DamageVar damage) {
                row["powered"] = damage.Props.IsPoweredAttack();
                row["damageModel"] = DamageModel(card.Owner.RunState, card.CombatState, dealer, damage, card, enemies);
            } else {
                foreach (var dv in card.DynamicVars.Values) {
                    if (dv is OstyDamageVar ostyDmg) {
                        var osty = card.Owner?.IsOstyAlive == true ? card.Owner.Osty : null;
                        row["powered"] = ostyDmg.Props.IsPoweredAttack();
                        if (osty != null)
                            row["damageModel"] = DamageModelRaw(card.Owner!.RunState, card.CombatState, osty, _ => ostyDmg.BaseValue, ostyDmg.Props, card, enemies);
                        break;
                    }
                    if (dv is CalculatedDamageVar calcDmg) {
                        var owner = card.Owner;
                        var atkDealer = calcDmg.IsFromOsty ? (owner?.IsOstyAlive == true ? owner.Osty : null) : dealer;
                        row["powered"] = calcDmg.Props.IsPoweredAttack();
                        if (owner != null && atkDealer != null)
                            row["damageModel"] = DamageModelRaw(owner.RunState, card.CombatState, atkDealer, e => calcDmg.Calculate(e), calcDmg.Props, card, enemies);
                        break;
                    }
                }
            }
        } catch (Exception) { }
        row["effectsIncomplete"] = true;
        try {
            var scan = Scan(card.GetType(), "OnPlay");
            AddEffects(row, scan, card.DynamicVars);
            // X-cost attacks whose X is just the hit count: the simulator spends all energy on them.
            if (scan.XHits && card.EnergyCost.CostsX && card.CombatState is { } combat) {
                row["xHits"] = true;
                row["xBonus"] = Hook.ModifyXValue(combat, card, 0);
            }
        } catch (Exception) { }
    }

    /// <summary>Adds applies / energyGain fields for a potion, scanned from its OnUse method.</summary>
    public static void DescribePotion(Fields row, PotionModel potion) {
        row["effectsIncomplete"] = true;
        try {
            AddEffects(row, Scan(potion.GetType(), "OnUse"), potion.DynamicVars);
        } catch (Exception) { }
    }

    private static void AddEffects(Fields row, ScannedEffects effects, DynamicVarSet vars) {
        var applies = new List<Fields>();
        bool incomplete = effects.Incomplete;
        foreach (var apply in effects.Applies) {
            if (!apply.VarAmount || Amount(vars, apply.Power) is not int amount) {
                incomplete = true;
                continue;
            }
            if (amount == 0) continue;
            applies.Add(new Fields {
                ["power"] = ModelDb.GetId(apply.Power).Entry,
                ["amount"] = apply.Negative ? -amount : amount,
                ["to"] = apply.To,
                ["conditional"] = apply.Conditional
            });
        }
        if (applies.Count > 0) row["applies"] = applies;
        if (effects.GainsEnergy) {
            if (!effects.EnergyConditional && vars.TryGetValue("Energy", out var energy))
                row["energyGain"] = (int)energy.BaseValue;
            else incomplete = true;
        }
        if (effects.GainsStars) {
            if (vars.TryGetValue("Stars", out var stars)) row["starGain"] = (int)stars.BaseValue;
            else incomplete = true;
        }
        if (effects.DamagesSelf) {
            if (vars.TryGetValue("HpLoss", out var hpLoss)) row["selfHpLoss"] = (int)hpLoss.BaseValue;
            else incomplete = true;
        }
        row["effectsIncomplete"] = incomplete;
    }

    /// <summary>
    /// Per enemy: [additive, multiplier, cap]. Damage = min(floor((additive + extra Strength) * multiplier * new debuffs), cap).
    /// Each part comes from the same Hook.ModifyDamage the game uses, split by hook type.
    /// </summary>
    public static Fields DamageModel(IRunState runState, ICombatState? combat, Creature dealer, DamageVar damage,
            CardModel? card, IEnumerable<Creature> enemies) =>
        DamageModelRaw(runState, combat, dealer, _ => damage.BaseValue, damage.Props, card, enemies);

    public static Fields DamageModelRaw(IRunState runState, ICombatState? combat, Creature dealer,
            Func<Creature, decimal> baseCalc, ValueProp props, CardModel? card, IEnumerable<Creature> enemies) {
        decimal Run(Creature target, decimal amount, ModifyDamageHookType type) =>
            Hook.ModifyDamage(runState, combat, target, dealer, amount, props, card, null, type, CardPreviewMode.Normal, out _);
        var model = new Fields();
        foreach (var enemy in enemies) {
            decimal additive = Run(enemy, baseCalc(enemy), ModifyDamageHookType.Additive);
            decimal multiplier = Run(enemy, ProbeDamage, ModifyDamageHookType.Multiplicative) / ProbeDamage;
            decimal cap = Run(enemy, decimal.MaxValue / 2, ModifyDamageHookType.Cap);
            model[CombatReader.Key(enemy)] = new object?[] {
                (double)additive, (double)multiplier, cap < decimal.MaxValue / 4 ? (int)cap : null
            };
        }
        return model;
    }

    /// <summary>Damage multipliers for debuffs applied mid-turn, including relics and powers that change them.</summary>
    public static void DebuffMultipliers(Fields run, Player player, IEnumerable<Creature> enemies) {
        try {
            decimal vulnerable = 1.5m, weak = 0.75m;
            var sample = enemies.FirstOrDefault();
            if (player.GetRelic<PaperPhrog>() is { } phrog && sample != null)
                vulnerable = phrog.ModifyVulnerableMultiplier(sample, vulnerable, ValueProp.Move, player.Creature, null);
            if (player.Creature.GetPower<CrueltyPower>() is { } cruelty && sample != null)
                vulnerable = cruelty.ModifyVulnerableMultiplier(sample, vulnerable, ValueProp.Move, player.Creature, null);
            if (player.GetRelic<PaperKrane>() is { } krane && sample != null)
                weak = krane.ModifyWeakMultiplier(player.Creature, weak, ValueProp.Move, sample, null);
            // Vulnerable applied to enemies scales my attacks; Weak applied to enemies scales their attacks on me.
            run["enemyVulnerableMultiplier"] = (double)vulnerable;
            run["enemyWeakMultiplier"] = (double)weak;
        } catch (Exception) { }
    }

    /// <summary>Per-enemy Vulnerable/Weak multipliers when DebilitatePower is present on that enemy.</summary>
    public static void EnemyDebuffMultipliers(Fields enemyRow, Player player, Creature enemy) {
        try {
            if (enemy.GetPower<DebilitatePower>() is not { } debilitate) return;
            decimal vulnerable = 1.5m, weak = 0.75m;
            if (player.GetRelic<PaperPhrog>() is { } phrog)
                vulnerable = phrog.ModifyVulnerableMultiplier(enemy, vulnerable, ValueProp.Move, player.Creature, null);
            if (player.Creature.GetPower<CrueltyPower>() is { } cruelty)
                vulnerable = cruelty.ModifyVulnerableMultiplier(enemy, vulnerable, ValueProp.Move, player.Creature, null);
            vulnerable = debilitate.ModifyVulnerableMultiplier(enemy, vulnerable, ValueProp.Move, player.Creature, null);
            if (player.GetRelic<PaperKrane>() is { } krane)
                weak = krane.ModifyWeakMultiplier(player.Creature, weak, ValueProp.Move, enemy, null);
            weak = debilitate.ModifyWeakMultiplier(player.Creature, weak, ValueProp.Move, enemy, null);
            enemyRow["vulnerableMultiplier"] = (double)vulnerable;
            enemyRow["weakMultiplier"] = (double)weak;
        } catch (Exception) { }
    }

    private static int? Amount(DynamicVarSet vars, Type power) {
        foreach (var name in new[] { power.Name, power.Name.Replace("Power", ""), "Power" }) {
            if (vars.TryGetValue(name, out var v)) return (int)v.BaseValue;
        }
        return null;
    }

    /// <summary>Scan result for a card or potion type (cached; IL never changes while the game runs).</summary>
    internal static ScannedEffects Scan(Type type, string methodName) {
        lock (Cache) {
            if (Cache.TryGetValue(type, out var cached)) return cached;
        }
        var applies = new List<ScannedApply>();
        bool energy = false, energyConditional = false, damagesSelf = false, xHits = false, stars = false, incomplete = false;
        try {
            var method = type.GetMethod(methodName, BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public);
            if (method != null) {
                ScanMethod(method, applies, ref energy, ref energyConditional, ref damagesSelf, ref xHits, ref stars, ref incomplete, new HashSet<MethodInfo>());
            } else incomplete = true;
        } catch (Exception) { incomplete = true; }
        var result = new ScannedEffects(applies.ToArray(), energy, energyConditional, damagesSelf, xHits, stars, incomplete);
        lock (Cache) Cache[type] = result;
        return result;
    }

    private static void ScanMethod(MethodInfo method, List<ScannedApply> applies, ref bool energy,
            ref bool energyConditional, ref bool damagesSelf, ref bool xHits, ref bool stars, ref bool incomplete, HashSet<MethodInfo> visited) {
        if (!visited.Add(method)) return;
        var asyncType = method.GetCustomAttribute<AsyncStateMachineAttribute>()?.StateMachineType;
        if (asyncType?.GetMethod("MoveNext", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic) is { } moveNext
            && moveNext != method) {
            ScanMethod(moveNext, applies, ref energy, ref energyConditional, ref damagesSelf, ref xHits, ref stars, ref incomplete, visited);
            return;
        }
        var instrs = MonsterPatternReader.ReadIl(method);
        if (instrs.Count == 0) incomplete = true;
        var locals = method.GetMethodBody()?.LocalVariables.Select(l => l.LocalType).ToArray() ?? Type.EmptyTypes;
        string TargetOf(int callIdx) => ReceiverOf(instrs, callIdx, locals);
        var varSlots = VarDerivedSlots(instrs);
        // Track pure local/field copies of ResolveEnergyXValue() (e.g. Whirlwind stores X, plays VFX, then passes it to WithHitCount).
        object? pureXSlot = null;
        for (int i = 0; i < instrs.Count; i++) {
            if (instrs[i].Operand is MethodInfo { Name: "ResolveEnergyXValue" } && i + 1 < instrs.Count
                && Slot(instrs[i + 1], load: false) is { } slot) {
                int writes = 0;
                for (int j = 0; j < instrs.Count; j++) {
                    if (Equals(Slot(instrs[j], load: false), slot)) writes++;
                }
                if (writes == 1) pureXSlot = slot;
                break;
            }
        }
        for (int i = 0; i < instrs.Count; i++) {
            if (instrs[i].Operand is not MethodInfo called) continue;
            string owner = called.DeclaringType?.FullName ?? "";
            // `.WithHitCount(ResolveEnergyXValue())` directly or through an unmodified local/field copy.
            if (called.Name == "ResolveEnergyXValue" && i + 1 < instrs.Count
                && instrs[i + 1].Operand is MethodInfo { Name: "WithHitCount" }) {
                xHits = true;
                continue;
            }
            if (called.Name == "WithHitCount" && pureXSlot != null && i > 0
                && Equals(Slot(instrs[i - 1], load: true), pureXSlot)) {
                xHits = true;
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.PlayerCmd" && called.Name == "GainEnergy") {
                energy = true;
                energyConditional |= IsConditional(instrs, i) || !ReadsVars(instrs, i, varSlots);
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.PlayerCmd" && called.Name == "GainStars") {
                if (IsConditional(instrs, i) || !ReadsVars(instrs, i, varSlots)) incomplete = true;
                else stars = true;
                continue;
            }
            if (owner == "MegaCrit.Sts2.Core.Commands.CreatureCmd" && called.Name == "Damage" && TargetOf(i) == "self") {
                damagesSelf = true;
                continue;
            }
            if (owner != "MegaCrit.Sts2.Core.Commands.PowerCmd" || called.Name != "Apply" || !called.IsGenericMethod) {
                // Concrete card helper methods (e.g. MadScience.Execute*, Claw.BuffFromClawPlay, SovereignBlade.GetOwnerParryAmount)
                // hide commands or scaling outside OnPlay; compiler-generated lambdas (<OnPlay>b__*) are VFX callbacks.
                if (called.DeclaringType != null
                    && called.DeclaringType != typeof(CardModel)
                    && typeof(CardModel).IsAssignableFrom(called.DeclaringType)
                    && !called.IsSpecialName
                    && !called.Name.StartsWith("<", StringComparison.Ordinal)) {
                    incomplete = true;
                }
                // A numeric damage preview does not describe a discard, generation, delayed effect, cleave/loop CreatureCmd.Damage, etc.
                if (owner.StartsWith("MegaCrit.Sts2.Core.Commands.", StringComparison.Ordinal)
                    && owner.EndsWith("Cmd", StringComparison.Ordinal)
                    && called.DeclaringType?.Name is not ("VfxCmd" or "SfxCmd")
                    && !(owner.EndsWith(".DamageCmd", StringComparison.Ordinal) && called.Name == "Attack")
                    && !(owner.EndsWith(".CreatureCmd", StringComparison.Ordinal) && called.Name is "GainBlock" or "TriggerAnim"))
                    incomplete = true;
                continue;
            }
            var power = called.GetGenericArguments().FirstOrDefault();
            if (power != null)
                applies.Add(new ScannedApply(power, TargetOf(i), IsConditional(instrs, i), IsNegated(instrs, i), ReadsVars(instrs, i, varSlots)));
        }
    }

    /// <summary>
    /// A call is conditional when some earlier forward branch can jump past it. Excluded: `leave` (try exits)
    /// and the async state machine's resume dispatch, whose branches land on a block that reloads a stored
    /// awaiter (`ldarg.0; ldfld &lt;&gt;u__N`). Null-conditional (`?.`) branches land before the call.
    /// Loops also count as conditional, which only makes the simulator more cautious.
    /// </summary>
    private static bool IsConditional(List<MonsterPatternReader.IlInstr> instrs, int callIdx) {
        int call = instrs[callIdx].Offset;
        for (int i = 0; i < callIdx; i++) {
            var ins = instrs[i];
            if (ins.Target is not int target || ins.OpCode == OpCodes.Leave || ins.OpCode == OpCodes.Leave_S) continue;
            if (target > call && !IsAwaitResume(instrs, target)) return true;
        }
        return false;
    }

    private static bool IsAwaitResume(List<MonsterPatternReader.IlInstr> instrs, int offset) {
        int idx = instrs.FindIndex(x => x.Offset == offset);
        if (idx < 0) return false;
        for (int i = idx; i < Math.Min(instrs.Count, idx + 2); i++) {
            if (instrs[i].Operand is FieldInfo f && f.Name.StartsWith("<>u__", StringComparison.Ordinal)) return true;
            // A trampoline `br` (switch dispatch) leads to the resume block.
            if (i == idx && instrs[i].OpCode.FlowControl == FlowControl.Branch && instrs[i].Target is int next && next != offset)
                return IsAwaitResume(instrs, next);
        }
        return false;
    }

    /// <summary>Amount negated in the argument setup (e.g. "-Strength" debuffs) since the previous command call.</summary>
    private static bool IsNegated(List<MonsterPatternReader.IlInstr> instrs, int callIdx) {
        for (int i = callIdx - 1; i >= Math.Max(0, callIdx - 40); i--) {
            if (instrs[i].Operand is not MethodInfo m) continue;
            if (IsBoundary(m)) break;
            if (m.Name == "op_UnaryNegation") return true;
        }
        for (int i = callIdx - 1; i >= Math.Max(0, callIdx - 40); i--) {
            if (instrs[i].Operand is MethodInfo m && IsBoundary(m)) break;
            if (instrs[i].OpCode == OpCodes.Neg) return true;
        }
        return false;
    }

    /// <summary>
    /// The argument setup since the previous command call reads the card's DynamicVars, directly or through
    /// a local hoisted earlier (`int amount = DynamicVars["Power"].IntValue;`).
    /// </summary>
    private static bool ReadsVars(List<MonsterPatternReader.IlInstr> instrs, int callIdx, HashSet<object> varSlots) {
        for (int i = callIdx - 1; i >= Math.Max(0, callIdx - 40); i--) {
            var ins = instrs[i];
            if (ins.Operand is MethodInfo m) {
                if (IsBoundary(m)) break;
                if (m.Name == "get_DynamicVars") return true;
            } else if (Slot(ins, load: true) is { } slot && varSlots.Contains(slot)) {
                return true;
            }
        }
        return false;
    }

    /// <summary>Fields/locals whose stored value was computed from a DynamicVars read just before the store.</summary>
    private static HashSet<object> VarDerivedSlots(List<MonsterPatternReader.IlInstr> instrs) {
        var slots = new HashSet<object>();
        for (int i = 0; i < instrs.Count; i++) {
            if (Slot(instrs[i], load: false) is not { } slot) continue;
            for (int j = i - 1; j >= Math.Max(0, i - 8); j--) {
                if (Slot(instrs[j], load: false) != null || instrs[j].Operand is MethodInfo b && IsBoundary(b)) break;
                if (instrs[j].Operand is MethodInfo { Name: "get_DynamicVars" }) { slots.Add(slot); break; }
            }
        }
        return slots;
    }

    /// <summary>The field or local slot a load/store instruction touches.</summary>
    private static object? Slot(MonsterPatternReader.IlInstr ins, bool load) {
        if (ins.Operand is FieldInfo f && ins.OpCode == (load ? OpCodes.Ldfld : OpCodes.Stfld)) return f;
        int? n = load ? LocalLoaded(ins)
            : ins.OpCode == OpCodes.Stloc_0 ? 0 : ins.OpCode == OpCodes.Stloc_1 ? 1
            : ins.OpCode == OpCodes.Stloc_2 ? 2 : ins.OpCode == OpCodes.Stloc_3 ? 3
            : ins.OpCode == OpCodes.Stloc_S || ins.OpCode == OpCodes.Stloc ? ins.Operand as int? : null;
        return n is int local ? "local:" + local : null;
    }

    private static bool IsBoundary(MethodInfo m) =>
        (m.DeclaringType?.FullName ?? "").EndsWith("Cmd", StringComparison.Ordinal) || m.Name is "GetAwaiter" or "GetResult";

    /// <summary>
    /// The receiver is the first creature-valued argument after the previous command call (it is loaded before
    /// the amount and the applier). Card target → "target", the owner's creature → "self", an enemy list →
    /// "allEnemies"; anything else (loop variables, random picks, other players) → "other".
    /// </summary>
    private static string ReceiverOf(List<MonsterPatternReader.IlInstr> instrs, int callIdx, Type[] locals) {
        int start = callIdx;
        while (start > 0 && callIdx - start < 40
               && !(instrs[start - 1].Operand is MethodInfo m && IsBoundary(m))) start--;
        for (int i = start; i < callIdx; i++) {
            var ins = instrs[i];
            Type? produced = ins.Operand switch {
                MethodInfo m => m.ReturnType,
                FieldInfo f when ins.OpCode == OpCodes.Ldfld || ins.OpCode == OpCodes.Ldsfld => f.FieldType,
                _ => LocalLoaded(ins) is int n && n < locals.Length ? locals[n] : null
            };
            if (produced == null) continue;
            if (typeof(IEnumerable<Creature>).IsAssignableFrom(produced) && produced != typeof(string)) {
                // `foreach` setup: the loop variable, not the list, is the receiver.
                if (i + 1 < callIdx && instrs[i + 1].Operand is MethodInfo { Name: "GetEnumerator" }) continue;
                return ins.Operand is MethodInfo { Name: "get_HittableEnemies" or "get_Enemies" } ? "allEnemies" : "other";
            }
            if (!typeof(Creature).IsAssignableFrom(produced)) continue;
            return ins.Operand switch {
                MethodInfo { Name: "get_Target" } t when t.DeclaringType?.Name == "CardPlay" => "target",
                MethodInfo { Name: "get_Creature" } c when c.DeclaringType == typeof(Player) => "self",
                FieldInfo { Name: "target" } => "target",
                _ => "other"
            };
        }
        return "unknown";
    }

    private static int? LocalLoaded(MonsterPatternReader.IlInstr ins) {
        if (ins.OpCode == OpCodes.Ldloc_0) return 0;
        if (ins.OpCode == OpCodes.Ldloc_1) return 1;
        if (ins.OpCode == OpCodes.Ldloc_2) return 2;
        if (ins.OpCode == OpCodes.Ldloc_3) return 3;
        if (ins.OpCode == OpCodes.Ldloc_S || ins.OpCode == OpCodes.Ldloc) return ins.Operand as int?;
        return null;
    }

    /// <summary>Dev audit: the scan result for every card in the game, to find unknown receivers and conditional effects.</summary>
    public static List<Fields> AuditAllCards() {
        var rows = new List<Fields>();
        foreach (var card in ModelDb.AllCards) {
            try {
                var scan = Scan(card.GetType(), "OnPlay");
                if (scan.Applies.Length == 0 && !scan.GainsEnergy && !scan.DamagesSelf && !scan.XHits) continue;
                rows.Add(new Fields {
                    ["card"] = card.Id.Entry,
                    ["applies"] = scan.Applies.Select(a => new Fields {
                        ["power"] = ModelDb.GetId(a.Power).Entry,
                        ["amount"] = Amount(card.DynamicVars, a.Power),
                        ["to"] = a.To,
                        ["conditional"] = a.Conditional,
                        ["negative"] = a.Negative,
                        ["varAmount"] = a.VarAmount
                    }).ToArray(),
                    ["gainsEnergy"] = scan.GainsEnergy,
                    ["energyConditional"] = scan.EnergyConditional,
                    ["damagesSelf"] = scan.DamagesSelf,
                    ["xHits"] = scan.XHits
                });
            } catch (Exception) { }
        }
        return rows;
    }
}
