using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using Godot;
using MegaCrit.Sts2.Core.Entities.Cards;
using MegaCrit.Sts2.Core.Entities.Merchant;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Map;
using MegaCrit.Sts2.Core.Models.Relics;
using MegaCrit.Sts2.Core.Nodes.Screens.Map;
using MegaCrit.Sts2.Core.Nodes.Screens.Shops;
using MegaCrit.Sts2.Core.Runs;

namespace SpirepilotBridge;

internal static class ShopReader {
    private static readonly FieldInfo? SlotCostLabel =
        typeof(NMerchantSlot).GetField("_costLabel", BindingFlags.Instance | BindingFlags.NonPublic);
    private static readonly FieldInfo? RemovalCostContainer =
        typeof(NMerchantCardRemoval).GetField("_costContainer", BindingFlags.Instance | BindingFlags.NonPublic);

    private static bool IsVisibleControl(Control? control) =>
        control != null && GodotObject.IsInstanceValid(control) && control.IsInsideTree() && control.IsVisibleInTree();

    private static void ProtectPriceControls(NMerchantSlot slot) {
        if (slot is NMerchantCardRemoval && RemovalCostContainer?.GetValue(slot) is Control costContainer && IsVisibleControl(costContainer)) {
            HudBindings.Protect(costContainer);
        }
        if (SlotCostLabel?.GetValue(slot) is Control costLabel && IsVisibleControl(costLabel)) {
            HudBindings.Protect(costLabel);
            var parent = costLabel.GetParent();
            if (parent is Control costBox && parent != slot && parent != slot.Hitbox && IsVisibleControl(costBox)
                && costBox.Size.Y > 0f && costBox.Size.Y <= Math.Max(72f, slot.Size.Y * 0.45f)) {
                HudBindings.Protect(costBox);
            } else if (parent == slot) {
                float top = costLabel.Position.Y - 16f;
                float bottom = costLabel.Position.Y + costLabel.Size.Y + 16f;
                for (int i = 0; i < slot.GetChildCount(); i++) {
                    if (slot.GetChild(i) is not Control sibling || sibling == slot.Hitbox || sibling == costLabel) continue;
                    if (!IsVisibleControl(sibling)) continue;
                    if (sibling.Size.Y > 0f && sibling.Size.Y <= 72f && sibling.Position.Y >= top && sibling.Position.Y <= bottom)
                        HudBindings.Protect(sibling);
                }
            }
        }
    }

    public static void Read(Fields frame, SceneIndex scene, Player player, NMerchantInventory inventory) {
        if (!inventory.IsOpen) return;
        var options = new List<Fields>();
        foreach (var slot in scene.Visible<NMerchantSlot>("NMerchantSlot", inventory)) {
            var entry = slot.Entry;
            if (entry == null || !entry.IsStocked) continue;
            ProtectPriceControls(slot);
            Fields? row = entry switch {
                MerchantCardEntry card when card.CreationResult?.Card != null => RunReader.Card(card.CreationResult.Card, PileType.None),
                MerchantRelicEntry relic when relic.Model != null => RunReader.Relic(relic.Model),
                MerchantPotionEntry potion when potion.Model != null => RunReader.Potion(potion.Model),
                MerchantCardRemovalEntry => new Fields { ["id"]="REMOVE", ["kind"]="remove", ["name"]="Card removal", ["description"]="" },
                _ => null
            };
            if (row == null) continue;
            if (entry is MerchantCardEntry cardEntry) {
                if (row.TryGetValue("cost", out var energyCost)) row["energyCost"] = energyCost;
                if (cardEntry.IsOnSale) row["onSale"] = true;
            }
            HudBindings.Artwork(row, () => entry switch {
                MerchantCardEntry card => card.CreationResult?.Card?.Portrait,
                MerchantRelicEntry relic => relic.Model?.Icon,
                MerchantPotionEntry potion => potion.Model?.Image,
                _ => null
            });
            row["enabled"] = entry.EnoughGold && slot.Hitbox?.IsEnabled == true && (entry is not MerchantPotionEntry || player.HasOpenPotionSlots);
            row["cost"] = entry.Cost;
            row["key"] = "shop:" + options.Count + ":" + row["id"];
            HudBindings.Anchor(row, slot.Hitbox ?? (Control)slot);
            options.Add(row);
        }
        options.Add(new Fields { ["id"]="LEAVE", ["key"]="LEAVE", ["name"]="Leave shop", ["description"]="", ["kind"]="leave", ["enabled"]=true });
        scene.DecisionOwner = inventory;
        frame["screen"] = "shop";
        frame["options"] = options;
    }
}

internal static class MapReader {
    private static Dictionary<MapCoord, MapPoint> CollectPoints(RunState state, Dictionary<MapCoord, NMapPoint>? controls) {
        var byCoord = new Dictionary<MapCoord, MapPoint>();
        void Add(MapPoint? point) {
            if (point != null) byCoord[point.coord] = point;
        }
        if (state.Map is { } actMap) {
            try {
                foreach (var p in actMap.GetAllMapPoints()) Add(p);
            } catch (Exception) { }
            Add(actMap.StartingMapPoint);
            Add(actMap.BossMapPoint);
            Add(actMap.SecondBossMapPoint);
        }
        if (controls != null) {
            foreach (var kv in controls) {
                if (!byCoord.ContainsKey(kv.Key) && kv.Value.Point is { } p) byCoord[kv.Key] = p;
            }
        }
        return byCoord;
    }

