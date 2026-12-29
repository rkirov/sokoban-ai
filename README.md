# sokoban-solver

A Sokoban solver in Rust. It races several complementary searches,
among them a feature-space search (after Festival's FESS) over macro moves,
guided by packing plans computed backward from the goal, with a stack of provably sound deadlock detectors. Every technique here was
re-derived from first principles, measured on real levels, and kept only if
it helped; several that did not are listed at the end.

An illustrated guide to how the solver works, with diagrams and links into
the code: [Sokoban Solver Field Notes](https://rkirov.github.io/sokoban-ai/)
(`docs/index.html`).

## Usage

```
cargo build --release
./target/release/sokoban-solver levels/microban1.txt                  # solve all levels (portfolio)
./target/release/sokoban-solver levels/microban1.txt --level 42      # one level
./target/release/sokoban-solver levels/xsokoban.txt --time-limit 60  # per-level budget (seconds)
./target/release/sokoban-solver f.txt --portfolio optimal+cells,fess,backward-greedy # choose the racing strategies
./target/release/sokoban-solver f.txt --mode optimal                 # push-optimal A* only
./target/release/sokoban-solver f.txt --mode fess                    # feature-space search only
./target/release/sokoban-solver f.txt --mode backward                # pull search from the goal
./target/release/sokoban-solver f.txt --memory-limit 2               # GB (default: half of RAM)
./target/release/sokoban-solver f.txt --solutions out.sok --quiet    # write LURD solutions
./target/release/sokoban-solver f.txt --show-plan                    # print packing plans (diagnostic)
./target/release/sokoban-solver f.txt --yass-order                   # print YASS's packing order (x y phase parking home)
```

Every solution is reconstructed into a LURD move string and replayed
against the original level text before it is reported.

## How it works

### Portfolio (`main.rs`)

Four threads race; the first *solution* stops the others. By default:

1. Push-optimal A\* for 2 s (reported solutions are optimal when it
   finishes first), then greedy backward search over feature cells. A\*
   rarely solves a level later than that.
2. FESS.
3. Greedy backward (pull) search from a single queue.
4. The packing-order search for 5 s, then greedy backward search over
   feature cells with macro pulls (one box pulled any distance).

The three backward searches solve different levels. The portfolio was chosen
by measuring each strategy's *unique* solves and then head-to-head on every
pack.

An "unsolvable" verdict only ends the thread that reached it: solutions are
verified by replay, verdicts are not, so one unsound strategy cannot stop
the rest. A solution found after another thread claimed "unsolvable" is
reported as a soundness bug. A memory watchdog polls the process's resident
memory and stops the searches (reported as a timeout) at the limit.

### Where searches meet (`meeting.rs`)

FESS and the backward searches post every position they expand in a shared
table. A position posted from both sides solves the level: the forward path
to it, then the backward path from it. Neither side aims for the other, but
both run anyway, so a meeting costs one table insert per expansion.

### Packing-order search (`posearch.rs`, `yassorder.rs`)

YASS's forward search, re-derived and diff-tested against an instrumented
YASS build expansion by expansion. `yassorder.rs` computes YASS's packing
order: put a box on every goal and peel them off backward, phase by phase,
each to an unused start square, parking boxes that can only move in a small
area on far squares (a parking square is a temporary target, filled before
its goal and left again later). Its output matches YASS's exactly on every
level both finish (XSokoban 86/86, SokHard 143/143). YASS only uses an order
when at least 9 goals form connected groups; elsewhere the search steps
aside, or follows our own relaxed plan (`retro.rs`) if that finds one.

The search scores a child by the pushed box's own distance to the nearest
open target of the current phase (weight 2), minus 2 per target the push
approaches and 32 per filled target; an approaching push is refunded one
push later, so marching a box home lowers the score every push. A child no
worse than its parent and the best open entry is expanded at once, inside
the generation loop. Leaving a target of an earlier phase sets the phase
back. Details that mattered, each found by the diff test: targets used in
two phases, a penalty for boxes frozen on a later phase's goal, shorter
paths taking over unexpanded duplicates, YASS's generation order, YASS's
recursive corral pruning (`yasscorral.rs`: an unreachable area reached by a
push is examined as a corral of its own, adopted if it stands alone,
combined otherwise; corral pushes keep the parent's score), and tunnel
pushes (after a box enters a one-wide passage only it moves next).

It also learns dead corrals: if a corral's boxes alone, with every other
box removed, can never all stand on goals (a box leaving the corral counts
as escaped — an optimistic relaxation, so a "no" is a proof), they are kept
as a pattern and every later push that completes the pattern with the
player shut out is cut. Removing boxes never makes a position harder, so
the pattern holds in any position. This is YASS's dynamic deadlock-set idea;
ablating YASS showed its learned and precalculated sets matter on different
levels (#28 needs both, #31 the learned ones, #11 the precalculated ones).

The precalculated sets are in `yassdeadsets.rs`: "at most k boxes may stand
on these squares", some only while the player is outside. Each set is proved
on its own, so generation can stop at its time limit and keep what it has.

It solves XSokoban 50, 66, 69, 85 and Sasquatch 36 within 5 s; given a 5 s
slice it costs nothing elsewhere.

### Feature-space search over macro moves (`fess.rs`, `macros.rs`)

Best-first search orders positions by an estimate of remaining work, which
is uninformative for rearrangement puzzles. FESS instead projects positions
onto a small feature space — (boxes packed per the plan, free-space
regions) — and cycles over occupied cells, expanding one move per cell per
visit, so progress in any feature earns its own share of effort. Within a
cell, moves are taken by accumulated weight: advisor moves (the best move
that packs a box, merges free regions, or reduces the number of boxes
standing in other boxes' way) cost 0, others 1. Moves in a cell are grouped by
line of play (the first move from the start position on their path) and
the lines are served round-robin, so a line that reaches a cell late is
not starved by the descendants of an earlier one.

Moves are **macro moves**: one box pushed any number of times while the
player walks freely. Per box, a breadth-first search over (box square,
player side); which sides the player can walk between while the box sits on
a square comes from one depth-first search (articulation points) per box,
and so does each move's free-region count — O(squares) per box instead of a
flood fill per reached square. A brute-force property test pins both.

### Packing plans (`packing.rs`, `retro.rs`)

*In which order must the goals be filled?* Backward from the solved
position, the goal filled last must be one whose box can still be pulled
out to where some box starts, with every other goal full. Removal is
monotone, so peeling off every removable box in rounds gives a layering
without search; it is computed per cluster of adjacent goals. For small
clusters the plan keeps the exact set of *consistent* fillings (those from
which the cluster can still be completed), found by the same retrograde
removal.

Orders cannot express **parking** — a box pushed out of a goal area into a
niche and brought back later (XSokoban #44). A relaxed backward solve
(pull boxes from the goals with macro pulls; a box that reaches a start
square disappears; other boxes are ignored) yields a step-by-step plan in
milliseconds; on levels whose plan parks boxes, FESS measures progress along
that plan instead.

### Deadlock detection (all sound)

- *Dead squares* (`level.rs`): squares from which no goal is reachable.
- *Freeze deadlocks* (`deadlock.rs`): boxes that can never move again.
- *Frozen boxes as walls* (`deadlock.rs`): a box frozen on a goal is a wall
  for every other box; distances recomputed with those walls prove "all but
  one packed, the last goal sealed off" positions dead and strengthen the
  A\* lower bound. Tables are cached per frozen set.
- *Small box-set tables* (`deadsets.rs`): for every pair (and, on small
  levels, triple) of box squares and player region, whether those boxes
  alone can still be finished — exact, by retrograde search from the goals.
  Removing boxes only makes a position easier, so a dead set is dead in any
  position. The mirror image (seeded from start squares, expanded by pushes)
  prunes the backward searches. Checked against exhaustive search and
  against real solutions in both directions.
- *PI-corrals and corral mini-search* (`corral.rs`).
- *Grown corrals* (`growcorral.rs`, re-derived from YASS): when no corral
  passes the PI test, grow one — merge the unreachable areas its pushes
  need and let movable boxes that block the player's pushing square join —
  and generate only its pushes. Optimal push counts unchanged on Microban;
  SokHard 153–154 → 158.
- *Gate pushes* (`level.rs`): after a box is pushed onto a non-goal square
  that (with walls alone) cuts the pushing side off from the box's other
  sides, only the forward push of that box is generated.

### Other searches

`solver.rs`: A\* over pushes with the min-cost matching lower bound
(incremental Hungarian, `matching.rs`), and the backward (pull) search,
optimal, weighted or greedy.

A greedy search spends all its effort on a plateau, where the estimate stops
improving. With feature cells (`CellQueues`) the backward search keeps one
queue per (boxes home, free-space regions) and serves the queues in turn, the
idea FESS uses forward. It works as an addition, not a replacement: the
single-queue search solves other levels, so both run.

## Benchmarks

Per-level time limit 10 s, 4-core machine, full default portfolio.

The [Large Test Suite](https://sourceforge.net/projects/sokoban-solver-statistics/) has 3,272 levels in 20 packs.
Full run of December 2026, one level at a time:

| Pack | Levels | This solver | soksolv* | Festival* |
|------|--------|-------------|----------|-----------|
| **Whole suite** | 3,272 | **2,799** | 3,074 | 2,864 |
| Sven | 1,623 | **1,331** | 1,515 | 1,387 |
| SokHard | 163 | **158** | 157 | 146 |
| SokEvo | 107 | **107** | 107 | 107 |
| Grigr2001 | 100 | **94** | 98 | 96 |
| XSokoban | 90 | **75** | 89 | 88 |
| Holland | 81 | **63** | 72 | 65 |
| Sasquatch (first pack) | 50 | **36** | 47 | 40 |
| Sasquatch II–VII | 300 | **181** | 234 | 181 |
| Other packs | 758 | **754** | 755 | 754 |

\* Solved within 10 s according to the per-level times published by
[soksolv](https://github.com/healeycodes/soksolv), measured on 8 faster cores,
so a yardstick rather than a direct comparison.

Microban I–IV: 491 of 493. YASS 2.153, built from source and run
single-threaded on the same machine as this solver, solves 477 of those and
117 of SokHard.

soksolv is clearly ahead overall. Scores vary by a few levels between runs.
To repeat the run, `levels/fetch-lts.sh` downloads the suite (it is
copyrighted, so not included here) and `bench.py` runs and compares builds.

## Open problems and next steps

- **Small open levels** (Sven): most of the gap to soksolv and Festival is
  here. Many misses have only 12–17 boxes and take the others a second or
  less, so ordering, not speed, is what is missing.
- **More meetings**: most levels gained by the feature cells are solved by a
  forward and a backward search meeting. Neither side aims for the other yet.
- **Large levels** (XSokoban 75/90, Holland 63/81): not time-bound — a 60 s
  run solved only 4 of XSokoban's then 23 misses. FESS's best positions on the
  misses are provably dead (all but 2–4 boxes packed in a way that cannot
  be completed), so the lever is recognising those dead ends early:
  deadlock patterns learned from stalled positions (proofs currently cost
  2–30 s, too slow at 10 s), and FESS features beyond packing, regions and
  hotspots.
- **Dense levels** (Sasquatch 36/50, SokHard misses): mostly time-bound —
  most SokHard misses solve within 60 s, largely by the backward threads —
  so backward-search speed keeps paying off.
- **Reinforcement learning** only after the classical techniques are
  exhausted, and only as an advisor inside FESS (never a pruner).

## Experiments

Every technique tried — kept or not — with its reasoning and measurement is
in [EXPERIMENTS.md](EXPERIMENTS.md).

## Lessons encoded in the code

- The freeze checker's treat-as-wall marks must be scoped to the recursion
  path; stale marks cause false deadlocks.
- Single-row re-augmentation of a rectangular Hungarian problem is *not*
  sound without square padding; a property test pins this.
- Naive tunnel macros are **unsound**: a box may need to park inside a
  tunnel to vacate a square for the player (microban1 #10; regression test).
  The gate-push rule is sound because it depends on the position alone.
- Board symmetries preserve walls and goals but not start squares: the
  backward search must not merge mirror-image states.
- A corral verdict must be cached per corral *region*: one fence can enclose
  several regions with different verdicts.
- A packed-box feature must count a goal only once the goals behind it are
  full, per goal cluster; and "a box can leave the goal area" must mean it
  can reach a start square, not merely a non-goal square (XSokoban #44).
- Unreachable `*` squares are decorative and must be dropped, not rejected
  (microban1 #155). The verifier must pad ragged rows like the board builder.
