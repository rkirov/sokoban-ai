//! End-to-end tests on small hand-written levels.

use crate::level::{parse_collection, Board};
use crate::solver::{solve, Mode, Options, Outcome};
use crate::verify::{pushes_to_moves, verify_lurd};

fn board(text: &str) -> (crate::level::Level, Board) {
    let levels = parse_collection(text);
    assert_eq!(levels.len(), 1, "expected exactly one level");
    let b = Board::from_level(&levels[0]).expect("parse");
    (levels[0].clone(), b)
}

/// Solve and fully verify; returns the push count.
fn solve_ok(text: &str, mode: Mode) -> usize {
    let (lvl, b) = board(text);
    let opts = Options { mode, ..Options::default() };
    match solve(&b, &opts) {
        Outcome::Solved { pushes, .. } => {
            let moves = pushes_to_moves(&b, &pushes).expect("reconstruction");
            let n = verify_lurd(&lvl, &moves).expect("replay");
            assert_eq!(n, pushes.len());
            pushes.len()
        }
        _ => panic!("expected solved"),
    }
}

fn unsolvable(text: &str) {
    let (_, b) = board(text);
    match solve(&b, &Options::default()) {
        Outcome::Unsolvable { .. } => {}
        Outcome::Solved { .. } => panic!("expected unsolvable, got a solution"),
        Outcome::Exhausted { .. } => panic!("expected unsolvable, hit limits"),
    }
}

#[test]
fn one_push() {
    assert_eq!(
        solve_ok(
            "#####\n\
             #@$.#\n\
             #####",
            Mode::OptimalPushes
        ),
        1
    );
}

#[test]
fn already_solved() {
    assert_eq!(
        solve_ok(
            "#####\n\
             #@* #\n\
             #####",
            Mode::OptimalPushes
        ),
        0
    );
}

#[test]
fn straight_line_optimal() {
    // Push one box three squares right.
    assert_eq!(
        solve_ok(
            "#######\n\
             #@$  .#\n\
             #######",
            Mode::OptimalPushes
        ),
        3
    );
}

#[test]
fn two_boxes() {
    // Two boxes in a row with open space above and below; the player must go
    // around to maneuver them onto the right-column goals.
    assert!(
        solve_ok(
            "########\n\
             #      #\n\
             #  @$$.#\n\
             #      #\n\
             #     .#\n\
             ########",
            Mode::OptimalPushes
        ) > 0
    );
}

#[test]
fn adjacent_boxes_against_wall_are_frozen() {
    // Both boxes hug the top wall and block each other: freeze deadlock from
    // the start, so the level is unsolvable.
    unsolvable(
        "########\n\
         #  @$$.#\n\
         #     .#\n\
         ########",
    );
}

#[test]
fn walk_around_needed() {
    // The player must walk around the box to push it left onto the goal.
    assert_eq!(
        solve_ok(
            "######\n\
             #    #\n\
             #.$@ #\n\
             #    #\n\
             ######",
            Mode::OptimalPushes
        ),
        1
    );
}

#[test]
fn corner_is_unsolvable() {
    // The only push jams the box into a corner; goal is elsewhere.
    unsolvable(
        "#####\n\
         #@$ #\n\
         ##. #\n\
         #####",
    );
}

#[test]
fn box_count_exceeds_goals_is_parse_error() {
    let levels = parse_collection(
        "#####\n\
         #@$$#\n\
         #.  #\n\
         #####",
    );
    assert!(Board::from_level(&levels[0]).is_err());
}

#[test]
fn freeze_deadlock_two_boxes_against_wall() {
    // Pushing either box up pins two boxes against the top wall off-goal:
    // the solver must find the alternate route or report unsolvable levels
    // correctly. This level IS solvable by pushing boxes sideways.
    assert!(
        solve_ok(
            "#######\n\
             #     #\n\
             # $$  #\n\
             # @ ..#\n\
             #######",
            Mode::OptimalPushes
        ) > 0
    );
}

#[test]
fn greedy_also_solves() {
    assert!(
        solve_ok(
            "########\n\
             #      #\n\
             #  @$$.#\n\
             #      #\n\
             #     .#\n\
             ########",
            Mode::Greedy
        ) > 0
    );
}

