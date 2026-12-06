using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Combat.History.Entries;
using MegaCrit.Sts2.Core.Context;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Potions;
using MegaCrit.Sts2.Core.Entities.Relics;
using MegaCrit.Sts2.Core.Hooks;
using MegaCrit.Sts2.Core.Localization.DynamicVars;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Models.Powers;
using MegaCrit.Sts2.Core.Models.Relics;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Potions;
using MegaCrit.Sts2.Core.Runs;
using MegaCrit.Sts2.Core.ValueProps;

namespace SpirepilotBridge;

internal static class CombatReader {
    private sealed class InstanceId {
        public readonly long Value = ++nextId;
    }
    private static long nextId;
    private static readonly PropertyInfo? BeatingRemnantDmgProp =
        typeof(BeatingRemnant).GetProperty("DamageReceivedThisTurn", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
    private static readonly PropertyInfo? PenNibActivatingProp =
        typeof(PenNib).GetProperty("IsActivating", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic);
    private static readonly ConditionalWeakTable<object, InstanceId> ids = new();
    private static long Id(object value) => ids.GetValue(value, _ => new InstanceId()).Value;
    internal static string CardKey(CardModel card) => "hand:" + Id(card) + ":" + card.Id.Entry;
    internal static string PotionKey(PotionModel potion) => "potion:" + Id(potion) + ":" + potion.Id.Entry;
    internal static string Key(Creature creature) => creature.ModelId.Entry + ":" + creature.CombatId;
    private static bool SelectsTarget(TargetType targetType) =>
        targetType is TargetType.AnyEnemy or TargetType.AnyPlayer or TargetType.AnyAlly;
    private static bool SelectsTarget(CardModel card) => SelectsTarget(card.TargetType);

    /// <summary>
    /// Writes aiming-independent damage numbers computed with the game's own damage hooks:
    /// "damage" against no target (attacker-side powers such as Strength and Weak) and
    /// "damageByTarget" per live enemy (adds target-side powers such as Vulnerable, Flutter or Covered).
    /// The UI's PreviewValue is not used because it changes with whichever enemy the player is aiming at.
    /// </summary>
    private static void AddTargetDamage(Fields row, IRunState runState, ICombatState? combat, Creature dealer,
            DamageVar damage, CardModel? card, IEnumerable<Creature> enemies) =>
        AddTargetDamageRaw(row, runState, combat, dealer, _ => damage.BaseValue, damage.Props, card, enemies);

    private static void AddTargetDamageRaw(Fields row, IRunState runState, ICombatState? combat, Creature dealer,
            Func<Creature?, decimal> baseCalc, ValueProp props, CardModel? card, IEnumerable<Creature> enemies) {
        int Against(Creature? target) => Math.Max(0, (int)Hook.ModifyDamage(runState, combat, target, dealer,
            baseCalc(target), props, card, null, ModifyDamageHookType.All, CardPreviewMode.Normal, out _));
        try {
            row["damage"] = Against(null);
            var byTarget = new Fields();
            foreach (var enemy in enemies) byTarget[Key(enemy)] = Against(enemy);
            row["damageByTarget"] = byTarget;
        } catch (Exception) { }
    }

    public static void Read(Fields frame, Fields run, SceneIndex scene, Player player, Func<string, Action, bool> guard) {
        var state = CombatManager.Instance.DebugOnlyGetState();
        var pcs = player.PlayerCombatState;
        var dealer = player.Creature;
        if (state == null || pcs == null || dealer == null) return;
        run["round"] = state.RoundNumber;
        var presented = scene.Visible<NCreature>("NCreature").Where(n => n.Entity != null)
            .GroupBy(n => n.Entity).ToDictionary(g => g.Key, g => g.First());
        MonsterPatternReader.BeginCombatSample();
        int playerHp = dealer.CurrentHp;
        var threat = new List<Fields>();
        var liveEnemies = state.Enemies.Where(m => m.IsAlive && presented.ContainsKey(m)).ToArray();
        foreach (var enemy in state.Enemies.Where(m => m.IsAlive)) {
            if (!presented.TryGetValue(enemy, out var view)) continue;
            var intents = new List<Fields>();
            foreach (var intent in enemy.Monster?.NextMove?.Intents ?? Array.Empty<AbstractIntent>()) {
                var entry = new Fields { ["kind"] = intent.IntentType.ToString() };
                if (intent is AttackIntent attack) {
                    entry["damage"] = attack.GetSingleDamage(state.PlayerCreatures, enemy);
                    entry["hits"] = attack.Repeats;
                }
                intents.Add(entry);
            }
            var row = new Fields { ["id"] = Key(enemy), ["modelId"] = enemy.ModelId.Entry,
                ["name"] = enemy.Name, ["hp"] = enemy.CurrentHp, ["maxHp"] = enemy.MaxHp, ["block"] = enemy.Block,
                ["powers"] = RunReader.Powers(enemy), ["hittable"] = enemy.IsHittable, ["intents"] = intents,
                ["intent"] = string.Join(" + ", intents.Select(i => i["kind"])) };
            if (enemy.IsSecondaryEnemy) row["isSecondary"] = true;
            if (enemy.IsStunned) row["stunned"] = true;
            if (enemy.Monster?.NextMove?.Id is { Length: > 0 } moveId) row["moveId"] = moveId;
            if (MonsterPatternReader.ReadAndCache(enemy, state, playerHp) is { } pattern)
                row["pattern"] = pattern;
            CardEffectReader.EnemyDebuffMultipliers(row, player, enemy);
            // For several attack intents, preserve damage * hits == total while also exporting true totalHits.
            var attacks = intents.Where(i => i.ContainsKey("damage")).ToList();
            if (attacks.Count == 1) {
                row["damage"] = attacks[0]["damage"]; row["hits"] = attacks[0]["hits"];
            } else if (attacks.Count > 1) {
                row["damage"] = attacks.Sum(i => (int)i["damage"]! * (int)i["hits"]!);
                row["hits"] = 1;
                row["totalHits"] = attacks.Sum(i => (int)i["hits"]!);
            }
            HudBindings.Anchor(row, view.Hitbox ?? view);
            threat.Add(row);
        }
        var anchors = scene.Visible<NHandCardHolder>("NCardHolder").Where(h => h.CardModel != null)
            .GroupBy(h => h.CardModel!).ToDictionary(g => g.Key, g => g.First());
        var hand = new List<Fields>();
        var traced = new List<(CardModel, Fields)>();
        var manager = CombatManager.Instance;
        bool playerTurn = pcs.Phase == PlayerTurnPhase.Play && !manager.IsPlayerReadyToEndTurn(player)
            && !manager.IsOverOrEnding;
        bool localTurn = playerTurn && !manager.PlayerActionsDisabled && !RunManager.Instance.ActionExecutor.IsRunning;
        foreach (var card in pcs.Hand.Cards) {
            var choice = RunReader.Card(card, PileType.Hand);
            choice["key"] = CardKey(card);
            HudBindings.Artwork(choice, () => card.Portrait);
            var candidates = card.TargetType is TargetType.AnyAlly or TargetType.AnyPlayer
                ? state.PlayerCreatures.AsEnumerable() : state.Enemies.AsEnumerable();
            var targets = candidates.Where(e => e.IsAlive && e.IsHittable && presented.ContainsKey(e) && card.IsValidTarget(e))
                .Select(Key).ToArray();
            choice["targets"] = targets;
            choice["enabled"] = choice["playable"] = localTurn && card.CanPlay() &&
                (!SelectsTarget(card) || targets.Length > 0);
            if (card.DynamicVars.TryGetValue("Damage", out var cardVar) && cardVar is DamageVar cardDamage) {
                AddTargetDamage(choice, card.Owner.RunState, card.CombatState, dealer, cardDamage, card, liveEnemies);
            } else {
                foreach (var dv in card.DynamicVars.Values) {
                    if (dv is OstyDamageVar ostyDmg) {
                        var osty = player.IsOstyAlive ? player.Osty : null;
                        if (osty != null)
                            AddTargetDamageRaw(choice, card.Owner.RunState, card.CombatState, osty, _ => ostyDmg.BaseValue, ostyDmg.Props, card, liveEnemies);
                        break;
                    }
                    if (dv is CalculatedDamageVar calcDmg) {
                        var atkDealer = calcDmg.IsFromOsty ? (player.IsOstyAlive ? player.Osty : null) : dealer;
                        if (atkDealer != null)
                            AddTargetDamageRaw(choice, card.Owner.RunState, card.CombatState, atkDealer, t => calcDmg.Calculate(t), calcDmg.Props, card, liveEnemies);
                        break;
                    }
                }
            }
            CardEffectReader.Describe(choice, card, dealer, liveEnemies);
            traced.Add((card, choice));
            if (anchors.TryGetValue(card, out var holder) && holder.Hitbox != null) HudBindings.Anchor(choice, holder.Hitbox);
            hand.Add(choice);
        }
        run["hand"] = hand;
        CardEffectReader.DebuffMultipliers(run, player, liveEnemies);
        // Defect orbs (full queue + capacity for AI, plus Frost end-of-turn block including Loop/Cables passive triggers).
        try {
            var queue = pcs.OrbQueue;
            if (queue != null && (queue.Capacity > 0 || queue.Orbs.Count > 0)) {
                run["orbCapacity"] = queue.Capacity;
                run["orbs"] = queue.Orbs.Select(o => new Fields {
                    ["id"] = o.Id.Entry,
                    ["name"] = RunReader.Text(() => o.Title.GetFormattedText(), o.Id.Entry),
                    ["passive"] = (int)o.PassiveVal,
                    ["evoke"] = (int)o.EvokeVal
                }).ToArray();
                int frostBlock = 0;
                foreach (var orb in queue.Orbs) {
                    if (orb is MegaCrit.Sts2.Core.Models.Orbs.FrostOrb frost) {
                        int triggers = 1;
                        try { triggers = Math.Max(0, Hook.ModifyOrbPassiveTriggerCount(state, orb, 1, out _)); } catch (Exception) { }
                        frostBlock += (int)frost.PassiveVal * triggers;
                    }
                }
                if (frostBlock > 0) run["endTurnBlock"] = frostBlock;
            }
        } catch (Exception) { }
        // Necrobinder Osty & pets (including DieForYou damage soak).
        try {
            if (player.Osty is { } osty) {
                bool alive = player.IsOstyAlive;
                run["osty"] = new Fields {
                    ["id"] = Key(osty),
                    ["name"] = osty.Name,
                    ["alive"] = alive,
                    ["hp"] = osty.CurrentHp,
                    ["maxHp"] = osty.MaxHp,
                    ["block"] = osty.Block,
                    ["powers"] = RunReader.Powers(osty)
                };
                if (alive && osty.CurrentHp > 0) {
                    int ostyPool = osty.CurrentHp + Math.Max(0, osty.Block);
                    if (osty.Powers.Any(p => p is DieForYouPower))
                        run["ostySoak"] = ostyPool;
                    if (osty.Powers.Any(p => p is WuppysLoyaltyPower))
                        run["ostyPreBlockSoak"] = ostyPool;
                }
            }
            var otherPets = pcs.Pets.Where(p => p != null && p != player.Osty && p.IsAlive).Select(p => new Fields {
                ["id"] = Key(p),
                ["name"] = p.Name,
                ["hp"] = p.CurrentHp,
                ["maxHp"] = p.MaxHp,
                ["block"] = p.Block,
                ["powers"] = RunReader.Powers(p)
            }).ToArray();
            if (otherPets.Length > 0) run["pets"] = otherPets;
        } catch (Exception) { }
        // Fool bow arrows.
        try {
            if (pcs.Arrows.Count > 0) {
                run["availableArrows"] = pcs.AvailableArrowCount;
                run["arrows"] = pcs.Arrows.Select(a => a.Status.ToString()).ToArray();
            }
        } catch (Exception) { }
        // Regent excess energy paid with Stars & key combat relics for exact local simulation.
        try {
            if (Hook.ShouldPayExcessEnergyCostWithStars(state, player)) run["payEnergyWithStars"] = true;
            if (player.GetRelic<PenNib>() is { } penNib) {
                bool active = penNib.Status == RelicStatus.Active
                    || (PenNibActivatingProp?.GetValue(penNib) is true);
                if (active) run["penNibActive"] = true;
            }
            if (player.GetRelic<TungstenRod>() is { } tr && tr.DynamicVars.TryGetValue("HpLossReduction", out var trv))
                run["tungstenRod"] = Math.Max(0, (int)trv.BaseValue);
            if (player.GetRelic<Orichalcum>() is { } ori && ori.DynamicVars.TryGetValue("Block", out var ob))
                run["orichalcumBlock"] = Math.Max(0, (int)ob.BaseValue);
            if (player.GetRelic<BeatingRemnant>() is { } br && br.DynamicVars.TryGetValue("MaxHpLoss", out var ml)) {
                decimal taken = BeatingRemnantDmgProp?.GetValue(br) is decimal d ? d : 0m;
                run["beatingRemnantLeft"] = Math.Max(0, (int)(ml.BaseValue - taken));
            }
        } catch (Exception) { }
        CombatTrace.Observe(state, player, traced);
        var options = new List<Fields>(hand);
        var potionHolders = new Dictionary<PotionModel, NPotionHolder>();
        try {
            if (NRun.Instance?.GlobalUi?.TopBar?.PotionContainer?.Holders is { } holders) {
                foreach (var holder in holders) {
                    if (holder != null && Godot.GodotObject.IsInstanceValid(holder) && holder.HasPotion && holder.Potion?.Model is { } pm)
                        potionHolders[pm] = holder;
                }
            }
        } catch (Exception) { }
        foreach (var potion in player.Potions) {
            if (potion == null) continue;
            if (potion.Usage is not (PotionUsage.CombatOnly or PotionUsage.AnyTime)) continue;
            var pChoice = RunReader.Potion(potion);
            pChoice["key"] = PotionKey(potion);
            pChoice["cost"] = 0;
            // Fixed damage/block lets the coach's local solver count potions toward lethal and mitigation.
            try {
                if (potion.DynamicVars.TryGetValue("Damage", out var pd) && pd is DamageVar potionDamage) {
                    AddTargetDamage(pChoice, player.RunState, state, dealer, potionDamage, null, liveEnemies);
                    pChoice["damageModel"] = CardEffectReader.DamageModel(player.RunState, state, dealer, potionDamage, null, liveEnemies);
                    pChoice["powered"] = false;
                    pChoice["hits"] = 1;
                }
                if (potion.DynamicVars.TryGetValue("Block", out var pb)) pChoice["block"] = (int)pb.BaseValue;
                CardEffectReader.DescribePotion(pChoice, potion);
            } catch (Exception) { }
            bool selects = SelectsTarget(potion.TargetType);
            var candidates = potion.TargetType is TargetType.AnyAlly or TargetType.AnyPlayer
                ? state.PlayerCreatures.AsEnumerable() : state.Enemies.AsEnumerable();
            var targets = selects
                ? candidates.Where(e => e.IsAlive && e.IsHittable && presented.ContainsKey(e) && potion.IsValidTarget(e))
                    .Select(Key).ToArray()
                : Array.Empty<string>();
            pChoice["targets"] = targets;
            bool usable = false;
            try { usable = potion.PassesCustomUsabilityCheck && !potion.IsQueued; } catch (Exception) { }
            pChoice["enabled"] = pChoice["playable"] = localTurn && usable && (!selects || targets.Length > 0);
            if (potionHolders.TryGetValue(potion, out var holder) && holder.IsVisibleInTree())
                HudBindings.Anchor(pChoice, holder);
            options.Add(pChoice);
        }
        var end = scene.Visible<NEndTurnButton>("NEndTurnButton").FirstOrDefault();
        if (end != null) {
            var finish = new Fields { ["id"]="END_TURN", ["key"]="END_TURN", ["kind"]="endTurn", ["name"]=SceneIndex.VisibleText(end),
                ["description"]="", ["enabled"]=localTurn && end.IsEnabled };
            HudBindings.Anchor(finish, end);
            options.Add(finish);
        }
        scene.DecisionOwner = MegaCrit.Sts2.Core.Nodes.Rooms.NCombatRoom.Instance?.Ui;
        frame["screen"] = "combat";
        frame["options"] = options;
        frame["enemies"] = threat;
        try {
            if (state.Dominion is { } dom) {
                frame["dominion"] = new Fields {
                    ["id"] = dom.Id.Entry,
                    ["description"] = HudStyle.GameText(RunReader.Text(() => dom.Description.GetFormattedText(), dom.Id.Entry))
                };
            }
            if (state.Modifiers.Count > 0) {
                frame["combatModifiers"] = state.Modifiers.Select(m => new Fields {
                    ["id"] = m.Id.Entry,
                    ["name"] = RunReader.Text(() => m.Title.GetFormattedText(), m.Id.Entry),
                    ["description"] = HudStyle.GameText(RunReader.Text(() => m.Description.GetFormattedText(), ""))
                }).ToArray();
            }
        } catch (Exception) { }
        frame["allies"] = state.PlayerCreatures.Where(presented.ContainsKey)
            .Select(c => {
                var ally = new Fields {
                    ["id"] = Key(c), ["name"] = c.Name,
                    ["hp"] = c.CurrentHp, ["maxHp"] = c.MaxHp, ["block"] = c.Block,
                    ["powers"] = RunReader.Powers(c),
                    ["isSelf"] = c.Player == player
                };
                if (c.Player is { } ap) {
                    try { ally["character"] = ap.Character.Id.Entry; } catch (Exception) { }
                    if (ap.PlayerCombatState is { } apcs) {
                        ally["energy"] = apcs.Energy;
                        ally["maxEnergy"] = apcs.MaxEnergy;
                        if (apcs.Stars > 0) ally["stars"] = apcs.Stars;
                        if (ap != player) {
                            try {
                                if (apcs.OrbQueue is { Orbs.Count: > 0 } aq) {
                                    ally["orbs"] = aq.Orbs.Select(o => new Fields {
                                        ["id"] = o.Id.Entry,
                                        ["passive"] = (int)o.PassiveVal,
                                        ["evoke"] = (int)o.EvokeVal
                                    }).ToArray();
                                }
                                if (ap.Osty is { } aOsty) {
                                    ally["osty"] = new Fields {
                                        ["alive"] = ap.IsOstyAlive,
                                        ["hp"] = aOsty.CurrentHp,
                                        ["maxHp"] = aOsty.MaxHp
                                    };
                                }
                                if (apcs.Arrows.Count > 0) ally["availableArrows"] = apcs.AvailableArrowCount;
                            } catch (Exception) { }
                            ally["hand"] = apcs.Hand.Cards.Select(card => {
                                var hc = new Fields {
                                    ["id"] = card.Id.Entry,
                                    ["name"] = card.Title,
                                    ["cardType"] = card.Type.ToString(),
                                    ["cost"] = card.EnergyCost.CostsX ? -2 : card.EnergyCost.GetWithModifiers(CostModifiers.All),
                                    ["target"] = card.TargetType.ToString()
                                };
                                if (card.EnergyCost.CostsX) hc["costX"] = true;
                                try {
                                    if (card.DynamicVars.TryGetValue("Damage", out var dv)) {
                                        int v = (int)dv.PreviewValue;
                                        hc["damage"] = v > 0 ? v : (int)dv.EnchantedValue;
                                    }
                                    if (card.DynamicVars.TryGetValue("Block", out var bv)) {
                                        int v = (int)bv.PreviewValue;
                                        hc["block"] = v > 0 ? v : (int)bv.EnchantedValue;
                                    }
                                    if (card.DynamicVars.TryGetValue("Repeat", out var rv) && (int)rv.EnchantedValue > 1)
                                        hc["hits"] = (int)rv.EnchantedValue;
                                    else if (card.DynamicVars.TryGetValue("HitCount", out var hv) && (int)hv.EnchantedValue > 1)
                                        hc["hits"] = (int)hv.EnchantedValue;
                                } catch (Exception) { }
                                return hc;
                            }).ToArray();
                        }
                    }
                    try { ally["ready"] = manager.IsPlayerReadyToEndTurn(ap); } catch (Exception) { }
                }
                HudBindings.Anchor(ally, presented[c].Hitbox ?? presented[c]);
                return ally;
            }).ToArray();
        var turn = new Fields { ["playerTurn"] = playerTurn, ["ready"] = localTurn };
        frame["combatTurn"] = turn;
        guard("combatHistory", () => {
            ReadTurnLog(turn, state, player);
            ReadCombatCounters(run, state, pcs, dealer);
        });
    }

    /// <summary>
    /// Attaches the live combat board (enemies, hand, orbs, pets, potions, counters) onto an
    /// in-combat card-selection or choose-a-card frame without overwriting screen/options.
    /// </summary>
    public static void ReadEmbedded(Fields frame, Fields run, SceneIndex scene, Player player) {
        if (!CombatManager.Instance.IsInProgress) return;
        var state = CombatManager.Instance.DebugOnlyGetState();
        var pcs = player.PlayerCombatState;
        var dealer = player.Creature;
        if (state == null || pcs == null || dealer == null) return;
        run["round"] = state.RoundNumber;
        var threat = new List<Fields>();
        var liveEnemies = state.Enemies.Where(m => m.IsAlive).ToArray();
        foreach (var enemy in liveEnemies) {
            var intents = new List<Fields>();
            foreach (var intent in enemy.Monster?.NextMove?.Intents ?? Array.Empty<AbstractIntent>()) {
                var entry = new Fields { ["kind"] = intent.IntentType.ToString() };
                if (intent is AttackIntent attack) {
                    entry["damage"] = attack.GetSingleDamage(state.PlayerCreatures, enemy);
                    entry["hits"] = attack.Repeats;
                }
                intents.Add(entry);
            }
            var row = new Fields {
                ["id"] = Key(enemy), ["modelId"] = enemy.ModelId.Entry,
                ["name"] = enemy.Name, ["hp"] = enemy.CurrentHp, ["maxHp"] = enemy.MaxHp, ["block"] = enemy.Block,
                ["powers"] = RunReader.Powers(enemy), ["hittable"] = enemy.IsHittable, ["intents"] = intents,
                ["intent"] = string.Join(" + ", intents.Select(i => i["kind"]))
            };
            if (enemy.IsSecondaryEnemy) row["isSecondary"] = true;
            if (enemy.IsStunned) row["stunned"] = true;
            if (enemy.Monster?.NextMove?.Id is { Length: > 0 } moveId) row["moveId"] = moveId;
            threat.Add(row);
        }
        var hand = new List<Fields>();
        foreach (var card in pcs.Hand.Cards) {
            var choice = RunReader.Card(card, PileType.Hand);
            choice["key"] = CardKey(card);
            var candidates = card.TargetType is TargetType.AnyAlly or TargetType.AnyPlayer
                ? state.PlayerCreatures.AsEnumerable() : state.Enemies.AsEnumerable();
            var targets = candidates.Where(e => e.IsAlive && e.IsHittable && card.IsValidTarget(e))
                .Select(Key).ToArray();
            choice["targets"] = targets;
            choice["enabled"] = choice["playable"] = card.CanPlay() && (!SelectsTarget(card) || targets.Length > 0);
            hand.Add(choice);
        }
        run["hand"] = hand;
        try {
            var queue = pcs.OrbQueue;
            if (queue != null && (queue.Capacity > 0 || queue.Orbs.Count > 0)) {
                run["orbCapacity"] = queue.Capacity;
                run["orbs"] = queue.Orbs.Select(o => new Fields {
                    ["id"] = o.Id.Entry,
                    ["name"] = RunReader.Text(() => o.Title.GetFormattedText(), o.Id.Entry),
                    ["passive"] = (int)o.PassiveVal,
                    ["evoke"] = (int)o.EvokeVal
                }).ToArray();
            }
        } catch (Exception) { }
        try {
            if (player.Osty is { } osty) {
                run["osty"] = new Fields {
                    ["id"] = Key(osty), ["name"] = osty.Name, ["alive"] = player.IsOstyAlive,
                    ["hp"] = osty.CurrentHp, ["maxHp"] = osty.MaxHp, ["block"] = osty.Block,
                    ["powers"] = RunReader.Powers(osty)
                };
            }
            var otherPets = pcs.Pets.Where(p => p != null && p != player.Osty && p.IsAlive).Select(p => new Fields {
                ["id"] = Key(p), ["name"] = p.Name, ["hp"] = p.CurrentHp, ["maxHp"] = p.MaxHp,
                ["block"] = p.Block, ["powers"] = RunReader.Powers(p)
            }).ToArray();
            if (otherPets.Length > 0) run["pets"] = otherPets;
        } catch (Exception) { }
        try {
            if (state.Dominion is { } dom) {
                frame["dominion"] = new Fields {
                    ["id"] = dom.Id.Entry,
                    ["description"] = HudStyle.GameText(RunReader.Text(() => dom.Description.GetFormattedText(), dom.Id.Entry))
                };
            }
        } catch (Exception) { }
        frame["enemies"] = threat;
        ReadCombatCounters(run, state, pcs, dealer);
    }

    /// <summary>
    /// Best-effort attribution of which card, potion, power, or relic opened an in-combat selection,
    /// using the in-flight PlayPile, combat History, and the selection's LocEntryKey stem.
    /// </summary>
    public static void ResolveCombatSelectSource(Fields frame, Player player, string? promptKey) {
        try {
            var state = CombatManager.Instance.DebugOnlyGetState();
            var pcs = player.PlayerCombatState;
            var dealer = player.Creature;
            if (state == null || pcs == null || dealer == null) return;
            var liveEnemies = state.Enemies.Where(m => m.IsAlive).ToList();
            int? TargetIndexOf(Creature? target) {
                if (target == null) return null;
                int idx = liveEnemies.IndexOf(target);
                return idx >= 0 ? idx : null;
            }
            // 1. Card currently executing in PlayPile (Burning Pact, Hologram, Headbutt, Discovery, Splash, etc.)
            if (pcs.PlayPile is { Cards.Count: > 0 }) {
                var playing = pcs.PlayPile.Cards[^1];
                frame["sourceModel"] = playing.Id.Entry;
                frame["sourceKind"] = "card";
                frame["sourceUpgraded"] = playing.CurrentUpgradeLevel > 0;
                foreach (var started in CombatManager.Instance.History.CardPlaysStarted.Reverse()) {
                    if (!started.HappenedThisTurn(state)) break;
                    if (started.CardPlay?.Card == playing) {
                        if (TargetIndexOf(started.CardPlay.Target) is int ti)
                            frame["sourceTargetIndex"] = ti;
                        break;
                    }
                }
                return;
            }
            // 2. Prompt key stem (e.g. GAMBLERS_BREW.selectionScreenPrompt, GAMBLING_CHIP.selectionScreenPrompt,
            //    WELL_LAID_PLANS_POWER.selectionScreenPrompt, TYRANNY_POWER.selectionScreenPrompt)
            string? stem = null;
            if (!string.IsNullOrEmpty(promptKey)) {
                int dot = promptKey.IndexOf('.');
                if (dot > 0) stem = promptKey[..dot];
            }
            // 3. Check latest History entry on this turn for a PotionUsedEntry (Gambler's Brew, Liquid Memories, Skill Potion, etc.)
            foreach (var entry in CombatManager.Instance.History.Entries.Reverse()) {
                if (!entry.HappenedThisTurn(state)) break;
                if (entry is CardPlayFinishedEntry or CardPlayStartedEntry) break;
                if (entry is PotionUsedEntry used && used.Actor == dealer && used.Potion != null) {
                    string pid = used.Potion.Id.Entry;
                    if (stem == null || string.Equals(pid, stem, StringComparison.OrdinalIgnoreCase)) {
                        frame["sourceModel"] = pid;
                        frame["sourceKind"] = "potion";
                        if (TargetIndexOf(used.Target) is int ti)
                            frame["sourceTargetIndex"] = ti;
                        return;
                    }
                }
            }
            if (!string.IsNullOrEmpty(stem)) {
                frame["sourceModel"] = stem;
                if (dealer.Powers.Any(p => string.Equals(p.Id.Entry, stem, StringComparison.OrdinalIgnoreCase)
                    || string.Equals(p.Id.Entry + "_POWER", stem, StringComparison.OrdinalIgnoreCase)
                    || string.Equals(p.GetType().Name, stem, StringComparison.OrdinalIgnoreCase))) {
                    frame["sourceKind"] = "power";
                } else if (player.Relics.Any(r => string.Equals(r.Id.Entry, stem, StringComparison.OrdinalIgnoreCase))) {
                    frame["sourceKind"] = "relic";
                }
            }
        } catch (Exception) { }
    }

    private static void ReadCombatCounters(Fields run, ICombatState state, PlayerCombatState pcs, Creature dealer) {
        try {
            var history = CombatManager.Instance.History;
            var played = new int[5];
            foreach (var entry in history.CardPlaysStarted) {
                if (!entry.HappenedThisTurn(state) || entry.CardPlay?.Card?.Owner?.Creature != dealer) continue;
                int idx = entry.CardPlay.Card.Type switch {
                    CardType.Attack => 0,
                    CardType.Skill => 1,
                    CardType.Power => 2,
                    CardType.Curse => 3,
                    CardType.Status => 4,
                    _ => -1
                };
                if (idx >= 0) played[idx]++;
            }
            run["cardsPlayedThisTurn"] = played;
            int exhaustCombat = 0, exhaustTurn = 0, discardsTurn = 0, drawnCombat = 0, generatedCombat = 0, unblockedHits = 0;
            var finishedSet = new HashSet<object>(ReferenceEqualityComparer.Instance);
            int finishedCombat = 0;
            foreach (var f in history.CardPlaysFinished) {
                if (f.CardPlay != null) {
                    finishedSet.Add(f.CardPlay);
                    if (f.CardPlay.Card?.Owner?.Creature == dealer) finishedCombat++;
                }
            }
            var blockPlays = new HashSet<object>(ReferenceEqualityComparer.Instance);
            foreach (var e in history.Entries) {
                switch (e) {
                    case CardExhaustedEntry ex when ex.Actor == dealer:
                        exhaustCombat++;
                        if (ex.HappenedThisTurn(state)) exhaustTurn++;
                        break;
                    case CardDiscardedEntry d when d.Actor == dealer && d.HappenedThisTurn(state):
                        discardsTurn++;
                        break;
                    case CardDrawnEntry dr when dr.Actor == dealer:
                        drawnCombat++;
                        break;
                    case CardGeneratedEntry g when g.Creator?.Creature == dealer:
                        generatedCombat++;
                        break;
                    case DamageReceivedEntry dm when dm.Receiver == dealer && dm.Result.UnblockedDamage > 0:
                        unblockedHits++;
                        break;
                    case BlockGainedEntry bg when bg.HappenedThisTurn(state) && bg.CardPlay != null
                        && finishedSet.Contains(bg.CardPlay) && bg.CardPlay.Card?.Owner?.Creature == dealer
                        && bg.Props.IsCardOrMonsterMove():
                        blockPlays.Add(bg.CardPlay);
                        break;
                }
            }
            run["cardsExhaustedThisCombat"] = exhaustCombat;
            run["cardsExhaustedThisTurn"] = exhaustTurn;
            run["discardsThisTurn"] = discardsTurn;
            run["cardsDrawnThisCombat"] = drawnCombat;
            run["cardsGeneratedThisCombat"] = generatedCombat;
            run["unblockedHitsThisCombat"] = unblockedHits;
            run["cardPlaysFinishedThisCombat"] = finishedCombat;
            run["cardBlockGainsThisTurn"] = blockPlays.Count;
            run["extraTurnsTakenThisCombat"] = Math.Max(0, pcs.TurnNumber - state.RoundNumber);
        } catch (Exception) { }
    }

    private static void ReadTurnLog(Fields turn, ICombatState state, Player player) {
        var plays = new List<Fields>();
        int interruptions = 0;
        int allyPlays = 0;
        foreach (var entry in CombatManager.Instance.History.Entries.Where(e => e.HappenedThisTurn(state))) {
            if (entry is CardPlayFinishedEntry finished) {
                var play = finished.CardPlay;
                if (play.Player != player) { allyPlays++; continue; }
                if (play.IsAutoPlay) { interruptions++; continue; }
                if (play.IsLastInSeries) plays.Add(new Fields {
                    ["key"] = CardKey(play.Card),
                    ["target"] = SelectsTarget(play.Card) && play.Target != null ? Key(play.Target) : ""
                });
            } else if (entry is PotionUsedEntry used) {
                if (entry.Actor != player.Creature) { allyPlays++; continue; }
                if (used.Potion == null) { interruptions++; continue; }
                plays.Add(new Fields {
                    ["key"] = PotionKey(used.Potion),
                    ["target"] = SelectsTarget(used.Potion.TargetType) && used.Target != null ? Key(used.Target) : ""
                });
            } else if (entry.Actor == player.Creature && entry is (CardDrawnEntry or CardDiscardedEntry)) {
                interruptions++;
            }
        }
        turn["combatId"] = Id(state);
        turn["plays"] = plays;
        turn["interruptions"] = interruptions;
        turn["allyPlays"] = allyPlays;
    }
}
