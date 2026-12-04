using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.CompilerServices;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Combat.History.Entries;
using MegaCrit.Sts2.Core.Context;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Entities.Potions;
using MegaCrit.Sts2.Core.Hooks;
using MegaCrit.Sts2.Core.Localization.DynamicVars;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Nodes.Potions;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

internal static class CombatReader {
    private sealed class InstanceId {
        public readonly long Value = ++nextId;
    }
    private static long nextId;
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
            DamageVar damage, CardModel? card, IEnumerable<Creature> enemies) {
        int Against(Creature? target) => Math.Max(0, (int)Hook.ModifyDamage(runState, combat, target, dealer,
            damage.BaseValue, damage.Props, card, null, ModifyDamageHookType.All, CardPreviewMode.Normal, out _));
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
            if (MonsterPatternReader.ReadAndCache(enemy, state, playerHp) is { } pattern)
                row["pattern"] = pattern;
            // For several attack intents, represent their total without inventing a per-hit value.
            var attacks = intents.Where(i => i.ContainsKey("damage")).ToList();
            if (attacks.Count == 1) {
                row["damage"] = attacks[0]["damage"]; row["hits"] = attacks[0]["hits"];
            } else if (attacks.Count > 1) {
                row["damage"] = attacks.Sum(i => (int)i["damage"]! * (int)i["hits"]!); row["hits"] = 1;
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
            if (card.DynamicVars.TryGetValue("Damage", out var cardVar) && cardVar is DamageVar cardDamage)
                AddTargetDamage(choice, card.Owner.RunState, card.CombatState, dealer, cardDamage, card, liveEnemies);
            CardEffectReader.Describe(choice, card, dealer, liveEnemies);
            traced.Add((card, choice));
            if (anchors.TryGetValue(card, out var holder) && holder.Hitbox != null) HudBindings.Anchor(choice, holder.Hitbox);
            hand.Add(choice);
        }
        run["hand"] = hand;
        CardEffectReader.DebuffMultipliers(run, player, liveEnemies);
        // Frost orbs grant their passive block before enemies act; the coach adds it to end-of-turn block.
        try {
            run["endTurnBlock"] = (int)pcs.OrbQueue.Orbs.OfType<MegaCrit.Sts2.Core.Models.Orbs.FrostOrb>().Sum(o => o.PassiveVal);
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
        guard("combatHistory", () => ReadTurnLog(turn, state, player));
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