#[test]
fn microban_1_shape() {
    // Microban level 1 (known solvable).
    assert!(
        solve_ok(
            "####\n\
             # .#\n\
             #  ###\n\
             #*@  #\n\
             #  $ #\n\
             #  ###\n\
             ####",
            Mode::OptimalPushes
        ) > 0
    );
}

#[test]
fn tunnel_parking_is_required() {
    // Microban 1 level 10: a box must be PARKED inside the wall-flanked
    // row-4 corridor to vacate its square so the player can pass and handle
    // the other boxes first. A naive tunnel macro (force boxes through
    // wall-flanked runs) makes this level falsely unsolvable.
    assert!(
        solve_ok(
            "      #####\n\
             \u{20}     #.  #\n\
             \u{20}     #.# #\n\
             #######.# #\n\
             # @ $ $ $ #\n\
             # # # # ###\n\
             #       #\n\
             #########",
            Mode::OptimalPushes
        ) > 0
    );
}

#[test]
fn parse_collection_names_and_counts() {
    let text = "; 1\n\n####\n#@$.#\n####\n\n; 2\n\n#####\n#@$ .#\n#####\n";
    let levels = parse_collection(text);
    assert_eq!(levels.len(), 2);
    assert_eq!(levels[0].name, "1");
    assert_eq!(levels[1].name, "2");
}

#[test]
fn verify_rejects_walks_into_ragged_row_void() {
    // Row 1 is one cell short of the max width; the void cell must replay as
    // wall, not floor (found by adversarial review).
    let levels = parse_collection("######\n#. $@\n######");
    let lvl = &levels[0];
    assert!(crate::verify::verify_lurd(lvl, "rlLL").is_err());
    assert_eq!(crate::verify::verify_lurd(lvl, "LL"), Ok(2));
}


#[test]
fn backward_search_on_symmetric_board() {
    // Mirror-symmetric walls and goals, asymmetric start. The backward
    // search's target is the start position, which automorphisms do not
    // preserve, so it must not merge mirror-image states (it used to report
    // this one-push level UNSOLVABLE).
    let (lvl, b) = board(
        "#########\n\
         #@ $.   #\n\
         #########",
    );
    assert!(!b.automorphisms.is_empty(), "test needs a symmetric board");
    match crate::solver::solve_backward(&b, &Options::default()) {
        Outcome::Solved { pushes, .. } => {
            let moves = pushes_to_moves(&b, &pushes).expect("reconstruction");
            assert_eq!(verify_lurd(&lvl, &moves), Ok(1));
        }
        _ => panic!("expected the backward search to solve it"),
    }
}

/// Corral deadlock verdicts must be sound under the verdict cache: whenever
/// the analyzer, used the way the search uses it (warm cache, only corrals
/// adjacent to the last pushed box), reports a deadlock, a fresh analyzer
/// examining every corral must prove the position dead too. Positions come
/// from random push walks on real Microban levels. Keying the cache by
/// (corral boxes, player region) alone breaks this: one fence can enclose
/// several regions with different verdicts, so a verdict proven for one
/// region was reused for another (first unconfirmed claim: Microban III #7,
/// a position that happens to be dead anyway — the property is what this
/// test pins, independent of luck).
#[test]
fn corral_deadlock_verdicts_survive_the_cache() {
    use crate::corral::{CorralAnalyzer, CorralResult};
    use crate::deadlock::FreezeChecker;
    use crate::level::{NONE, OPP};

    let mut rng = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };

    let mut deadlocks = 0;
    for file in ["levels/microban2.txt", "levels/microban3.txt"] {
        let text = std::fs::read_to_string(file).unwrap();
        for (li, lvl) in parse_collection(&text).iter().enumerate() {
            let b = Board::from_level(lvl).unwrap();
            let equal = b.goals.len() == b.start_boxes.len();
            let mut warm = CorralAnalyzer::new(&b);
            let mut freeze = FreezeChecker::new(&b);
            let mut boxes = b.start_boxes.clone();
            let mut player = b.start_player;
            let mut focus = None;
            for step in 0..300 {
                if step % 30 == 0 {
                    boxes = b.start_boxes.clone();
                    player = b.start_player;
                    focus = None;
                }
                let mut box_at = vec![false; b.num_squares];
                for &x in &boxes {
                    box_at[x as usize] = true;
                }
                let mut reach = vec![false; b.num_squares];
                let mut stack = vec![player];
                reach[player as usize] = true;
                while let Some(s) = stack.pop() {
                    for &n in &b.neighbors[s as usize] {
                        if n != NONE && !reach[n as usize] && !box_at[n as usize] {
                            reach[n as usize] = true;
                            stack.push(n);
                        }
                    }
                }

                if warm.mini_budget() > 10_000 {
                    let w = warm.analyze(&b, &box_at, |s| reach[s as usize], player, &mut freeze, equal, focus);
                    if matches!(w, CorralResult::Deadlock) {
                        deadlocks += 1;
                        let mut cold = CorralAnalyzer::new(&b);
                        let c = cold.analyze(&b, &box_at, |s| reach[s as usize], player, &mut freeze, equal, None);
                        assert!(
                            matches!(c, CorralResult::Deadlock),
                            "{file} level {} step {step}: cached deadlock not confirmed",
                            li + 1
                        );
                    }
                }

                // Random legal push onto a live square.
                let mut pushes = Vec::new();
                for (i, &x) in boxes.iter().enumerate() {
                    for d in 0..4 {
                        let to = b.neighbors[x as usize][d];
                        let from = b.neighbors[x as usize][OPP[d]];
                        if to != NONE && from != NONE && !box_at[to as usize] && !b.dead[to as usize] && reach[from as usize] {
                            pushes.push((i, to, x));
                        }
                    }
                }
                if pushes.is_empty() {
                    boxes = b.start_boxes.clone();
                    player = b.start_player;
                    focus = None;
                    continue;
                }
                let (i, to, from) = pushes[next(pushes.len())];
                boxes[i] = to;
                player = from;
                focus = Some(to);
            }
        }
    }
    assert!(deadlocks > 100, "only {deadlocks} deadlock verdicts exercised");
}

