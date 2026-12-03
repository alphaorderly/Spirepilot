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
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;
using MegaCrit.Sts2.Core.Runs;

namespace SpiresmithBridge;

internal static class CombatReader {
    private sealed class InstanceId {
        public readonly long Value = ++nextId;
    }
    private static long nextId;
    private static readonly ConditionalWeakTable<object, InstanceId> ids = new();
    private static long Id(object value) => ids.GetValue(value, _ => new InstanceId()).Value;
    internal static string CardKey(CardModel card) => "hand:" + Id(card) + ":" + card.Id.Entry;
    internal static string Key(Creature creature) => creature.ModelId.Entry + ":" + creature.CombatId;
    private static bool SelectsTarget(CardModel card) =>
        card.TargetType is TargetType.AnyEnemy or TargetType.AnyPlayer or TargetType.AnyAlly;

    public static void Read(Fields frame, Fields run, SceneIndex scene, Player player, Func<string, Action, bool> guard) {
        var state = CombatManager.Instance.DebugOnlyGetState();
        var pcs = player.PlayerCombatState;
        if (state == null || pcs == null) return;
        var presented = scene.Visible<NCreature>("NCreature").Where(n => n.Entity != null)
            .GroupBy(n => n.Entity).ToDictionary(g => g.Key, g => g.First());
        var threat = new List<Fields>();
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
            if (anchors.TryGetValue(card, out var holder) && holder.Hitbox != null) HudBindings.Anchor(choice, holder.Hitbox);
            hand.Add(choice);
        }
        run["hand"] = hand;
        var options = new List<Fields>(hand);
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
                var ally = new Fields { ["id"] = Key(c), ["name"] = c.Name, ["hp"] = c.CurrentHp };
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
        foreach (var entry in CombatManager.Instance.History.Entries.Where(e => e.HappenedThisTurn(state))) {
            if (entry is CardPlayFinishedEntry finished) {
                var play = finished.CardPlay;
                if (play.Player != player || play.IsAutoPlay) { interruptions++; continue; }
                if (play.IsLastInSeries) plays.Add(new Fields {
                    ["key"] = CardKey(play.Card),
                    ["target"] = SelectsTarget(play.Card) && play.Target != null ? Key(play.Target) : ""
                });
            } else if (entry is PotionUsedEntry || (entry.Actor == player.Creature && entry is (CardDrawnEntry or CardDiscardedEntry))) {
                interruptions++;
            }
        }
        turn["combatId"] = Id(state);
        turn["plays"] = plays;
        turn["interruptions"] = interruptions;
    }
}