    private static Fields BuildGraph(RunState state, Player player, Dictionary<MapCoord, NMapPoint>? controls,
        NMapScreen? mapScreen, out List<Fields> options) {
        var points = CollectPoints(state, controls);
        var visitedSet = new HashSet<MapCoord>();
        try {
            foreach (var c in state.VisitedMapCoords) visitedSet.Add(c);
        } catch (Exception) { }

        var boots = player.Relics.OfType<WingedBoots>().FirstOrDefault();
        int bootsCharges = Math.Max(0, boots?.DisplayAmount ?? 0);
        HashSet<MapCoord>? directChildren = null;
        if (state.CurrentMapCoord is { } curCoord && points.TryGetValue(curCoord, out var curPoint) && curPoint.Children.Count > 0) {
            directChildren = new HashSet<MapCoord>(curPoint.Children.Select(c => c.coord));
        }

        var nodes = new List<Fields>();
        options = new List<Fields>();
        bool canTravel = mapScreen is { IsTravelEnabled: true, IsTraveling: false };

        foreach (var point in points.Values.OrderBy(p => p.coord.row).ThenBy(p => p.coord.col)) {
            var coord = point.coord;
            NMapPoint? control = null;
            controls?.TryGetValue(coord, out control);
            bool available = canTravel && control is { State: MapPointState.Travelable };
            bool visited = visitedSet.Contains(coord) || control is { State: MapPointState.Traveled };
            var children = point.Children
                .OrderBy(p => p.coord.row)
                .ThenBy(p => p.coord.col)
                .Select(p => new[] { p.coord.col, p.coord.row })
                .ToArray();
            var row = new Fields {
                ["col"] = coord.col,
                ["row"] = coord.row,
                ["kind"] = point.PointType.ToString(),
                ["available"] = available,
                ["visited"] = visited,
                ["children"] = children
            };
            string[] quests = Array.Empty<string>();
            try {
                if (point.Quests.Count > 0) {
                    quests = point.Quests
                        .Select(q => q.Id.Entry)
                        .Where(s => !string.IsNullOrEmpty(s))
                        .OrderBy(s => s, StringComparer.Ordinal)
                        .ToArray();
                    if (quests.Length > 0) row["quests"] = quests;
                }
            } catch (Exception) { }
            if (control != null) HudBindings.Anchor(row, control);
            nodes.Add(row);

            if (!available) continue;
            string id = coord.col + "," + coord.row;
            bool usesBoots = bootsCharges > 0 && directChildren != null && !directChildren.Contains(coord);
            var option = new Fields {
                ["id"] = id,
                ["key"] = id,
                ["kind"] = "map",
                ["mapKind"] = row["kind"],
                ["name"] = row["kind"],
                ["description"] = "",
                ["enabled"] = true,
                ["col"] = coord.col,
                ["row"] = coord.row
            };
            if (usesBoots) option["usesBoots"] = true;
            if (quests.Length > 0) option["quests"] = quests;
            try {
                if (control?.VoteContainer?.Players is { } voters) {
                    var names = voters
                        .Select(p => p.Character?.Id.Entry ?? p.NetId.ToString())
                        .Where(s => !string.IsNullOrEmpty(s))
                        .OrderBy(s => s, StringComparer.Ordinal)
                        .ToArray();
                    if (names.Length > 0) option["votes"] = names;
                }
            } catch (Exception) { }
            options.Add(option);
        }

        var graph = new Fields { ["nodes"] = nodes, ["boots"] = bootsCharges };
        if (state.CurrentMapCoord is { } current) {
            graph["current"] = new Fields { ["col"] = current.col, ["row"] = current.row };
        }
        if (state.Map?.BossMapPoint is { } bossPt) {
            graph["boss"] = new Fields { ["col"] = bossPt.coord.col, ["row"] = bossPt.coord.row };
        }
        if (state.Map?.SecondBossMapPoint is { } boss2Pt) {
            graph["secondBoss"] = new Fields { ["col"] = boss2Pt.coord.col, ["row"] = boss2Pt.coord.row };
        }
        try {
            if (state.Odds?.UnknownMapPoint is { } odds) {
                graph["unknownOdds"] = new Fields {
                    ["monster"] = Math.Round(odds.MonsterOdds, 3),
                    ["elite"] = Math.Round(odds.EliteOdds, 3),
                    ["treasure"] = Math.Round(odds.TreasureOdds, 3),
                    ["shop"] = Math.Round(odds.ShopOdds, 3),
                    ["event"] = Math.Round(odds.EventOdds, 3)
                };
            }
        } catch (Exception) { }
        return graph;
    }

    public static void AttachGraph(Fields frame, RunState state, Player player) {
        if (state.Map == null) return;
        frame["map"] = BuildGraph(state, player, null, null, out _);
    }

    public static void Read(Fields frame, SceneIndex scene, RunState state, Player player) {
        var mapScreen = NMapScreen.Instance;
        if (mapScreen == null || !mapScreen.IsOpen) return;
        var controls = new Dictionary<MapCoord, NMapPoint>();
        foreach (var control in scene.Visible<NMapPoint>("NMapPoint", mapScreen)) {
            if (control.Point is { } p) controls[p.coord] = control;
        }
        var graph = BuildGraph(state, player, controls, mapScreen, out var options);
        if (state.Players.Count > 1) {
            var allies = new List<Fields>();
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
        }
        scene.DecisionOwner = mapScreen;
        frame["screen"] = "map";
        frame["map"] = graph;
        frame["options"] = options;
    }
}
