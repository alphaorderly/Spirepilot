using System;
using System.Collections.Generic;
using System.Linq;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Context;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.MonsterMoves.Intents;
using MegaCrit.Sts2.Core.Nodes.Cards.Holders;
using MegaCrit.Sts2.Core.Nodes.Combat;

namespace SpiresmithBridge;

internal static class CombatReader {
    private static string Key(Creature creature) => creature.ModelId.Entry + ":" + creature.CombatId;

    public static void Read(Fields frame, Fields run, SceneIndex scene, Player player) {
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
            WindowInfo.Anchor(row, view.Hitbox ?? view);
            threat.Add(row);
        }
        var anchors = scene.Visible<NHandCardHolder>("NCardHolder").Where(h => h.CardModel != null)
            .GroupBy(h => h.CardModel!).ToDictionary(g => g.Key, g => g.First());
        var hand = new List<Fields>();
        var localTurn = state.CurrentSide.ToString() == "Player" && !CombatManager.Instance.PlayerActionsDisabled;
        foreach (var card in pcs.Hand.Cards) {
            var choice = RunReader.Card(card, PileType.Hand);
            choice["key"] = "hand:" + hand.Count + ":" + card.Id.Entry;
            var targets = state.Enemies.Where(e => e.IsAlive && e.IsHittable && presented.ContainsKey(e) && card.IsValidTarget(e))
                .Select(Key).ToArray();
            choice["targets"] = targets;
            choice["enabled"] = choice["playable"] = localTurn && card.CanPlay() &&
                (card.TargetType != TargetType.AnyEnemy || targets.Length > 0);
            if (anchors.TryGetValue(card, out var holder) && holder.Hitbox != null) WindowInfo.Anchor(choice, holder.Hitbox);
            hand.Add(choice);
        }
        run["hand"] = hand;
        var options = new List<Fields>(hand);
        var end = scene.Visible<NEndTurnButton>("NEndTurnButton").FirstOrDefault();
        if (end != null) {
            var finish = new Fields { ["id"]="END_TURN", ["key"]="END_TURN", ["kind"]="endTurn", ["name"]=SceneIndex.VisibleText(end),
                ["description"]="", ["enabled"]=localTurn && end.IsEnabled };
            WindowInfo.Anchor(finish, end);
            options.Add(finish);
        }
        frame["screen"] = "combat";
        frame["options"] = options;
        frame["enemies"] = threat;
    }
}
