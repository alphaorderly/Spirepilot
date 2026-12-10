using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using HarmonyLib;
using MegaCrit.Sts2.Core.Models;
using MegaCrit.Sts2.Core.Runs;
using SpireAdvisor.Advisor;
using SpireAdvisor.Decisions;
using SpireAdvisor.Game;
using SpireHost.Driver;
using SpireHost.Obs.Vocab;

namespace SpireVisorBridge;

/// <summary>
/// Read-only, lazily-activated SpireNet observation encoder host inside SpireVisorBridge.
///
/// Defensive guarantees:
/// - Completely dormant (zero scanning, zero Harmony overhead) while `Spire Mentor` is selected.
/// - Uses unique Harmony IDs (`com.spirevisor.bridge.spirenet.*`) and detects simultaneous `SpireAdvisor` installs.
/// - Loads `fair-localization-eng.json` via `FrameSource` so Korean game locales encode cleanly.
/// - Replicates SpireAdvisor's battle-tested stateful sync (`ContentHash` dedup, `MapPeek`, `UiConfirmOnly`,
///   `ResolvePrevious` + `InputLog` + `SelectionStep`, dynamic `reset_flags`, `Templates.ClearCache()` on new run).
/// - Pushes binary OBS frames ONLY over the dedicated TCP `spirenet_obs` side-channel when `decisionHash` changes
///   (never touches `bridge-v1.json`).
/// </summary>
internal static class SpireNetObsHost {
    private const string InputLogHarmonyId = "com.spirevisor.bridge.spirenet.inputlog";

    private static FrameSource? frames;
    private static Scanner? scanner;
    private static Harmony? inputHarmony;
    private static bool hooksInstalled;
    private static bool spireadvisorDetected;
    private static string loadedVocabDir = "";
    private static long nextInitRetryAt;

    private static ulong lastHash;
    private static string lastSentState = "";
    private static string lastSentScreen = "";
    private static int lastMappedKeyCount = -1;
    private static int lastEpisode = -1;
    private static int step;
    private static int autoSteps;
    private static bool skipNextStepIncrement;

    private static readonly List<LegalAction> asked = new(32);
    private static DecisionKind askedKind;
    private static CardSelectBuilder? askedSelection;
    private static int[] askedPicked = Array.Empty<int>();
    private static bool askedOpen;
    private static ulong askedHash;
    private static int askedStep = -1;
    private static int prevAction = -1;
    private static int prevStepId = -1;
    private static bool shownMapPeek;
    private static ScanState shownState;

    private static bool IsSpireNetSelected(HudChannel hud) =>
        string.Equals(hud.Settings?.RlEngine, "spirenet", StringComparison.OrdinalIgnoreCase);

