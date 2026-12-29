#!/usr/bin/env python3
"""Paired benchmark: which levels does each solver variant solve?

  ./bench.py run  OUT.tsv PACK.txt... [-v NAME='COMMAND']... [-t SECS] [-c N] [-e K]
  ./bench.py show OUT.tsv [-t SECS]

A variant is a command that takes a level file, e.g.
  -v base='env PO_NODS=1 target/release/sokoban-solver' -v new=target/release/sokoban-solver
Variants run back to back on each level, so load on the machine hits them
alike. -e K takes every K-th level only (a quick screen). Levels where they disagree are then run -c more times (default 2);
`show` counts a level as solved when most of its runs solved it. Finished
runs are kept in OUT.tsv, so an interrupted benchmark resumes. Every run is
memory-capped. A run without a result line is recorded as ERROR.

For Large Test Suite packs, `show` adds what soksolv and Festival solve within
the same time limit (published times: 8 fast cores and 15 GB, so a yardstick,
not a race).
"""
import argparse, collections, csv, pathlib, re, shlex, subprocess

RIVALS = pathlib.Path(__file__).parent / "levels/lts/rivals.tsv"  # see levels/fetch-lts.sh

def load(path):
    runs = collections.defaultdict(list)  # (pack, level, variant) -> [(outcome, secs, winner)]
    if path.exists():
        for line in path.read_text().splitlines():
            variant, pack, level, outcome, secs, winner = line.split("\t")
            runs[pack, int(level), variant].append((outcome, float(secs), winner))
    return runs

def solve(command, pack, level, secs):
    """One run: (outcome, seconds, winner), or None past the last level."""
    cap = ["systemd-run", "--user", "--scope", "-q", "-p", "MemoryMax=3G", "-p", "MemorySwapMax=0"]
    args = [pack, "--level", str(level), "--time-limit", str(secs), "--memory-limit", "2.5"]
    try:
        done = subprocess.run(cap + shlex.split(command) + args, capture_output=True, text=True, timeout=4 * secs + 60)
    except subprocess.TimeoutExpired:
        return "OVERRUN", 4 * secs + 60, "-"
    if "0/0 solved" in done.stdout:
        return None
    if "soundness bug" in done.stderr:
        print(f"SOUNDNESS {pack} {level}: {done.stderr.strip()}", flush=True)
    m = re.search(r"^level .*: solved .* nodes +([\d.]+)(ns|µs|ms|s) +\[(.*)\]", done.stdout, re.M)
    if m:
        return "solved", float(m[1]) * {"ns": 1e-9, "µs": 1e-6, "ms": 1e-3, "s": 1}[m[2]], m[3]
    m = re.search(r": (TIMEOUT|UNSOLVABLE) \(.*, ", done.stdout)
    return (m[1] if m else "ERROR"), float(secs), "-"

def run(args):
    out = pathlib.Path(args.out)
    variants = dict(v.split("=", 1) for v in args.variant or ["new=target/release/sokoban-solver"])
    runs = load(out)
    def ensure(pack, level, count):
        for name, command in variants.items():
            key = pathlib.Path(pack).stem, level, name
            while len(runs[key]) < count:
                result = solve(command, pack, level, args.time)
                if result is None:
                    return False
                runs[key].append(result)
                with out.open("a") as f:
                    print(name, *key[:2], result[0], f"{result[1]:.4f}", result[2], sep="\t", file=f)
        return True
    for pack in args.packs:
        level = args.every
        while ensure(pack, level, 1):
            level += args.every
        for n in range(args.every, level, args.every):
            if len({runs[pathlib.Path(pack).stem, n, v][0][0] == "solved" for v in variants}) > 1:
                ensure(pack, n, 1 + args.confirm)
    show(args)

def show(args):
    runs = load(pathlib.Path(args.out))
    variants = list(dict.fromkeys(k[2] for k in runs))
    if RIVALS.exists():
        for row in csv.DictReader(RIVALS.open(), delimiter="\t"):
            key = pathlib.Path(row["file"]).stem, int(row["level"])
            if row["suite"] == "LTS" and any((*key, v) in runs for v in variants):
                for rival in ("soksolv", "festival"):
                    in_time = row[rival + "_solved"] == "yes" and float(row[rival + "_time_s"]) <= args.time
                    runs[(*key, rival)] = [("solved" if in_time else "TIMEOUT", 0, "-")]
        if any(k[2] == "soksolv" for k in runs):
            variants += ["soksolv", "festival"]
    solved = lambda k: 2 * sum(o == "solved" for o, _, _ in runs.get(k, [])) > len(runs.get(k, []))
    print(f"{'pack':<34}{'levels':>7}" + "".join(f"{v:>12}" for v in variants))
    total = collections.Counter()
    for pack in dict.fromkeys(k[0] for k in runs):
        levels = sorted({k[1] for k in runs if k[0] == pack})
        won = {v: {n for n in levels if solved((pack, n, v))} for v in variants}
        total.update({v: len(won[v]) for v in variants}, levels=len(levels))
        print(f"{pack:<34}{len(levels):>7}" + "".join(f"{len(won[v]):>12}" for v in variants))
        for v in variants[1:]:
            gained, lost = sorted(won[v] - won[variants[0]]), sorted(won[variants[0]] - won[v])
            if gained or lost:
                print(f"    {v} vs {variants[0]}: gained {gained} lost {lost}")
    print(f"{'total':<34}{total['levels']:>7}" + "".join(f"{total[v]:>12}" for v in variants))
    for v in variants:
        if v in ("soksolv", "festival"):
            continue
        winners = collections.Counter(w for k, r in runs.items() if k[2] == v for o, _, w in r[:1] if o == "solved")
        odd = [(k[0], k[1], o) for k, r in runs.items() if k[2] == v for o, _, _ in r if o in ("ERROR", "OVERRUN", "UNSOLVABLE")]
        print(f"{v}: won by {dict(winners.most_common())}" + (f"; CHECK {odd}" if odd else ""))

p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
p.add_argument("action", choices=["run", "show"])
p.add_argument("out")
p.add_argument("packs", nargs="*")
p.add_argument("-v", "--variant", action="append")
p.add_argument("-t", "--time", type=int, default=10)
p.add_argument("-e", "--every", type=int, default=1)
p.add_argument("-c", "--confirm", type=int, default=2)
args = p.parse_args()
{"run": run, "show": show}[args.action](args)
