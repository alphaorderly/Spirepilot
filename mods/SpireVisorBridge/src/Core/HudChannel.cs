using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using System.Threading;

namespace SpireVisorBridge;

internal sealed class HudChannel {
    private static readonly JsonSerializerOptions json = new() { PropertyNameCaseInsensitive = true };
    private sealed class Slot {
        private DateTime stamp;
        private long length = -1;
        private HudReply? value;
        public HudReply? Value => Volatile.Read(ref value);
        public void Accept(HudReply data) {
            if (data.Protocol != 2) return;
            data.Normalize();
            data.Written = DateTime.UtcNow;
            Volatile.Write(ref value, data);
        }
        public void Touch() {
            if (Volatile.Read(ref value) is { } current)
                current.Written = DateTime.UtcNow;
        }
        public void Read(string path, long limit) {
            try {
                var info = new FileInfo(path);
                if (!info.Exists || info.Length <= 0 || info.Length > limit) {
                    stamp = default;
                    length = -1;
                    Volatile.Write(ref value, null);
                    return;
                }
                if (info.LastWriteTimeUtc == stamp && info.Length == length) return;
                using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                var data = JsonSerializer.Deserialize<HudReply>(file, json);
                if (data?.Protocol == 2) {
                    data.Normalize();
                    data.Written = info.LastWriteTimeUtc;
                    Volatile.Write(ref value, data);
                    stamp = info.LastWriteTimeUtc;
                    length = info.Length;
                    return;
                }
                stamp = default;
                length = -1;
                Volatile.Write(ref value, null);
            } catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException) {
                // Keep the last valid reply across transient Windows sharing violations or in-flight writes;
                // HudReply.Recent still expires stale replies if the desktop process actually stopped.
                Diagnostics.Warn("hud.read." + Path.GetFileName(path), e);
            }
        }
    }
    private readonly Slot settings = new(), reply = new();
    public HudReply? Settings => settings.Value;
    public HudReply? Reply => reply.Value;
    public void AcceptPush(string kind, JsonElement data) {
        if (kind == "ping") {
            settings.Touch();
            reply.Touch();
            return;
        }
        try {
            var parsed = data.Deserialize<HudReply>(json);
            if (parsed == null) return;
            if (kind == "settings") settings.Accept(parsed);
            else if (kind == "hud") reply.Accept(parsed);
        } catch (JsonException ex) {
            Diagnostics.Warn("hud.invalidReply", ex);
        }
    }
    public void Poll(string directory) {
        settings.Read(Path.Combine(directory, "hud-settings-v2.json"), 8192);
        reply.Read(Path.Combine(directory, "hud-v2.json"), 1024 * 1024);
    }
}

// Keep a recommendation through card animations and ally plays in combat.
// Combat revisions are turn-scoped (combatId + turn + playerTurn) so Layer 2 briefings
// survive teammate actions, card plays, and brief pile/map peeks; non-combat screens stay snapshot-scoped.
internal sealed class HudRevision {
    private int? previous;
    private bool previousWasCombat;
    private int? lastCombatKey;
    private long lastCombatRevision;
    public long Value { get; private set; }

    public void Leave() {
        previous = null;
        previousWasCombat = false;
    }

    public void Observe(Fields frame) {
        if (Equals(frame.GetValueOrDefault("screen"), "combat")) {
            var hash = new HashCode();
            hash.Add("combat");
            Add(ref hash, frame.GetValueOrDefault("screenId"));
            if (frame.GetValueOrDefault("run") is Fields run)
                Add(ref hash, run.GetValueOrDefault("turn"));
            if (frame.GetValueOrDefault("combatTurn") is Fields turn) {
                Add(ref hash, turn.GetValueOrDefault("combatId"));
                Add(ref hash, turn.GetValueOrDefault("playerTurn"));
            }
            int current = hash.ToHashCode();
            if (!previousWasCombat && lastCombatKey == current && lastCombatRevision > 0) {
                Value = lastCombatRevision;
            } else if (previous != current || !previousWasCombat) {
                Value++;
                lastCombatKey = current;
                lastCombatRevision = Value;
            }
            previous = current;
            previousWasCombat = true;
            return;
        }
        var nonCombat = new HashCode();
        // Omit volatile co-op teammate state ("allies" and option "votes") so ally HP/gold ticks
        // or map vote hovers do not bump hudRevision, cancel active AI requests, or flicker the HUD.
        foreach (var key in new[] { "screen", "screenId", "subscreen", "prompt", "promptKey", "description", "eventId", "inCombat", "selectedCount", "selectedCards", "pendingEnchantment", "run", "combatTurn", "options", "enemies", "map" })
            Add(ref nonCombat, frame.GetValueOrDefault(key), skipVotes: true);
        if (frame.GetValueOrDefault("screen") is "selection" or "upgrade" or "reward" or "shop" or "relic" or "treasure" or "potion_swap")
            foreach (var option in RunHud.Rows(frame,"options")) {
                var bound = HudBindings.Bound(option);
                nonCombat.Add(bound != null && Godot.GodotObject.IsInstanceValid(bound) ? bound.GetInstanceId() : 0UL);
            }
        int currentNonCombat = nonCombat.ToHashCode();
        if (previous != currentNonCombat || previousWasCombat) Value++;
        previous = currentNonCombat;
        previousWasCombat = false;
    }

    // Turn revisions keep requests alive. This separate stamp prevents rendering last board's answer
    // during the round trip to the desktop process, including changes within that same turn.
    public static int CombatState(Fields frame) {
        var hash = new HashCode();
        foreach (var key in new[] { "combatTurn", "options", "enemies", "allies", "combatModifiers", "dominion" })
            Add(ref hash, frame.GetValueOrDefault(key));
        if (frame.GetValueOrDefault("run") is Fields run)
            foreach (var key in new[] {
                "hp", "block", "energy", "stars", "powers", "relics", "endTurnBlock",
                "orbs", "orbCapacity", "osty", "ostySoak", "ostyPreBlockSoak",
                "arrows", "availableArrows", "payEnergyWithStars", "penNibActive",
                "tungstenRod", "orichalcumBlock", "beatingRemnantLeft",
                "enemyVulnerableMultiplier", "enemyWeakMultiplier"
            })
                Add(ref hash, run.GetValueOrDefault(key));
        return hash.ToHashCode();
    }

    private static void Add(ref HashCode hash, object? data, bool skipVotes = false) {
        switch (data) {
            case Fields fields:
                foreach (var (key, value) in fields) {
                    if (key is "savePath" or "profile" or "seed" || (skipVotes && key == "votes")) continue;
                    hash.Add(key);
                    Add(ref hash, value, skipVotes);
                }
                break;
            case IEnumerable sequence when data is not string:
                foreach (var value in sequence) Add(ref hash, value, skipVotes);
                hash.Add(-1);
                break;
            default: hash.Add(data); break;
        }
    }
}