    public static void OnSample(Fields frame, string session, string gameVersion, Publisher publisher) {
        if (!IsSpireNetSelected(publisher.Hud)) {
            return;
        }

        try {
            if (!EnsureInitialized(publisher.Hud.Settings?.SpirenetVocabDir, gameVersion)) {
                return;
            }
            if (frames == null || scanner == null) {
                return;
            }

            if (publisher.Hud.Settings?.SpirenetResetFlags is int wantRf && wantRf > 0
                && wantRf != frames.CurrentResetFlags) {
                if (frames.SetResetFlags(wantRf)) {
                    lastHash = 0;
                    askedOpen = false;
                    askedHash = 0;
                    askedStep = -1;
                    prevAction = -1;
                    prevStepId = -1;
                    shownMapPeek = false;
                    if (shownState == ScanState.Ask && step > 0) {
                        skipNextStepIncrement = true;
                    }
                }
            }

            ScanResult r = scanner.Scan();
            if (r.State is ScanState.NoRun or ScanState.Multiplayer) {
                ResetRunState();
                shownState = r.State;
                string stateTag = r.State == ScanState.Multiplayer ? "multiplayer" : "no_run";
                if (lastSentState != stateTag) {
                    lastSentState = stateTag;
                    publisher.OfferSpireNetObs(new Fields {
                        ["session"] = session,
                        ["screen"] = frame.GetValueOrDefault("screen") as string ?? "idle",
                        ["state"] = stateTag,
                        ["game"] = "",
                        ["decisionHash"] = 0UL,
                        ["prevAction"] = -1,
                        ["prevStepId"] = -1,
                        ["peek"] = true,
                        ["resetFlags"] = frames.CurrentResetFlags,
                        ["multiplayer"] = r.State == ScanState.Multiplayer,
                        ["spireadvisorConflict"] = spireadvisorDetected,
                        ["versionWarning"] = frames.VersionWarning,
                        ["obsB64"] = "",
                        ["actions"] = Array.Empty<Fields>(),
                    });
                }
                return;
            }

            if (r.State == ScanState.Busy) {
                return;
            }

            Decision d = r.Decision;
            int episode = scanner.Episode;
            if (episode != lastEpisode) {
                lastEpisode = episode;
                ResetRunState();
                try { DrawKnowledgeTracker.ResetTransientState(); } catch (Exception) { }
            }

            bool isMapPeek = r.State == ScanState.Ask
                && d.Kind == DecisionKind.Map
                && (r.MapPeek || (askedOpen && askedKind != DecisionKind.Map && InputLog.Events.Count == 0));

            string currentScreen = frame.GetValueOrDefault("screen") as string ?? "";
            // Do not advance a Shop decision while the merchant rug is closed (`screen == "idle"`):
            // Rust ignores idle packets, which would otherwise burn `advanceAsk` and force a stale
            // `peek = true` inference once the player opens the inventory.
            if (d.Kind == DecisionKind.Shop && currentScreen == "idle") {
                return;
            }
            string langSetting = publisher.Hud.Settings?.Language
                ?? (frame.GetValueOrDefault("language") as string ?? "ko");
            Labels.Detect(langSetting);

            int encodedStep = (skipNextStepIncrement && r.State == ScanState.Ask && !isMapPeek && step > 0)
                ? step
                : step + 1;

            byte[] obsBytes = frames.Encode(d, episode, encodedStep, autoSteps);
            ulong hash = FrameSource.ContentHash(obsBytes);
            string nextStateStr = r.State == ScanState.Ask ? "ask" : "auto";
            bool sameObs = hash == lastHash && lastSentState == nextStateStr;

            if (sameObs) {
                if (askedOpen && shownState == ScanState.Ask && !shownMapPeek && InputLog.Events.Count > 0) {
                    InputLog.PruneUnmatched(asked);
                }
                // Re-emit with fresh UI action mappings if the bridge screen just transitioned
                // (e.g. "idle" -> "event"/"reward"/"combat") or newly bound option keys appeared.
                var remapped = currentScreen != lastSentScreen || (lastMappedKeyCount == 0 && currentScreen != "idle")
                    ? SpireNetActionMapper.MapActions(d, frame)
                    : null;
                int mappedCount = remapped != null ? CountMappedKeys(remapped) : lastMappedKeyCount;
                if (remapped == null || (currentScreen == lastSentScreen && mappedCount <= lastMappedKeyCount)) {
                    return;
                }
                if (askedOpen && askedStep > 0 && encodedStep != askedStep) {
                    obsBytes = frames.Encode(d, episode, askedStep, autoSteps);
                }
                lastSentScreen = currentScreen;
                lastMappedKeyCount = mappedCount;
                publisher.OfferSpireNetObs(new Fields {
                    ["session"] = session,
                    ["screen"] = currentScreen,
                    ["state"] = nextStateStr,
                    ["game"] = session + "-" + episode,
                    ["decisionHash"] = hash,
                    ["prevAction"] = -1,
                    ["prevStepId"] = -1,
                    ["peek"] = true,
                    ["resetFlags"] = frames.CurrentResetFlags,
                    ["gameMode"] = CurrentRunGameMode(),
                    ["character"] = CurrentRunCharacterId(),
                    ["isCombat"] = d.Kind == DecisionKind.Combat,
                    ["multiplayer"] = false,
                    ["spireadvisorConflict"] = spireadvisorDetected,
                    ["versionWarning"] = frames.VersionWarning,
                    ["obsB64"] = Convert.ToBase64String(obsBytes),
                    ["actions"] = remapped,
                });
                return;
            }

            bool uiConfirmHold = r.State == ScanState.Auto && r.UiOnly;
            bool returnToAsked = r.State == ScanState.Ask && !isMapPeek && askedOpen
                && hash == askedHash && InputLog.Events.Count == 0;
            bool holdAsked = uiConfirmHold || isMapPeek || returnToAsked;
            if (returnToAsked && askedStep > 0 && encodedStep != askedStep) {
                obsBytes = frames.Encode(d, episode, askedStep, autoSteps);
            }

            lastHash = hash;
            if (!holdAsked) {
                ResolvePrevious(r);
            }

            shownState = r.State;
            shownMapPeek = isMapPeek;

            bool advanceAsk = r.State == ScanState.Ask && !isMapPeek && !returnToAsked;
            int sendPrevAction = -1;
            int sendPrevStepId = -1;
            bool sendPeek = true;

            if (advanceAsk) {
                if (skipNextStepIncrement && step > 0) {
                    skipNextStepIncrement = false;
                } else {
                    step++;
                    skipNextStepIncrement = false;
                }
                sendPrevAction = prevAction;
                sendPrevStepId = prevStepId;
                sendPeek = false;
                autoSteps = 0;

                asked.Clear();
                asked.AddRange(d.Actions);
                askedKind = d.Kind;
                askedSelection = r.Selection;
                askedPicked = r.Selection != null
                    ? (int[])r.Selection.Context.OptionPicked.Clone()
                    : Array.Empty<int>();
                askedHash = hash;
                askedStep = step;
                askedOpen = true;
                prevAction = -1;
                prevStepId = -1;
            } else {
                if (r.State == ScanState.Auto && !r.UiOnly) {
                    autoSteps++;
                }
            }

            string stateStr = nextStateStr;
            lastSentState = stateStr;
            lastSentScreen = currentScreen;
            string runGameMode = CurrentRunGameMode();
            string runChar = CurrentRunCharacterId();
            var mappedActions = SpireNetActionMapper.MapActions(d, frame);
            lastMappedKeyCount = CountMappedKeys(mappedActions);

            publisher.OfferSpireNetObs(new Fields {
                ["session"] = session,
                ["screen"] = currentScreen,
                ["state"] = stateStr,
                ["game"] = session + "-" + episode,
                ["decisionHash"] = hash,
                ["prevAction"] = sendPrevAction,
                ["prevStepId"] = sendPrevStepId,
                ["peek"] = sendPeek,
                ["resetFlags"] = frames.CurrentResetFlags,
                ["gameMode"] = runGameMode,
                ["character"] = runChar,
                ["isCombat"] = d.Kind == DecisionKind.Combat,
                ["multiplayer"] = false,
                ["spireadvisorConflict"] = spireadvisorDetected,
                ["versionWarning"] = frames.VersionWarning,
                ["obsB64"] = Convert.ToBase64String(obsBytes),
                ["actions"] = mappedActions,
            });
        } catch (Exception ex) {
            Diagnostics.Warn("spirenet.obs", ex.ToString());
        }
    }