#[test]
fn frozen_walls_seal_goals_behind_them() {
    use crate::deadlock::FrozenWalls;
    use crate::level::INF;
    // One-wide corridor: goals at x=1 and x=2, box start x=5.
    let (_, b) = board("########\n#.*  $@#\n########");
    let sq = |x: usize| b.sq_index[b.width + x];
    let mut fw = FrozenWalls::new(&b);
    let open = fw.distances(&b, &[]);
    assert_eq!(*open, b.goal_dist, "no walls = the board's own tables");
    let deep = b.goals.iter().position(|&g| g == sq(1)).unwrap();
    assert_ne!(open[deep][sq(5) as usize], INF);
    let walled = fw.distances(&b, &[sq(2)]);
    assert_eq!(walled[deep][sq(5) as usize], INF, "a frozen box on x=2 seals x=1");
}

#[test]
fn gate_pushes_are_forced_only_through_articulation_squares() {
    // A one-wide passage between two rooms: pushing a box from the left
    // room into the passage entrance (a gate square) forces it onward.
    let (_, b) = board(
        "#########\n\
         #   #   #\n\
         # @$  . #\n\
         #   #   #\n\
         #########",
    );
    let sq = |x: usize, y: usize| b.sq_index[y * b.width + x] as usize;
    let right = 3; // DIRS index for +x
    assert!(b.forced[sq(3, 2)][right], "(3,2)->(4,2): (4,2) is the only link between the rooms");
    // Inside an open room nothing is forced.
    assert!(!b.forced[sq(1, 2)][right]);
}

/// Backward search in both move shapes (unit pulls and macro pulls), from one
/// queue and from feature cells, must
/// return solutions that replay on the original level text: the pulls are
/// expanded back into unit moves from each parent position.
#[test]
fn backward_solutions_replay_in_every_variant() {
    let text = std::fs::read_to_string("levels/microban1.txt").unwrap();
    let variants = [(false, false), (false, true), (true, false), (true, true)];
    let mut solved = [0; 4];
    for lvl in parse_collection(&text).iter().take(40) {
        let b = Board::from_level(lvl).unwrap();
        if b.goals.len() != b.start_boxes.len() {
            continue;
        }
        for (k, (macro_pulls, cells)) in variants.into_iter().enumerate() {
            let opts = Options { mode: Mode::Greedy, macro_pulls, cells, max_nodes: 200_000, ..Options::default() };
            if let Outcome::Solved { pushes, .. } = crate::solver::solve_backward(&b, &opts) {
                let moves = pushes_to_moves(&b, &pushes).expect("reconstruction");
                assert_eq!(verify_lurd(lvl, &moves), Ok(pushes.len()), "{} macro={macro_pulls} cells={cells}", lvl.name);
                solved[k] += 1;
            }
        }
    }
    assert!(solved.iter().all(|&n| n >= 35), "{solved:?}");
}

