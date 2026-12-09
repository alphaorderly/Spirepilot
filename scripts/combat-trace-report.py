# /// script
# requires-python = ">=3.10"
# ///
"""Summarize the dev combat trace written by the SpireVisorBridge mod.

Enable tracing with `touch ~/.spire-visor/combat-trace.enabled`, play a few fights, then run
`uv run scripts/combat-trace-report.py`. Each card play in `combat-trace.jsonl` holds the per-hit damage
the coach predicted before the play and the damage/power entries the game recorded; this report lists the
plays where they disagree and the cards whose effects the IL scan could not place.
"""

from __future__ import annotations

import argparse
import json
import os
from collections import Counter, defaultdict
from pathlib import Path


def bridge_dir() -> Path:
    """Same directory resolution as the mod's Publisher."""
    env = os.environ.get("SPIRE_VISOR_BRIDGE_DIR") or os.environ.get("SPIREPILOT_BRIDGE_DIR")
    return Path(env) if env else Path.home() / ".spire-visor"


def damage_mismatches(play: dict) -> list[str]:
    """Compare predicted per-hit damage with each recorded hit (blocked + unblocked + overkill)."""
    predicted = play.get("predictedPerHit") or {}
    out = []
    for target, hits in (play.get("actualHits") or {}).items():
        if target not in predicted:
            out.append(f"{target}: no prediction, actual {[sum(h) for h in hits]}")
            continue
        expected = predicted[target]
        actual = [sum(h) for h in hits]
        # Only the first hit is comparable: later hits can change after reactive powers trigger.
        if actual and actual[0] != expected:
            out.append(f"{target}: predicted {expected}/hit, actual {actual}")
        hit_count = play.get("predictedHits") or 1
        if len(actual) not in (hit_count, 0) and actual[-1] > 0:
            out.append(f"{target}: predicted {hit_count} hits, actual {len(actual)}")
    return out


def power_mismatches(play: dict) -> list[str]:
    """Predicted applies that never showed up, and powers the play applied that were not predicted."""
    predicted = play.get("predictedApplies") or []
    actual = [p for p in play.get("actualPowers") or [] if p.get("byMe")]
    actual_ids = Counter(p["power"] for p in actual)
    out = []
    for apply in predicted:
        if actual_ids[apply["power"]] == 0 and not apply.get("conditional"):
            out.append(f"missing {apply['power']} x{apply['amount']} -> {apply['to']}")
    predicted_ids = {a["power"] for a in predicted}
    for power, count in actual_ids.items():
        if power not in predicted_ids:
            out.append(f"unpredicted {power} (x{count})")
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dir", type=Path, default=bridge_dir())
    parser.add_argument("--limit", type=int, default=40, help="max mismatching plays to print")
    args = parser.parse_args()

    trace = args.dir / "combat-trace.jsonl"
    plays = []
    if trace.exists():
        for line in trace.read_text(encoding="utf-8").splitlines():
            if line.strip():
                plays.append(json.loads(line))
    print(f"{len(plays)} traced plays in {trace}")

    by_card: dict[str, list[str]] = defaultdict(list)
    shown = 0
    for play in plays:
        problems = damage_mismatches(play) + power_mismatches(play)
        if not problems:
            continue
        by_card[play["card"]].extend(problems)
        if shown < args.limit:
            shown += 1
            print(f"- round {play.get('round')} {play['card']} -> {play.get('target') or '-'}")
            for problem in problems:
                print(f"    {problem}")
    clean = len(plays) - sum(1 for p in plays if damage_mismatches(p) or power_mismatches(p))
    print(f"\n{clean}/{len(plays)} plays matched; cards with mismatches: {len(by_card)}")
    for card, problems in sorted(by_card.items(), key=lambda kv: -len(kv[1]))[:20]:
        print(f"  {card}: {len(problems)}")

    audit = args.dir / "card-effects-audit.json"
    if audit.exists():
        rows = json.loads(audit.read_text(encoding="utf-8"))
        unknown = [(r["card"], a["power"]) for r in rows for a in r["applies"] if a["to"] in ("unknown", "other")]
        conditional = [(r["card"], a["power"]) for r in rows for a in r["applies"] if a["conditional"]]
        no_amount = [(r["card"], a["power"]) for r in rows for a in r["applies"] if not a.get("varAmount")]
        print(f"\nIL audit: {len(rows)} cards with effects")
        print(f"  receiver not placeable ({len(unknown)}): {unknown[:30]}")
        print(f"  conditional ({len(conditional)}): {conditional[:30]}")
        print(f"  amount not from DynamicVars ({len(no_amount)}): {no_amount[:30]}")


if __name__ == "__main__":
    main()