    private static bool EnsureInitialized(string? settingsVocabDir, string gameVersion) {
        string? vocabDir = ResolveVocabDir(settingsVocabDir);
        if (string.IsNullOrEmpty(vocabDir)) {
            return false;
        }
        if (frames != null && scanner != null && string.Equals(loadedVocabDir, vocabDir, StringComparison.OrdinalIgnoreCase)) {
            return true;
        }
        long now = Environment.TickCount64;
        if (now < nextInitRetryAt) {
            return false;
        }
        nextInitRetryAt = now + 4000;

        try {
            spireadvisorDetected = AppDomain.CurrentDomain
                .GetAssemblies()
                .Any(a => string.Equals(a.GetName().Name, "SpireAdvisor", StringComparison.OrdinalIgnoreCase));

            if (!hooksInstalled) {
                SpireVisorRunContextBridge.Provider = fromHook => scanner?.EnsureRunContext(fromHook);
                inputHarmony = new Harmony(InputLogHarmonyId);
                DrawKnowledgeTracker.Install(inputHarmony);
                SelectionCapture.Install(inputHarmony);
                IntentTracker.Install(inputHarmony);
                PreviewCloneGuard.Install(inputHarmony);
                AsyncActivityTracker.Install(inputHarmony);
                InputLog.Install(inputHarmony);
                hooksInstalled = true;
            }

            var newFrames = new FrameSource(vocabDir, gameVersion);
            var newScanner = new Scanner(newFrames);

            frames = newFrames;
            scanner = newScanner;
            loadedVocabDir = vocabDir;
            ResetRunState();
            return true;
        } catch (Exception ex) {
            Diagnostics.Warn("spirenet.init", ex);
            return false;
        }
    }

    private static string? ResolveVocabDir(string? settingsVocabDir) {
        var candidates = new List<string>();
        if (!string.IsNullOrWhiteSpace(settingsVocabDir)) {
            candidates.Add(settingsVocabDir);
        }
        string? asmDir = Path.GetDirectoryName(typeof(SpireNetObsHost).Assembly.Location);
        if (!string.IsNullOrEmpty(asmDir)) {
            candidates.Add(Path.Combine(asmDir, "vocab"));
        }
        candidates.Add(Path.Combine(BridgePaths.Directory, "spirenet-vocab"));
        foreach (string dir in candidates) {
            if (File.Exists(Path.Combine(dir, "vocab.json"))
                && File.Exists(Path.Combine(dir, "catalog.json"))) {
                return dir;
            }
        }
        return null;
    }

    private static string CurrentRunGameMode() {
        try {
            RunState? state = RunManager.Instance?.DebugOnlyGetState();
            if (state == null) return "";
            return state.GameMode == GameMode.Dread ? "DREAD" : "STANDARD";
        } catch (Exception) {
            return "";
        }
    }