/// YASS's precalculated deadlock sets must accept every push of a real
/// solution. The solutions come from FESS, which does not use the sets. The
/// named levels open with forced pushes or boxes frozen on goals, where
/// YASS's start position differs from the level's.
#[test]
fn yass_dead_sets_accept_real_solutions() {
    use crate::yassdeadsets::DeadSets;
    let cases = [
        ("levels/microban1.txt", (1..=155).step_by(5).chain([15, 66, 149]).collect::<Vec<usize>>()),
        ("levels/xsokoban.txt", vec![1, 2, 10, 21, 44, 48, 56, 67]),
    ];
    let (mut replayed, mut with_forced) = (0, 0);
    for (file, numbers) in cases {
        let levels = parse_collection(&std::fs::read_to_string(file).unwrap());
        for n in numbers {
            let b = Board::from_level(&levels[n - 1]).unwrap();
            let opts = Options { max_nodes: 20_000, ..Options::default() };
            let Outcome::Solved { pushes, .. } = crate::fess::solve(&b, &opts) else { continue };
            let sets = DeadSets::new(&b, std::time::Duration::from_secs(60));
            let mut boxes = vec![false; b.num_squares];
            for &q in &b.start_boxes {
                boxes[q as usize] = true;
            }
            for (k, &(from, dir)) in pushes.iter().enumerate() {
                let to = b.neighbors[from as usize][dir as usize];
                let mut after = boxes.clone();
                after[from as usize] = false;
                after[to as usize] = true;
                let mut reach = vec![false; b.num_squares];
                reach[from as usize] = true;
                let mut stack = vec![from];
                while let Some(q) = stack.pop() {
                    for &m in &b.neighbors[q as usize] {
                        if m != crate::level::NONE && !reach[m as usize] && !after[m as usize] {
                            reach[m as usize] = true;
                            stack.push(m);
                        }
                    }
                }
                if k >= sets.forced_pushes {
                    let hit = sets.push_overflows(&b, &boxes, &reach, from, to, dir as usize);
                    assert!(hit.is_none(), "{file} #{n}: push {k} rejected by {:?}", sets.sets[hit.unwrap()]);
                }
                boxes = after;
            }
            replayed += 1;
            with_forced += (sets.forced_pushes > 0) as usize;
        }
    }
    assert!(replayed >= 35 && with_forced >= 6, "{replayed} replayed, {with_forced} with forced pushes");
}

/// The packing-order search stops at its limits even in the middle of a
/// deep dive (it once unwound a single level and ran on for minutes).
#[test]
fn packing_order_search_stops_at_its_limit() {
    let levels = parse_collection(&std::fs::read_to_string("levels/xsokoban.txt").unwrap());
    for n in [18, 22, 55] {
        let b = Board::from_level(&levels[n - 1]).unwrap();
        let opts = Options { max_nodes: 1000, ..Options::default() };
        let Outcome::Exhausted { stats } = crate::posearch::solve(&b, &opts) else { panic!("#{n}: expected to hit the limit") };
        // At most one more expansion's worth of children.
        assert!((1000..1300).contains(&stats.expanded), "#{n}: {} positions", stats.expanded);
    }
}

/// FESS and the backward search reach a common position on Sasquatch #12
/// long before either solves it: the joined halves are a solution.
#[test]
fn forward_and_backward_halves_join() {
    let levels = parse_collection(&std::fs::read_to_string("levels/sasquatch1.txt").unwrap());
    let b = Board::from_level(&levels[11]).unwrap();
    let opts = Options { time_limit: std::time::Duration::from_secs(60), ..Options::default() };
    let (outcome, tag) = crate::solve_auto(&b, &opts, &[crate::Strategy::Fess, crate::Strategy::Backward(0)]);
    let Outcome::Solved { pushes, .. } = outcome else { panic!("not solved") };
    let moves = pushes_to_moves(&b, &pushes).expect("reconstruction");
    assert_eq!(verify_lurd(&levels[11], &moves), Ok(pushes.len()));
    assert_eq!(tag, "meeting");
}
