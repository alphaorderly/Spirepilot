using System;
using System.Collections.Generic;
using System.Linq;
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
    public static void Read(Fields frame, SceneIndex scene, Player player, NMerchantInventory inventory) {
        if (!inventory.IsOpen) return;
        var options = new List<Fields>();
        foreach (var slot in scene.Visible<NMerchantSlot>("NMerchantSlot", inventory)) {
            var entry = slot.Entry;
            if (entry == null || !entry.IsStocked) continue;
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
    public static void Read(Fields frame, SceneIndex scene, RunState state, Player player) {
        var mapScreen = NMapScreen.Instance;
        if (mapScreen == null || !mapScreen.IsOpen) return;
        var nodes = new List<Fields>();
        var options = new List<Fields>();
        // Order map nodes deterministically by graph coordinate so scrolling never alters option order.
        foreach (var control in scene.Visible<NMapPoint>("NMapPoint", mapScreen)
            .Where(c => c.Point != null)
            .OrderBy(c => c.Point!.coord.row)
            .ThenBy(c => c.Point!.coord.col)) {
            var point = control.Point!;
            var coord = point.coord;
            var row = new Fields { ["col"] = coord.col, ["row"] = coord.row, ["kind"] = point.PointType.ToString(),
                ["available"] = control.State == MapPointState.Travelable && mapScreen.IsTravelEnabled && !mapScreen.IsTraveling,
                ["visited"] = control.State == MapPointState.Traveled,
                ["children"] = point.Children.Select(p => new[]{p.coord.col,p.coord.row}).ToArray() };
            HudBindings.Anchor(row, control);
            nodes.Add(row);
            if (!Equals(row["available"], true)) continue;
            string id = coord.col + "," + coord.row;
            var option = new Fields { ["id"]=id, ["key"]=id, ["kind"]="map", ["mapKind"]=row["kind"], ["name"]=row["kind"],
                ["description"]="", ["enabled"]=true, ["col"]=coord.col, ["row"]=coord.row };
            options.Add(option);
        }
        var boots = player.Relics.OfType<WingedBoots>().FirstOrDefault();
        var graph = new Fields { ["nodes"]=nodes, ["boots"]=Math.Max(0, boots?.DisplayAmount ?? 0) };
        if (state.CurrentMapCoord is { } current) graph["current"] = new Fields { ["col"]=current.col, ["row"]=current.row };
        scene.DecisionOwner = mapScreen;
        frame["screen"] = "map";
        frame["map"] = graph;
        frame["options"] = options;
    }
}