    private static string CurrentRunCharacterId() {
        try {
            RunState? state = RunManager.Instance?.DebugOnlyGetState();
            if (state == null || state.Players.Count == 0) return "";
            return Labels.NormalizeCharacterId(state.Players[0].Character?.Id.Entry ?? "");
        } catch (Exception) {
            return "";
        }
    }

    private static int CountMappedKeys(List<Fields> actions) {
        int count = 0;
        for (int i = 0; i < actions.Count; i++) {
            if (actions[i].GetValueOrDefault("key") is string k && k.Length > 0) count++;
        }
        return count;
    }

    private static void ResetRunState() {
        lastHash = 0;
        lastSentState = "";
        lastSentScreen = "";
        lastMappedKeyCount = -1;
        asked.Clear();
        askedOpen = false;
        askedHash = 0;
        askedStep = -1;
        askedSelection = null;
        askedPicked = Array.Empty<int>();
        prevAction = -1;
        prevStepId = -1;
        shownMapPeek = false;
        step = 0;
        autoSteps = 0;
        skipNextStepIncrement = false;
        InputLog.Events.Clear();
    }

    private static void ResolvePrevious(ScanResult now) {
        if (!askedOpen) {
            InputLog.Events.Clear();
            return;
        }
        int resolvedStep = askedStep;
        askedOpen = false;
        askedHash = 0;
        askedStep = -1;
        int action = askedKind == DecisionKind.CardSelect && askedSelection != null
            ? SelectionStep(now)
            : InputLog.Match(asked, InputLog.Events);
        InputLog.Events.Clear();
        prevAction = action;
        prevStepId = action >= 0 ? resolvedStep : -1;
    }

    private static int SelectionStep(ScanResult now) {
        CardSelectBuilder sel = askedSelection!;
        if (now.Selection != null && ReferenceEquals(now.Selection.Prompt, sel.Prompt)) {
            int[] picked = now.Selection.Context.OptionPicked;
            int changed = -1;
            for (int i = 0; i < picked.Length && i < askedPicked.Length; i++) {
                int diff = picked[i] - askedPicked[i];
                if (diff == 0) continue;
                if (diff != 1 || changed >= 0) return -1;
                changed = i;
            }
            return changed < 0 ? -1 : FindAsked(Verb.SelectCard, changed);
        }
        if (sel.Prompt.Task == null || !sel.Prompt.Task.IsCompletedSuccessfully) {
            return -1;
        }
        int before = 0;
        foreach (int c in askedPicked) before += c;
        object? result = sel.Prompt.Task.GetType().GetProperty("Result")?.GetValue(sel.Prompt.Task);
        var finalCards = result switch {
            CardModel one => new List<CardModel> { one },
            IEnumerable<CardModel> many => new List<CardModel>(many),
            _ => new List<CardModel>(),
        };
        if (finalCards.Count == 0) {
            int skip = FindAsked(Verb.Skip, -1);
            return skip >= 0 ? skip : FindAsked(Verb.Cancel, -1);
        }
        if (finalCards.Count == before) {
            return FindAsked(Verb.ConfirmSelection, -1);
        }
        if (finalCards.Count == before + 1) {
            foreach (CardModel c in finalCards) {
                int o = sel.OrdinalOf(c);
                if (o >= 0 && o < askedPicked.Length && askedPicked[o] < CountIn(finalCards, sel, o)) {
                    return FindAsked(Verb.SelectCard, o);
                }
            }
        }
        return -1;
    }

    private static int CountIn(List<CardModel> cards, CardSelectBuilder sel, int ordinal) {
        int n = 0;
        foreach (CardModel c in cards) {
            if (sel.OrdinalOf(c) == ordinal) n++;
        }
        return n;
    }

    private static int FindAsked(Verb verb, int sourceIndex) {
        for (int i = 0; i < asked.Count; i++) {
            if (asked[i].Verb == verb && (sourceIndex < 0 || asked[i].Source.Index == sourceIndex)) {
                return i;
            }
        }
        return -1;
    }

    public static void Dispose() {
        SpireVisorRunContextBridge.Provider = null;
        if (hooksInstalled) {
            try { DrawKnowledgeTracker.ResetTransientState(); } catch (Exception) { }
            try { SelectionCapture.Clear(); } catch (Exception) { }
            try { AsyncActivityTracker.Clear(); } catch (Exception) { }
            try { inputHarmony?.UnpatchAll(InputLogHarmonyId); } catch (Exception) { }
            try { new Harmony("com.spirevisor.bridge.spirenet.drawknowledge").UnpatchAll("com.spirevisor.bridge.spirenet.drawknowledge"); } catch (Exception) { }
            inputHarmony = null;
            hooksInstalled = false;
        }
        frames = null;
        scanner = null;
        loadedVocabDir = "";
        ResetRunState();
    }
}
