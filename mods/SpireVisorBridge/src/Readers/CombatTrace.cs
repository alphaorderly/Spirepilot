using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Threading;
using MegaCrit.Sts2.Core.Combat;
using MegaCrit.Sts2.Core.Combat.History.Entries;
using MegaCrit.Sts2.Core.Entities.Creatures;
using MegaCrit.Sts2.Core.Entities.Players;
using MegaCrit.Sts2.Core.Models;
using Environment = System.Environment;

namespace SpireVisorBridge;

/// <summary>
/// Dev-only check of the simulator inputs against what the game actually did. Enabled by creating
/// `~/.spire-visor/combat-trace.enabled`. Each finished card play appends one line to
/// `combat-trace.jsonl`: the per-enemy damage and applied powers predicted before the play, next to the
/// DamageReceived / PowerReceived history entries it produced. `scripts/combat-trace-report.py` summarizes it.
/// </summary>
internal static class CombatTrace {
    private sealed record Prediction(Dictionary<string, int> DamageByTarget, int Hits, object? Applies);

    private sealed class OpenPlay {
        public required CardModel Card;
        public required Prediction? Predicted;
        public required string Target;
        public readonly Dictionary<string, List<int[]>> Hits = new();
        public readonly List<Fields> Powers = new();
    }

    private sealed record WriteOp(string FileName, string Content, bool Append);
    private static readonly string Directory = BridgePaths.Directory;
    private static readonly ConditionalWeakTable<CardModel, Prediction> Predictions = new();
    private static readonly BlockingCollection<WriteOp> WriteQueue = new(256);
    private static int writerStarted;
    private static long checkedAt = long.MinValue;
    private static bool enabled;
    private static bool audited;
    private static object? history;
    private static int cursor;
    private static OpenPlay? open;

    /// <summary>True while the flag file exists (rechecked every few seconds).</summary>
    public static bool Enabled {
        get {
            long now = Environment.TickCount64;
            if (now - checkedAt > 3000) {
                checkedAt = now;
                try { enabled = File.Exists(Path.Combine(Directory, "combat-trace.enabled")); } catch (Exception) { enabled = false; }
            }
            return enabled;
        }
    }

    /// <summary>Consumes new history entries, then stores this frame's predictions for cards still in hand.</summary>
    public static void Observe(ICombatState state, Player player, IEnumerable<(CardModel Card, Fields Row)> hand) {
        if (!Enabled) return;
        try {
            if (!audited) {
                audited = true;
                WriteAudit();
            }
            Consume(state, player);
            foreach (var (card, row) in hand) {
                var byTarget = new Dictionary<string, int>();
                if (row.TryGetValue("damageByTarget", out var d) && d is IDictionary<string, object?> map) {
                    foreach (var (k, v) in map) if (v is int n) byTarget[k] = n;
                }
                int hits = row.TryGetValue("hits", out var h) && h is int hv ? hv : 1;
                row.TryGetValue("applies", out var applies);
                Predictions.AddOrUpdate(card, new Prediction(byTarget, hits, applies));
            }
        } catch (Exception ex) {
            Godot.GD.PrintErr("[SpireVisor] combat trace: " + ex.Message);
        }
    }

    // History entries are processed in order: a play opens on CardPlayStarted, collects the damage and
    // powers it causes, and is written out on CardPlayFinished.
    private static void Consume(ICombatState state, Player player) {
        var entries = CombatManager.Instance.History.Entries.ToList();
        if (!ReferenceEquals(history, CombatManager.Instance.History) || entries.Count < cursor) {
            history = CombatManager.Instance.History;
            cursor = entries.Count;
            open = null;
            return;
        }
        for (; cursor < entries.Count; cursor++) {
            switch (entries[cursor]) {
                case CardPlayStartedEntry started when started.CardPlay.Player == player && !started.CardPlay.IsAutoPlay:
                    Predictions.TryGetValue(started.CardPlay.Card, out var predicted);
                    open = new OpenPlay {
                        Card = started.CardPlay.Card, Predicted = predicted,
                        Target = started.CardPlay.Target is { } t ? CombatReader.Key(t) : ""
                    };
                    break;
                case DamageReceivedEntry damage when open != null && damage.Dealer == player.Creature && damage.CardSource == open.Card:
                    string key = CombatReader.Key(damage.Receiver);
                    if (!open.Hits.TryGetValue(key, out var list)) open.Hits[key] = list = new List<int[]>();
                    list.Add(new[] { damage.Result.BlockedDamage, damage.Result.UnblockedDamage, damage.Result.OverkillDamage });
                    break;
                case PowerReceivedEntry power when open != null:
                    open.Powers.Add(new Fields {
                        ["power"] = power.Power.Id.Entry, ["amount"] = (double)power.Amount,
                        ["to"] = CombatReader.Key(power.Actor),
                        ["byMe"] = power.Applier == player.Creature
                    });
                    break;
                case CardPlayFinishedEntry finished when open != null && finished.CardPlay.Card == open.Card:
                    Write(state, open);
                    open = null;
                    break;
            }
        }
    }

    private static void Write(ICombatState state, OpenPlay play) {
        var line = new Fields {
            ["at"] = DateTime.UtcNow.ToString("o"),
            ["round"] = state.RoundNumber,
            ["card"] = play.Card.Id.Entry,
            ["target"] = play.Target,
            ["predictedPerHit"] = play.Predicted?.DamageByTarget,
            ["predictedHits"] = play.Predicted?.Hits,
            ["predictedApplies"] = play.Predicted?.Applies,
            ["actualHits"] = play.Hits,
            ["actualPowers"] = play.Powers
        };
        Append("combat-trace.jsonl", JsonSerializer.Serialize(line) + "\n");
    }

    private static void EnsureWriter() {
        if (Interlocked.Exchange(ref writerStarted, 1) != 0) return;
        var thread = new Thread(() => {
            foreach (var op in WriteQueue.GetConsumingEnumerable()) {
                try {
                    System.IO.Directory.CreateDirectory(Directory);
                    string path = Path.Combine(Directory, op.FileName);
                    if (op.Append) File.AppendAllText(path, op.Content);
                    else File.WriteAllText(path, op.Content);
                } catch (Exception ex) {
                    Diagnostics.Warn("combatTrace.write", ex);
                }
            }
        }) { Name = "Spire Visor combat trace writer", IsBackground = true };
        thread.Start();
    }

    private static void WriteAudit() {
        var rows = CardEffectReader.AuditAllCards();
        Enqueue(new WriteOp("card-effects-audit.json",
            JsonSerializer.Serialize(rows, new JsonSerializerOptions { WriteIndented = true }), Append: false));
    }

    private static void Append(string name, string text) =>
        Enqueue(new WriteOp(name, text, Append: true));

    private static void Enqueue(WriteOp op) {
        EnsureWriter();
        WriteQueue.TryAdd(op);
    }
}
