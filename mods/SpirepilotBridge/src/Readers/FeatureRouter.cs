using System;
using System.Collections.Generic;
using System.Linq;
using Godot;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Nodes.Rooms;
using MegaCrit.Sts2.Core.Nodes.Screens;
using MegaCrit.Sts2.Core.Nodes.Screens.Map;
using MegaCrit.Sts2.Core.Nodes.Screens.Overlays;
using MegaCrit.Sts2.Core.Nodes.Screens.Shops;
using MegaCrit.Sts2.Core.Rooms;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

internal static class FeatureRouter {
    public static void Capture(Fields frame, SceneIndex scene, Func<string, Action, bool> guard, List<string> capabilities) {
        RunState state = null!;
        Player player = null!;
        if (!guard("run", () => RunReader.Current(out state, out player)) || state == null || player == null) return;
        frame["inCombat"] = CombatManager.Instance.IsInProgress;
        bool atRest = false;
        guard("restPreview", () => atRest = NRestSiteRoom.Instance is { } rr && GodotObject.IsInstanceValid(rr) && rr.IsVisibleInTree());
        if (guard("runState", () => frame["run"] = RunReader.Read(state, player, atRest)))
            capabilities.Add("run");
        var run = (Fields)frame["run"]!;
        guard("boss", () => {
            if (state.Act is { } act) {
                run["actId"] = act.Id.Entry;
                if (act.BossEncounter is { } boss) run["bossId"] = boss.Id.Entry;
                if (act.HasSecondBoss && act.SecondBossEncounter is { } boss2) run["secondBossId"] = boss2.Id.Entry;
                run["awaitingSecondBoss"] = act.HasSecondBoss && state.CurrentRoom is CombatRoom;
            }
            if (state.Acts is { Count: > 0 } acts)
                run["isLastAct"] = state.CurrentActIndex + 1 >= acts.Count;
        });
        guard("room", () => {
            run["actFloor"] = state.ActFloor;
            run["gameMode"] = state.GameMode.ToString();
            if (state.CurrentRoom is { } room) {
                run["roomType"] = room.RoomType.ToString();
                if (room.ModelId is { } roomId) run["currentRoom"] = roomId.Entry;
                if (room is CombatRoom combatRoom && combatRoom.Encounter is { } encounter)
                    run["encounterId"] = encounter.Id.Entry;
            }
        });
        string[] screens = { "reward", "map", "shop", "event", "ancient", "rest", "combat", "selection", "upgrade", "relic", "treasure", "potion_swap" };
        capabilities.AddRange(screens);
        // Maintain precedence when multiple game controls coexist. A covered/unrecognized overlay suppresses
        // underlying decisions so an old hand cannot remain actionable on a deck-selection screen.
        if (!guard("map", () => MapReader.Read(frame, scene, state, player))) capabilities.Remove("map");
        if (!Equals(frame["screen"], "idle")) return;
        Control? top = null;
        guard("overlayStack", () => top = NOverlayStack.Instance?.Peek() as Control);
        void AttachMapIfNeeded() {
            if (!Equals(frame["screen"], "idle") && !Equals(frame["screen"], "combat")) {
                if (!Equals(frame["screen"], "map")) {
                    guard("mapGraph", () => MapReader.AttachGraph(frame, state, player));
                }
                if (state.Players.Count > 1 && !frame.ContainsKey("allies")) {
                    guard("allies", () => {
                        var allies = new List<Fields>(state.Players.Count);
                        foreach (var p in state.Players) {
                            var c = p.Creature;
                            allies.Add(new Fields {
                                ["id"] = p.NetId.ToString(),
                                ["character"] = p.Character.Id.Entry,
                                ["isSelf"] = p == player,
                                ["hp"] = c.CurrentHp,
                                ["maxHp"] = c.MaxHp,
                                ["gold"] = p.Gold
                            });
                        }
                        frame["allies"] = allies;
                    });
                }
            }
        }
        if (top != null) {
            var kind = top.GetType().Name switch {
                "NCardRewardSelectionScreen" or "NChooseACardSelectionScreen" or "NChooseABundleSelectionScreen" or "NRewardsScreen" => "reward",
                "NChooseARelicSelection" => "relic",
                "NDeckUpgradeSelectScreen" => "upgrade",
                "NDeckCardSelectScreen" or "NSimpleCardSelectScreen" or "NCombatPileCardSelectScreen"
                    or "NDeckTransformSelectScreen" or "NDeckEnchantSelectScreen" => "selection",
                _ => null
            };
            if (kind != null && GodotObject.IsInstanceValid(top) && top.IsVisibleInTree()) {
                if (top is NChooseARelicSelection relicScreen) {
                    if (!guard("relic", () => ChoiceReaders.Relics(frame, scene, relicScreen))) capabilities.Remove("relic");
                } else {
                    if (!guard(kind, () => ChoiceReaders.Cards(frame, run, scene, player, top, kind))) capabilities.Remove(kind);
                }
                AttachMapIfNeeded();
            }
            return;
        }
        // In-place hand selection (Burning Pact, Gambler's Brew, Armaments, Well-Laid Plans, etc.)
        // runs below the overlay stack and above regular combat card play.
        if (!guard("handSelect", () => ChoiceReaders.HandSelect(frame, run, scene, player))) capabilities.Remove("selection");
        if (!Equals(frame["screen"], "idle")) return;
        if (!guard("shop", () => {
            var open = scene.Visible<NMerchantInventory>("NMerchantInventory").FirstOrDefault(i => i.IsOpen);
            if (open != null) ShopReader.Read(frame, scene, player, open);
        })) capabilities.Remove("shop");
        if (!Equals(frame["screen"], "idle")) { AttachMapIfNeeded(); return; }
        if (!guard("combat", () => {
            if (CombatManager.Instance.IsInProgress) CombatReader.Read(frame, run, scene, player, guard);
        })) capabilities.Remove("combat");
        if (!Equals(frame["screen"], "idle")) return;
        if (!guard("rest", () => {
            if (NRestSiteRoom.Instance is { } rest && GodotObject.IsInstanceValid(rest) && rest.IsVisibleInTree()) ChoiceReaders.Rest(frame, scene, player, rest);
        })) capabilities.Remove("rest");
        if (!Equals(frame["screen"], "idle")) { AttachMapIfNeeded(); return; }
        if (!guard("event", () => {
            if (NEventRoom.Instance is { } room && GodotObject.IsInstanceValid(room) && room.IsVisibleInTree()) ChoiceReaders.Event(frame, scene, room);
        })) {
            capabilities.Remove("event");
            capabilities.Remove("ancient");
        }
        if (!Equals(frame["screen"], "idle")) { AttachMapIfNeeded(); return; }
        if (!guard("treasure", () => {
            var treasure = scene.Visible<NTreasureRoom>("NTreasureRoom").FirstOrDefault();
            if (treasure != null && GodotObject.IsInstanceValid(treasure) && treasure.IsVisibleInTree())
                ChoiceReaders.Treasure(frame, scene, treasure);
        })) capabilities.Remove("treasure");
        AttachMapIfNeeded();
    }
}
