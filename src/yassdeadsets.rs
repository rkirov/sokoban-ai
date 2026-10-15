//! YASS's precalculated deadlock sets, re-derived from YASS 2.153
//! (`CalculateDeadlockSets` with `Position = nil`, its pattern generators,
//! the candidate validation search and `IsALegalPush`'s set logic), and
//! diff-tested set for set against an instrumented YASS build.
//!
//! # What a deadlock set is
//!
//! A set is a list of squares plus a *capacity*: the number of further
//! boxes the squares can take, counted from the start position. Every box
//! entering a square of the set decrements it, every box leaving one
//! increments it; a push that would take it below zero is a deadlock
//! (`push_overflows`). Equivalently, with `limit = capacity + boxes on the
//! set's squares in the start position`, a position is dead when more than
//! `limit` boxes stand on the squares. Most sets are "these k squares cannot
//! all hold boxes": `limit = k - 1`.
//!
//! Some sets are only dead when the player is outside: a fence of boxes
//! around a room is harmless if the player is inside and can push the boxes
//! apart. Such sets carry `PLAYER_OUTSIDE` and a way to tell that the player
//! is outside after the push: the push direction (for sets where any push
//! completing the fence in that direction comes from outside), a square
//! known to be outside (`square_outside_fence`, or the listed
//! `squares_outside_fence`), or the room itself (`center`, with all its
//! floors listed: if the player cannot reach the center and the room around
//! it still has `floor_count` squares, nothing inside the fence moved and
//! the player is outside).
//!
//! # The kinds of sets, and why they are deadlocks
//!
//! * **Closed edge with goals.** Between two corners runs a line of floors
//!   with a wall along one side of every square: a box on it can only move
//!   along the line, so it never leaves. If the line holds g goals, it can
//!   take at most g boxes (`limit = g`). Two such edges meeting at a goal
//!   corner are also merged into one set (they share the corner).
//! * **2 boxes against a wall (4-block/B), 3-block, blocked tunnel,
//!   double-L.** Small fixed shapes where boxes block each other: two boxes
//!   side by side that cannot move sideways freeze each other; three boxes
//!   around a corner square, two boxes at a tunnel mouth, the four boxes
//!   around an empty square ("double-L") make a 2x2 block or a fenced room
//!   the player cannot enter. They are *candidates*: each is validated by
//!   the search below before it becomes a set (unless all its squares are
//!   goals, a filled pattern of goals is not dead).
//! * **Gates and one-way tunnels.** A gate square splits the board in two.
//!   A box pushed onto it (direction d) with a second box just beyond it
//!   cannot be separated: the player stays on the near side, the gate box
//!   can only be pushed into the second box, and nobody reaches the far
//!   side to move that one. If the squares beyond the gate are a goal-less
//!   dead-end tunnel, the gate box alone is enough (it can only go deeper).
//!   Valid only with the player on the near side, which the push direction
//!   d proves (`DIR` flags); variants with the boxes one square further in,
//!   or with a third box beside the gate, follow the same argument. Also a
//!   box next to a square whose two sides are dead floors: two boxes there
//!   cannot be separated.
//! * **Fenced-in areas (corrals).** Boxes enclosing a room. Generated from
//!   every set with a center (double-L, blocked tunnel, ...) by repeatedly
//!   taking a fence box with a single open side, moving it outwards into
//!   that side (the floor it stood on joins the room) and fencing in any
//!   new opening with more boxes or floors (`try_floor`/`try_box`). Each
//!   candidate is validated by search.
//! * **Closed-edge fences, diagonal fences, semi-closed lines, the start
//!   position's own fence.** More fence seeds: boxes along the lines next to
//!   a closed edge (the edge squares become the room), a diagonal row of
//!   corners, a wall line with one-square gaps, and the boxes around the
//!   player in the start position.
//! * **Controller/freeze pairs (frozen goals).** A box on a corner goal
//!   (or boxes on goal pairs, 2x2 goal blocks) can never move again: it
//!   freezes, a new wall. That changes the board: some goals may become
//!   unreachable from the start squares, some areas may only reach a few
//!   goals. The *freeze set* lists the frozen goals; it overflows exactly
//!   when they are all filled. The *controller set* just before it is an
//!   area that, at that moment, must not hold more boxes than the goals it
//!   can still reach (overflow pairs), or must already hold enough boxes
//!   for goals that only it can reach (underflow pairs). `push_overflows`
//!   looks at the controller only when a push completes the freeze set. A
//!   single goal that freezes only with neighbors present is tested at run
//!   time (`TEST_FREEZING_SQUARE`), e.g. a goal next to a walled gate: the
//!   area behind the gate may then hold at most its own goals.
//! * **Frozen goals plus a dead square.** With the goals of a freezing set
//!   filled, a square that can no longer reach any goal must stay empty:
//!   the goals plus that square hold at most `goals` boxes.
//! * **Overflow areas.** Squares from which some goals are unreachable form
//!   a set that can hold at most `goals - unreachable goals` boxes.
//!
//! The validation search (`check_candidate`) puts only the candidate's
//! boxes on the board and tries to break the pattern: from every player
//! area outside the fence it searches pushes (at most 24 deep, at most
//! 100 000 pushes, all other sets and simple deadlocks still enforced) for
//! one that moves a box out of the pattern or puts all boxes on goals; it
//! also searches pulls from the inside, since a position the player could
//! have produced by pushing from the inside is not reachable from outside.
//! If the pushes fail and so do the pulls, the boxes are dead wherever the
//! player is. If only the pushes fail, the pattern is dead only with the
//! player outside, which must then be provable after a push: by the push
//! direction (when every push into the pattern from inside is impossible),
//! or by outside squares the player can reach. Running out of depth or
//! pushes counts as an escape (no set). Two approximations are YASS's own:
//! a player area of a single square that is neither the start nor the
//! caller's position is skipped as unreachable, and with five or more boxes
//! a position whose boxes include those of a known dead position (same
//! normalized player square) is taken as dead.
//!
//! The port mirrors YASS's code closely, including the order of everything
//! (later sets are validated against earlier ones), its fixed-size tables
//! and a few quirks; squares live on YASS's padded board (one wall cell
//! around the level, scanned row by row), and YASS's square numbers are the
//! indices into it.

use crate::level::Board;
use std::time::{Duration, Instant};

const UP: usize = 0;
const LEFT: usize = 1;
fn opp(d: usize) -> usize {
    (d + 2) & 3
}

/// Set flags, numbered like YASS's `TDeadlockSetFlag` (bit = ordinal).
pub mod flag {
    pub const CONTROLLER: u32 = 1 << 0;
    pub const DIAGONAL_CENTER: u32 = 1 << 1;
    pub const FREEZE: u32 = 1 << 2;
    pub const DISCONNECTED_INNER_FLOORS: u32 = 1 << 3;
    pub const FAKED_FREEZING_SQUARES: u32 = 1 << 4;
    pub const ONLY_LISTED_FLOORS: u32 = 1 << 5;
    pub const UNSPECIFIED_INNER_FLOORS: u32 = 1 << 6;
    pub const IS_A_DEADLOCK: u32 = 1 << 7;
    pub const NO_PROGRESS_CANDIDATE: u32 = 1 << 10;
    pub const OVERFLOW_SET: u32 = 1 << 12;
    pub const ONLY_LISTED_OUTSIDE_AREAS: u32 = 1 << 13;
    pub const PLAYER_INSIDE: u32 = 1 << 15;
    pub const PLAYER_OUTSIDE: u32 = 1 << 16;
    pub const PLAYER_OUTSIDE_FREEZE: u32 = 1 << 17;
    pub const TEST_FREEZING_SQUARE: u32 = 1 << 18;
    /// The last push direction (YASS's up, left, down, right) proves the
    /// player is outside.
    pub const DIR: [u32; 4] = [1 << 20, 1 << 21, 1 << 22, 1 << 23];
}
use flag::*;

const MAX_SEARCH_DEPTH: usize = 24;
const MAX_CANDIDATE_PUSHES: i64 = 100_000;
const BOX_LIMIT: usize = 8;
/// YASS's `-deadlocks <n>` (0-3, default 1) sets only this: the most open
/// sides a fence box may have for `expand` to move it outwards. 0 turns
/// fence expansion off; 2-3 also move boxes with two or three open sides
/// (more fences, much slower) but drop the gap-closing extra box, which
/// YASS only tries at level 1.
const ADJACENT_OPEN_SQUARES_LIMIT: usize = 1;
const TT_SIZE: usize = 128;
const MAX_BOX_COUNT_FOR_TT_SUPERSETS: i64 = 5;
const MAX_DEADLOCK_SETS: usize = 16 * 1024;
const MAX_BOARD_SIZE: usize = 52 * 52;
/// Reachability slots: one per search depth, then two scratch ones.
const R_DO_PUSH: usize = MAX_SEARCH_DEPTH + 2;
const R_VISITED: usize = MAX_SEARCH_DEPTH + 3;
const UNREACHABLE: u64 = u64::MAX & !1;

const BLACK: u8 = 0;
const WHITE: u8 = 1;
const LIGHT: u8 = 2;
const DARK: u8 = 3;

/// One precalculated set, in our square indices.
#[allow(dead_code)] // the search wires these in separately
#[derive(Clone, Debug)]
pub struct DeadSet {
    pub squares: Vec<u16>,
    /// Further boxes the squares can take, counted from the start position
    /// (boxes standing on the squares at the start are already deducted).
    /// A position overflows the set when its boxes on the squares exceed
    /// `capacity + start boxes on the squares`.
    pub capacity: i32,
    /// For fence sets: a floor inside the fence (the room the player must
    /// not be in), whose room has `floor_count` squares.
    pub center: Option<u16>,
    pub floor_count: i32,
    pub flags: u32,
    pub square_outside_fence: Option<u16>,
    pub squares_outside_fence: Vec<u16>,
}

#[derive(Clone, Copy, PartialEq)]
enum CheckKind {
    Pushes,
    Pulls,
}

#[derive(Clone)]
struct Reach {
    sq: Vec<u64>,
    stamp: u64,
    min_pos: usize,
    calculated: bool,
}

#[derive(Clone)]
struct SetRec {
    capacity: i64,
    center: usize,
    flags: u32,
    floor_count: i64,
    hash: i64,
    seq: usize,
    count: usize,
    sof: usize,
    sofs: Vec<usize>,
}

/// YASS's `TDeadlockSetCandidate`: the set being built (boxes = its
/// squares), its fenced-in floors and the painting of the board.
#[derive(Clone)]
struct Cand {
    boxes: Vec<usize>,
    capacity: i64,
    center: usize,
    escaped: i64,
    flags: u32,
    floors: Vec<usize>,
    goal_count: i64,
    painted: i64,
    max_box: usize,
    colors: Vec<u8>,
    sof: i64,
    sofs: Vec<usize>,
    sofs_count: i64,
}

#[derive(Clone, Default)]
struct Hist {
    box_no: usize,
    box_pos: Vec<usize>,
    hash: i64,
    player: usize,
    on_board: i64,
}

#[derive(Clone, Copy, Default)]
struct Corner {
    sq: usize,
    edge: [i64; 4],
    /// Bits: top-left, top-right, bottom-left, bottom-right.
    types: u8,
}

pub(crate) struct Y {
    stride: usize,
    /// YASS's BoardSize; arrays hold n + 1 cells.
    n: usize,
    width: usize,
    height: usize,
    off: [isize; 4],
    wall: Vec<bool>,
    floor: Vec<bool>,
    goal: Vec<bool>,
    illegal: Vec<bool>,
    box_reach: Vec<bool>,
    gate: Vec<bool>,
    door: Vec<bool>,
    boxes: Vec<bool>,
    /// Where `CalculatePlayersReachableSquares` starts (YASS's PlayerPos).
    player: usize,
    /// Where the board's player mark is (moved only by `move_player` and
    /// pushes; YASS sometimes sets PlayerPos without moving it).
    player_bit: usize,
    /// 1-based box numbers; 0 = removed.
    box_pos: Vec<usize>,
    box_count: usize,
    goal_pos: Vec<usize>,
    start_player: usize,
    floor_count: i64,
    hash: i64,
    sq_hash: Vec<i64>,
    off_goal: i64,
    target_dist: Vec<Vec<u32>>,
    // The deadlock sets, 1-based (index 0 is a dummy).
    sets: Vec<SetRec>,
    square_sets: Vec<Vec<usize>>,
    seq_no: usize,
    pairs_enabled: bool,
    cand: Cand,
    reach: Vec<Reach>,
    // Validation search state.
    history: Vec<Hist>,
    tt: Vec<Hist>,
    tt_stamps: [u8; TT_SIZE],
    tt_stamp: u8,
    candidate_pushes: i64,
    kind: CheckKind,
    max_depth: usize,
    frontier: Vec<usize>,
    on_board: i64,
    game_player: usize,
    corners: Vec<Corner>,
    freeze_memo: Vec<u64>,
    freeze_stamp: u64,
    /// Commit-time dumps ("DS C ..." lines) for diff-testing.
    pub(crate) log: Vec<String>,
    started: Instant,
    limit: Duration,
}

fn yass_random(state: &mut i64) -> i64 {
    const A: i64 = 1366;
    const C: i64 = 150889;
    const M: i64 = 714025;
    *state = (A * (*state % M) + C) % M;
    *state
}

/// YASS's Zobrist square values (same generator and seed, so the set hash
/// values in its log can be compared too).
fn square_hash_values() -> Vec<i64> {
    let mut st = 1i64;
    for _ in 0..256 {
        yass_random(&mut st);
    }
    let mut v = vec![0i64; MAX_BOARD_SIZE + 1];
    for i in 0..=MAX_BOARD_SIZE {
        loop {
            let mut r = || yass_random(&mut st);
            let a = r().wrapping_shl(48).wrapping_abs();
            let b = r().wrapping_shl(32).wrapping_abs();
            let c = r().wrapping_shl(16).wrapping_abs();
            let d = r().wrapping_shl(8).wrapping_abs();
            let e = r().wrapping_abs();
            let mut x = a.wrapping_add(b).wrapping_add(c).wrapping_add(d).wrapping_add(e).wrapping_abs();
            if v[..i].contains(&x) {
                x = 0;
            }
            v[i] = x;
            if x > i32::MAX as i64 {
                break;
            }
        }
    }
    v
}

impl Y {
    /// YASS's board at the start of `CalculateDeadlockSets`.
    pub(crate) fn new(board: &Board, limit: Duration) -> Option<Y> {
        let yo = crate::yassorder::Yass::new(board, Instant::now() + Duration::from_secs(90))?;
        let stride = yo.stride;
        let n = yo.n;
        let mut wall = vec![true; n + 1];
        let mut floor = vec![false; n + 1];
        for c in 0..n {
            let (x, y) = (c % stride, c / stride);
            if x == 0 || y == 0 || x == stride - 1 || y == board.height + 1 {
                continue;
            }
            let cell = (y - 1) * board.width + x - 1;
            floor[c] = !yo.wall[c];
            // A cell that is neither a square nor a wall in the level text
            // lies outside the level: YASS's "non-floor", not a wall.
            if yo.wall[c] && board.sq_index[cell] == crate::level::NONE && !board.wall_cells[cell] {
                wall[c] = false;
            } else {
                wall[c] = yo.wall[c];
            }
        }
        let ext = |v: &Vec<bool>| {
            let mut w = v.clone();
            w.push(false);
            w
        };
        let goal = ext(&yo.goal);
        let illegal = ext(&yo.illegal);
        let box_reach = ext(&yo.box_reach);
        let gate = ext(&yo.gate);
        let s = stride as isize;
        let off = [-s, -1, s, 1];
        let mut boxes = vec![false; n + 1];
        let mut box_pos = vec![0usize];
        for &b in &yo.starts {
            boxes[b] = true;
            box_pos.push(b);
        }
        let box_count = yo.starts.len();
        let mut goal_pos = vec![0usize];
        goal_pos.extend_from_slice(&yo.targets[..yo.goal_count]);
        let floor_count = floor.iter().filter(|&&f| f).count() as i64;
        let reach0 = Reach { sq: (0..=n).map(|c| if floor[c] { 0 } else { UNREACHABLE }).collect(), stamp: 0, min_pos: 0, calculated: false };
        let sq_hash = square_hash_values();
        let mut y = Y {
            stride,
            n,
            width: board.width,
            height: board.height,
            off,
            wall,
            floor,
            goal,
            illegal,
            box_reach,
            gate,
            door: vec![false; n + 1],
            boxes,
            player: yo.player,
            player_bit: yo.player,
            box_pos,
            box_count,
            goal_pos,
            start_player: yo.player,
            floor_count,
            hash: 0,
            sq_hash,
            off_goal: 0,
            target_dist: yo.target_dist[..yo.goal_count].to_vec(),
            sets: vec![SetRec { capacity: 0, center: 0, flags: 0, floor_count: 0, hash: 0, seq: 0, count: 0, sof: 0, sofs: vec![] }],
            square_sets: vec![Vec::new(); n + 1],
            seq_no: 0,
            pairs_enabled: false,
            cand: Cand {
                boxes: vec![],
                capacity: 0,
                center: 0,
                escaped: 1,
                flags: 0,
                floors: vec![],
                goal_count: 0,
                painted: 0,
                max_box: 0,
                colors: vec![WHITE; n + 1],
                sof: 0,
                sofs: vec![],
                sofs_count: 0,
            },
            reach: vec![reach0; R_VISITED + 1],
            history: vec![Hist { box_pos: vec![0; box_count + 1], ..Default::default() }; MAX_SEARCH_DEPTH + 1],
            tt: vec![Hist { box_pos: vec![0; box_count + 1], ..Default::default() }; TT_SIZE],
            tt_stamps: [0; TT_SIZE],
            tt_stamp: 0,
            candidate_pushes: 0,
            kind: CheckKind::Pushes,
            max_depth: MAX_SEARCH_DEPTH,
            frontier: vec![],
            on_board: 0,
            game_player: 0,
            corners: vec![],
            freeze_memo: vec![0; n + 1],
            freeze_stamp: 0,
            log: vec![],
            started: Instant::now(),
            limit,
        };
        for b in 1..=box_count {
            let sq = y.box_pos[b];
            y.hash ^= y.sq_hash[sq];
            y.off_goal += !y.goal[sq] as i64;
        }
        for c in 0..=n {
            if y.legal_reachable(c) {
                for d in 0..2 {
                    let (a, b) = (y.nb(c, d), y.nb(c, opp(d)));
                    if y.floor[a] && y.floor[b] && y.wall[y.nb(c, left(d))] && y.wall[y.nb(c, right(d))] {
                        y.door[c] = true;
                    }
                }
            }
        }
        Some(y)
    }

    fn nb(&self, c: usize, d: usize) -> usize {
        (c as isize + self.off[d]) as usize
    }
    fn lft(&self, c: usize, d: usize) -> usize {
        self.nb(c, left(d))
    }
    fn rgt(&self, c: usize, d: usize) -> usize {
        self.nb(c, right(d))
    }
    fn back(&self, c: usize, d: usize) -> usize {
        self.nb(c, opp(d))
    }
    fn legal_box(&self, c: usize) -> bool {
        !self.wall[c] && !self.illegal[c]
    }
    fn legal_reachable(&self, c: usize) -> bool {
        !self.wall[c] && !self.illegal[c] && self.box_reach[c] && self.floor[c]
    }
    fn empty_floor(&self, c: usize) -> bool {
        self.floor[c] && !self.wall[c] && !self.boxes[c]
    }

    // ---- Board state ----------------------------------------------------

    fn move_player(&mut self, p: usize) {
        self.player = p;
        self.player_bit = p;
    }

    /// `CalculatePlayersReachableSquares`: floors get the stamp, boxes next
    /// to them stamp + 1. Returns the number of floors reached.
    fn calc(&mut self, idx: usize) -> i64 {
        let r = &mut self.reach[idx];
        r.stamp += 2;
        r.calculated = true;
        r.min_pos = self.player;
        let st = r.stamp;
        if self.player == 0 {
            return 0;
        }
        let mut count = 1;
        let mut stack = vec![self.player];
        r.sq[self.player] = st;
        while let Some(c) = stack.pop() {
            for d in 0..4 {
                let nb = (c as isize + self.off[d]) as usize;
                if r.sq[nb] < st {
                    if !self.boxes[nb] {
                        count += 1;
                        stack.push(nb);
                        r.sq[nb] = st;
                        if nb < r.min_pos {
                            r.min_pos = nb;
                        }
                    } else {
                        r.sq[nb] = st + 1;
                    }
                }
            }
        }
        count
    }

    fn clear_reach(&mut self, idx: usize) {
        let r = &mut self.reach[idx];
        r.stamp = 0;
        r.calculated = false;
        for c in 0..=self.n {
            r.sq[c] = if self.floor[c] { 0 } else { UNREACHABLE };
        }
    }

    fn reached(&self, idx: usize, c: usize) -> bool {
        self.reach[idx].sq[c] == self.reach[idx].stamp
    }

    fn enter(&mut self, sq: usize) {
        for &s in &self.square_sets[sq] {
            self.sets[s].capacity -= 1;
        }
    }
    fn leave(&mut self, sq: usize) {
        for &s in &self.square_sets[sq] {
            self.sets[s].capacity += 1;
        }
    }

    fn remove_box(&mut self, b: usize) {
        let sq = self.box_pos[b];
        if sq != 0 {
            self.boxes[sq] = false;
            self.box_pos[b] = 0;
            self.hash ^= self.sq_hash[sq];
            self.off_goal -= !self.goal[sq] as i64;
            self.leave(sq);
        }
    }

    fn put_box(&mut self, b: usize, sq: usize) {
        if sq != 0 {
            self.boxes[sq] = true;
            self.box_pos[b] = sq;
            self.hash ^= self.sq_hash[sq];
            self.off_goal += !self.goal[sq] as i64;
            self.enter(sq);
        }
    }

    fn move_box(&mut self, b: usize, from: usize, to: usize) {
        self.boxes[from] = false;
        self.boxes[to] = true;
        self.box_pos[b] = to;
        self.hash ^= self.sq_hash[from] ^ self.sq_hash[to];
        self.off_goal += !self.goal[to] as i64 - !self.goal[from] as i64;
    }

    fn is_member(&self, sq: usize, set: usize) -> bool {
        self.square_sets[sq].contains(&set)
    }

    /// `PreviousFreezeDeadlockSetWithNoFakedFreezingSquares`.
    fn previous_real_freeze_set_full(&self, s: usize) -> bool {
        let mut r = s;
        while r > 0 && (self.sets[r].flags & FREEZE == 0 || self.sets[r].flags & FAKED_FREEZING_SQUARES != 0) {
            r -= 1;
        }
        if r == 0 {
            return true; // YASS fakes an overflowing set (capacity -1)
        }
        self.sets[r].capacity < 0
    }

    /// `IsALegalPush`'s deadlock-set and 4-block tests for pushing box `b`
    /// in direction `d`. With `idx`, sets needing the player's position are
    /// checked too (reach slot `idx` holds the position after the push).
    fn is_legal_push(&mut self, b: usize, d: usize, idx: Option<usize>) -> bool {
        let from = self.box_pos[b];
        let to = self.nb(from, d);
        let mut overflowing: Vec<usize> = Vec::new();
        if let Some(i) = idx {
            self.reach[i].calculated = false;
        }
        for k in 0..self.square_sets[to].len() {
            let s = self.square_sets[to][k];
            let set = &self.sets[s];
            if set.capacity > 0 || set.flags & CONTROLLER != 0 || self.is_member(from, s) {
                continue;
            }
            let f = set.flags;
            if f & PLAYER_OUTSIDE == 0 {
                return false;
            }
            if f & DIR[d] != 0 || (from == set.sof && f & FREEZE == 0) {
                return false;
            }
            if f & FREEZE == 0 {
                overflowing.push(s);
            } else if self.pairs_enabled && self.freeze_set_triggers(s, from, to, true) {
                if f & PLAYER_OUTSIDE_FREEZE == 0 {
                    return false;
                }
                overflowing.push(s);
            }
        }
        let mut result = true;
        // Hard-coded 4-block test.
        let nbr = self.nb(to, d);
        if self.wall[nbr] || self.boxes[nbr] {
            for side in [left(d), right(d)] {
                let a = self.nb(nbr, side);
                let c = self.nb(to, side);
                let solid = |y: &Y, x: usize| y.wall[x] || y.boxes[x];
                let loose = |y: &Y, x: usize| y.boxes[x] && !y.goal[x];
                if solid(self, a) && solid(self, c) && (!self.goal[to] || loose(self, a) || loose(self, c) || loose(self, nbr)) {
                    result = false;
                    break;
                }
            }
        }
        if result && !overflowing.is_empty() {
            if let Some(idx) = idx {
                let orig = self.player;
                self.boxes[from] = false;
                self.boxes[to] = true;
                self.player = from;
                self.calc(idx);
                let mut inner = 0i64;
                for &s in &overflowing {
                    let sq = self.sets[s].center;
                    let f = self.sets[s].flags;
                    if (sq != 0 && !self.reached(idx, sq) && f & (PLAYER_OUTSIDE | CONTROLLER | FREEZE) == PLAYER_OUTSIDE) || f & PLAYER_OUTSIDE_FREEZE != 0 {
                        if !self.reached(idx, self.sets[s].sof) {
                            if f & (DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS | ONLY_LISTED_OUTSIDE_AREAS) == 0 && !self.wall[sq] && !self.boxes[sq] {
                                if inner == 0 || !self.reached(R_DO_PUSH, sq) {
                                    self.player = sq;
                                    inner = self.calc(R_DO_PUSH);
                                }
                                if inner == self.sets[s].floor_count {
                                    self.sets[s].sof = from;
                                    result = false;
                                    break;
                                }
                            }
                            if result {
                                for k in 0..self.sets[s].sofs.len() {
                                    if self.reached(idx, self.sets[s].sofs[k]) {
                                        self.sets[s].sof = from;
                                        result = false;
                                        break;
                                    }
                                }
                            }
                        } else {
                            if f & PLAYER_OUTSIDE_FREEZE == 0 {
                                self.sets[s].sof = from;
                            }
                            result = false;
                            break;
                        }
                    }
                }
                self.boxes[from] = true;
                self.boxes[to] = false;
                self.player = orig;
            }
        }
        result
    }

    /// The controller-set condition of a controller/freeze pair whose freeze
    /// set `s` the push completes.
    fn freeze_set_triggers(&mut self, s: usize, from: usize, to: usize, before_push: bool) -> bool {
        let f = self.sets[s].flags;
        let ctl = self.sets[s - 1].capacity;
        let ctl_ok = if f & OVERFLOW_SET == 0 {
            if before_push {
                ctl > 0 || (ctl == 0 && self.is_member(from, s - 1))
            } else {
                ctl > 0
            }
        } else if before_push {
            ctl < -1 || (ctl == -1 && !self.is_member(from, s - 1))
        } else {
            ctl < 0
        };
        ctl_ok
            && (f & TEST_FREEZING_SQUARE == 0 || self.is_freezing_move(if before_push { from } else { 0 }, to, true))
            && (f & FAKED_FREEZING_SQUARES == 0 || self.previous_real_freeze_set_full(s))
    }

    /// `DoPush`: moves the box and updates capacities; returns false when a
    /// set overflows (remembering squares proved to be outside fences).
    fn do_push(&mut self, b: usize, d: usize, idx: Option<usize>) -> bool {
        let mut result = true;
        let from = self.box_pos[b];
        let to = self.nb(from, d);
        self.move_box(b, from, to);
        self.player = from;
        self.player_bit = from;
        let mut inner = 0i64;
        self.leave(from);
        for k in 0..self.square_sets[to].len() {
            let s = self.square_sets[to][k];
            self.sets[s].capacity -= 1;
            if self.sets[s].capacity >= 0 || !result {
                continue;
            }
            let f = self.sets[s].flags;
            if f & PLAYER_OUTSIDE == 0 {
                result = false;
                continue;
            }
            if f & DIR[d] != 0 || (self.player == self.sets[s].sof && f & FREEZE == 0) {
                result = false;
            } else if self.sets[s].center != 0 {
                if let Some(idx) = idx {
                    if !self.reach[idx].calculated {
                        self.calc(idx);
                    }
                    let sq = self.sets[s].center;
                    if !self.reached(idx, sq) {
                        if !self.reached(idx, self.sets[s].sof) {
                            if f & (DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS | ONLY_LISTED_OUTSIDE_AREAS) == 0 && !self.wall[sq] && !self.boxes[sq] {
                                if inner == 0 || !self.reached(R_DO_PUSH, sq) {
                                    self.player = sq;
                                    inner = self.calc(R_DO_PUSH);
                                    self.player = from;
                                }
                                if inner == self.sets[s].floor_count {
                                    result = false;
                                    self.sets[s].sof = self.player;
                                }
                            }
                            if result {
                                for k2 in 0..self.sets[s].sofs.len() {
                                    if self.reached(idx, self.sets[s].sofs[k2]) {
                                        result = false;
                                        self.sets[s].sof = from;
                                        break;
                                    }
                                }
                            }
                        } else {
                            result = false;
                            self.sets[s].sof = self.player;
                        }
                    }
                }
            } else if f & FREEZE != 0 && self.pairs_enabled && self.freeze_set_triggers(s, from, to, false) {
                if f & PLAYER_OUTSIDE_FREEZE == 0 {
                    result = false;
                } else if let Some(idx) = idx {
                    if !self.reach[idx].calculated {
                        self.calc(idx);
                    }
                    if !self.reached(idx, self.sets[s].sof) {
                        for k2 in 0..self.sets[s].sofs.len() {
                            if self.reached(idx, self.sets[s].sofs[k2]) {
                                result = false;
                                self.sets[s].sof = from;
                                break;
                            }
                        }
                    } else {
                        result = false;
                    }
                }
            }
        }
        result
    }

    fn undo_push(&mut self, b: usize, d: usize) {
        let from = self.box_pos[b];
        let to = self.back(from, d);
        self.move_box(b, from, to);
        self.player = self.back(to, d);
        self.player_bit = self.player;
        self.leave(from);
        self.enter(to);
    }

    fn do_pull(&mut self, b: usize, d: usize) {
        self.undo_push(b, opp(d));
    }
    fn undo_pull(&mut self, b: usize, d: usize) {
        self.do_push(b, opp(d), None);
    }

    /// `IsAFreezingMove` (goal freezes counting): would a box at `to`, after
    /// leaving `from` (0: none), be blocked along both axes?
    fn is_freezing_move(&mut self, from: usize, to: usize, goal_freeze_counts: bool) -> bool {
        self.freeze_stamp += 2;
        let had_from = self.boxes[from];
        self.boxes[from] = false;
        let mut non_goal = false;
        let r = self.wall[to]
            || self.illegal[to]
            || !self.box_reach[to]
            || (self.blocked(to, UP, &mut non_goal) && self.blocked(to, LEFT, &mut non_goal) && (non_goal || goal_freeze_counts));
        self.boxes[from] = had_from;
        r
    }

    /// `BoxIsBlockedAlongOneAxis`: `d` names the axis to flip from (UP
    /// checks the horizontal neighbors, anything else the vertical ones).
    fn blocked(&mut self, c: usize, d: usize, non_goal: &mut bool) -> bool {
        let dir = if d == UP { LEFT } else { UP };
        let st = self.freeze_stamp;
        let mut result;
        if dir == UP && self.freeze_memo[c] >= st {
            result = self.freeze_memo[c] > st;
        } else {
            let n1 = self.back(c, dir);
            let n2 = self.nb(c, dir);
            let (w1, b1) = (self.wall[n1], self.boxes[n1]);
            let (w2, b2) = (self.wall[n2], self.boxes[n2]);
            self.wall[c] = true;
            result = w1 || w2 || (self.illegal[n1] && self.illegal[n2]);
            if !(result && *non_goal) && b1 && !w1 && self.blocked(n1, dir, non_goal) {
                result = true;
            }
            if !(result && *non_goal) && b2 && !w2 && self.blocked(n2, dir, non_goal) {
                result = true;
            }
            self.wall[c] = false;
        }
        if result && !self.goal[c] {
            *non_goal = true;
        }
        if dir == UP {
            self.freeze_memo[c] = st + result as u64;
        }
        result
    }

    /// `IsAFrozenSquare` of `CheckSimpleDeadlocks`.
    fn is_frozen_square(&mut self, c: usize) -> bool {
        self.freeze_stamp += 2;
        let mut non_goal = false;
        self.wall[c] || self.illegal[c] || !self.box_reach[c] || (self.blocked(c, UP, &mut non_goal) && self.blocked(c, LEFT, &mut non_goal) && non_goal)
    }
}

fn left(d: usize) -> usize {
    (d + 1) & 3
}
fn right(d: usize) -> usize {
    (d + 3) & 3
}

// ---- Candidates ---------------------------------------------------------

impl Y {
    fn init_colors(&mut self) {
        self.cand.painted = 0;
        for c in 0..=self.n {
            self.cand.colors[c] = if self.wall[c] { BLACK } else { WHITE };
        }
    }

    fn count_color(&self, c: usize, color: u8, legal_only: bool) -> usize {
        (0..4)
            .filter(|&d| {
                let nb = self.nb(c, d);
                self.cand.colors[nb] == color && (!legal_only || (self.legal_box(nb) && self.box_reach[nb]))
            })
            .count()
    }

    /// `InitializeDeadlockSetCandidate`.
    fn init_cand(&mut self, capacity: i64, center: usize, max_box: usize) -> bool {
        if self.sets.len() - 1 >= MAX_DEADLOCK_SETS {
            self.cand.goal_count = self.box_count as i64 + 1;
            return false;
        }
        let c = &mut self.cand;
        c.capacity = capacity;
        c.center = center;
        c.escaped = 1;
        c.flags = 0;
        c.max_box = max_box.min(self.n);
        c.boxes.clear();
        c.floors.clear();
        c.painted = 0;
        c.goal_count = 0;
        c.sof = 0;
        c.sofs_count = 0;
        true
    }

    /// `AddSquareToDeadlockSet`; a failure invalidates the candidate.
    fn add_square(&mut self, sq: usize) -> bool {
        if self.cand.boxes.len() < self.cand.max_box && self.cand.goal_count <= self.box_count as i64 {
            self.cand.boxes.push(sq);
            if self.goal[sq] {
                self.cand.goal_count += 1;
            }
            true
        } else {
            self.cand.goal_count = self.box_count as i64 + 1;
            false
        }
    }

    fn remove_square(&mut self, sq: usize) -> bool {
        if let Some(i) = self.cand.boxes.iter().rposition(|&b| b == sq) {
            self.cand.boxes.remove(i);
            if self.goal[sq] {
                self.cand.goal_count -= 1;
            }
            true
        } else {
            false
        }
    }

    fn try_box(&mut self, sq: usize) -> bool {
        let r = self.legal_box(sq) && self.box_reach[sq] && self.add_square(sq);
        if r {
            self.cand.colors[sq] = DARK;
            if !self.boxes[sq] {
                self.cand.capacity += 1;
            }
        }
        r
    }

    fn add_floor(&mut self, sq: usize) {
        self.cand.colors[sq] = LIGHT;
        self.cand.painted += 1;
        self.cand.floors.push(sq);
        if self.goal[sq] {
            self.cand.goal_count += 1;
        }
    }

    fn save_cand(&self) -> (usize, usize, i64, i64, i64, u32, i64) {
        let c = &self.cand;
        (c.boxes.len(), c.floors.len(), c.painted, c.goal_count, c.capacity, c.flags, c.sof)
    }

    fn restore_cand(&mut self, saved: (usize, usize, i64, i64, i64, u32, i64)) {
        let (nb, nf, painted, goals, cap, flags, sof) = saved;
        for i in nb..self.cand.boxes.len() {
            let b = self.cand.boxes[i];
            self.cand.colors[b] = WHITE;
        }
        for i in nf..self.cand.floors.len() {
            let f = self.cand.floors[i];
            self.cand.colors[f] = WHITE;
        }
        let c = &mut self.cand;
        c.boxes.truncate(nb);
        c.floors.truncate(nf);
        c.painted = painted;
        c.goal_count = goals;
        c.capacity = cap;
        c.flags = flags;
        c.sof = sof;
    }

    /// Adds a floor to the fenced-in area and fences in its neighbors.
    fn try_floor(&mut self, sq: usize) -> bool {
        let mut r = self.cand.colors[sq] == WHITE && self.player_bit != sq && self.cand.goal_count <= self.box_count as i64;
        if r {
            let saved = self.save_cand();
            self.add_floor(sq);
            for d in 0..4 {
                r = r && self.try_square(self.nb(sq, d), d);
            }
            if !r {
                self.restore_cand(saved);
            }
        }
        r
    }

    /// YASS's lightweight fence completion: an open square next to the
    /// area becomes floor or box depending on how open it is.
    fn try_square(&mut self, sq: usize, d: usize) -> bool {
        if self.cand.colors[sq] != WHITE {
            return true;
        }
        match self.count_color(sq, WHITE, false) {
            0 | 1 => self.try_floor(sq) || self.try_box(sq),
            2 => {
                self.cand.colors[self.nb(sq, d)] == WHITE
                    && (self.try_box(sq) || ((!self.legal_box(sq) || !self.box_reach[sq]) && self.try_floor(sq)))
            }
            _ => false,
        }
    }

    fn visit_floor(&mut self, sq: usize, flood: bool) {
        let mut stack = vec![sq];
        while let Some(c) = stack.pop() {
            if self.cand.colors[c] != WHITE {
                continue;
            }
            self.cand.colors[c] = LIGHT;
            self.cand.painted += 1;
            if self.goal[c] {
                self.cand.goal_count += 1;
            }
            if self.player_bit == c && c != 0 {
                self.cand.flags |= PLAYER_INSIDE;
            }
            if flood {
                for d in (0..4).rev() {
                    stack.push(self.nb(c, d));
                }
            }
        }
    }

    /// `CalculateDeadlockSetCandidateInfo`: repaints the board from the
    /// candidate's boxes and floors and recounts goals and capacity.
    fn calc_info(&mut self, reject_if_goals_suffice: bool) -> bool {
        self.init_colors();
        self.cand.goal_count = 0;
        self.cand.sof = self.cand.sof.abs() * (self.cand.sof < 0) as i64;
        self.cand.sofs_count = self.cand.sofs_count.abs() * (self.cand.sofs_count < 0) as i64;
        if self.cand.center != 0 {
            self.cand.capacity = self.cand.boxes.len() as i64 - 1;
        }
        for i in 0..self.cand.boxes.len() {
            let sq = self.cand.boxes[i];
            self.cand.colors[sq] = DARK;
            if self.cand.center != 0 && self.boxes[sq] {
                self.cand.capacity -= 1;
            }
            if self.goal[sq] {
                self.cand.goal_count += 1;
            }
            if self.player_bit == sq && sq != 0 {
                self.cand.flags |= PLAYER_INSIDE;
            }
        }
        let at_goals = self.cand.goal_count;
        let flood = self.cand.flags & ONLY_LISTED_FLOORS == 0;
        self.visit_floor(self.cand.center, flood);
        let center_room = self.cand.painted;
        for i in 0..self.cand.floors.len() {
            let f = self.cand.floors[i];
            self.visit_floor(f, flood);
        }
        if self.cand.flags & DIAGONAL_CENTER != 0 {
            let c = self.cand.center;
            let col = &self.cand.colors;
            let w = self.stride;
            let step = if col[c - 1] == BLACK {
                if col[c + 1] != BLACK {
                    if col[c + w] == BLACK {
                        w + 1
                    } else {
                        w - 1
                    }
                } else {
                    0
                }
            } else if col[c + 1] == BLACK {
                if col[c + w] == BLACK {
                    w - 1
                } else {
                    w + 1
                }
            } else {
                0
            };
            let mut sq = c + step;
            while self.cand.colors[sq] == WHITE {
                self.visit_floor(sq, true);
                sq += step;
            }
        }
        self.cand.flags &= !(DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS);
        if self.cand.center != 0 && center_room != self.cand.painted {
            self.cand.flags |= DISCONNECTED_INNER_FLOORS;
        }
        let nboxes = self.cand.boxes.len() as i64;
        if self.cand.flags & (CONTROLLER | FREEZE | IS_A_DEADLOCK | NO_PROGRESS_CANDIDATE) != 0 {
            true
        } else if self.cand.painted + nboxes < self.floor_count {
            if at_goals < nboxes {
                !reject_if_goals_suffice || self.cand.goal_count < nboxes
            } else {
                false
            }
        } else {
            false
        }
    }

    fn set_squares(&self, s: usize) -> Vec<usize> {
        (0..=self.n).filter(|&c| self.square_sets[c].contains(&s)).collect()
    }

    /// `LoadCandidateFromSet` (keeps the previous candidate's box limit and
    /// escape count, as YASS does).
    fn load_cand(&mut self, s: usize) {
        self.cand.capacity = self.sets[s].capacity;
        self.cand.center = self.sets[s].center;
        self.cand.flags = self.sets[s].flags;
        self.cand.boxes = self.set_squares(s);
        self.cand.floors.clear();
        self.cand.goal_count = 0;
        self.cand.sof = 0;
        self.cand.sofs_count = 0;
        self.calc_info(false);
        self.cand.sof = self.sets[s].sof as i64;
        if !self.sets[s].sofs.is_empty() {
            self.cand.sofs = self.sets[s].sofs.clone();
            self.cand.sofs_count = self.cand.sofs.len() as i64;
        }
        if self.sets[s].floor_count != self.cand.painted {
            self.cand.flags |= DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS;
        }
    }

    fn is_redundant(&mut self, s: usize) -> bool {
        if self.sets[s].center == 0 {
            return false;
        }
        self.load_cand(s);
        for t in 1..self.sets.len() {
            if self.sets[t].center == 0 || t == s {
                continue;
            }
            let common = self.cand.boxes.iter().filter(|&&sq| self.square_sets[sq].contains(&t)).count();
            if common == self.sets[t].count
                && self.cand.center == self.sets[t].center
                && (self.sets[s].flags & !PLAYER_INSIDE) == (self.sets[t].flags & !PLAYER_INSIDE)
            {
                return true;
            }
        }
        false
    }

    fn delete_set(&mut self, s: usize) {
        self.sets.remove(s);
        for list in self.square_sets.iter_mut() {
            list.retain(|&x| x != s);
            for x in list.iter_mut() {
                if *x > s {
                    *x -= 1;
                }
            }
        }
    }

    // ---- Validation ------------------------------------------------------

    fn clear_board(&mut self) {
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            if sq > 0 {
                self.boxes[sq] = false;
                self.leave(sq);
            }
        }
        self.box_count = 0;
        self.move_player(0);
        self.hash = 0;
        self.off_goal = 0;
        self.on_board = 0;
    }

    fn init_board(&mut self) {
        self.on_board = 0;
        self.hash = 0;
        self.off_goal = 0;
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            if sq > 0 {
                self.boxes[sq] = true;
                self.enter(sq);
                self.on_board += 1;
                self.hash ^= self.sq_hash[sq];
                self.off_goal += !self.goal[sq] as i64;
            }
        }
    }

    /// `CheckSimpleDeadlocks`: no other set overflows and no box is frozen.
    fn check_simple_deadlocks(&mut self) -> bool {
        for s in 1..self.sets.len() {
            if self.sets[s].capacity < 0 && self.sets[s].flags & (PLAYER_INSIDE | PLAYER_OUTSIDE | CONTROLLER | FREEZE) == 0 {
                return false;
            }
        }
        if self.cand.center != 0 || !self.cand.floors.is_empty() {
            for i in 0..self.cand.boxes.len() {
                let b = self.cand.boxes[i];
                if self.is_frozen_square(b) {
                    return false;
                }
            }
        }
        true
    }

    /// `CheckDeadlockSetCandidate`: (is a deadlock, but violates other sets).
    fn check_candidate(&mut self) -> (bool, bool) {
        let game_player = self.player;
        let game_box_count = self.box_count;
        let game_box_pos = self.box_pos.clone();
        self.clear_board();
        self.box_count = self.cand.boxes.len();
        if self.box_pos.len() < self.box_count + 1 {
            self.box_pos.resize(self.box_count + 1, 0);
        }
        for i in 0..self.box_count {
            self.box_pos[i + 1] = self.cand.boxes[i];
        }
        for h in self.history.iter_mut().chain(self.tt.iter_mut()) {
            if h.box_pos.len() < self.box_count + 1 {
                h.box_pos.resize(self.box_count + 1, 0);
            }
        }
        self.init_board();
        self.game_player = game_player;
        self.tt_stamp = u8::MAX;

        let (mut result, _) = self.check(CheckKind::Pushes);
        self.cand.sof = 0;
        if result || self.cand.sof != 0 {
            let (pulls, _) = self.check(CheckKind::Pulls);
            if pulls {
                result = true;
            } else if (result || (self.cand.flags & ONLY_LISTED_OUTSIDE_AREAS != 0 && self.cand.sof > 0))
                && self.cand.center != 0
                && self.off_goal != 0
                && self.cand.flags & UNSPECIFIED_INNER_FLOORS == 0
            {
                let dirs = if self.cand.flags & ONLY_LISTED_OUTSIDE_AREAS != 0 && self.cand.sof > 0 {
                    self.squares_outside_fence(self.cand.sof as usize);
                    0
                } else {
                    self.outside_only_push_directions()
                };
                self.cand.sof = if self.cand.sofs_count > 0 { self.cand.sofs[0] as i64 } else { 0 };
                result = self.cand.flags & DISCONNECTED_INNER_FLOORS == 0 || self.cand.sofs_count > 0;
                for d in 0..4 {
                    if dirs & (1 << d) != 0 {
                        self.cand.flags |= DIR[d];
                        result = true;
                    }
                }
                if result {
                    self.cand.flags |= PLAYER_OUTSIDE;
                    if self.cand.sofs_count > 0 {
                        self.cand.flags |= ONLY_LISTED_OUTSIDE_AREAS;
                    }
                }
            } else {
                result = false;
            }
        }
        let violates = result && !self.check_simple_deadlocks();

        self.clear_board();
        self.box_count = game_box_count;
        self.box_pos = game_box_pos;
        self.move_player(game_player);
        self.init_board();
        (result, violates)
    }

    fn squares_outside_fence(&mut self, outside: usize) {
        self.cand.sofs.clear();
        let orig = self.player;
        self.move_player(outside);
        self.calc(R_VISITED);
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            if sq > 0 {
                for d in 0..4 {
                    let nb = self.nb(sq, d);
                    if self.reached(R_VISITED, nb) && !self.cand.sofs.contains(&nb) {
                        self.cand.sofs.push(nb);
                    }
                }
            }
        }
        self.cand.sofs_count = self.cand.sofs.len() as i64;
        self.move_player(orig);
    }

    /// `CalculateOutsideOnlyPushDirections`: push directions that can only
    /// come from outside the fence (as bits), plus the outside floors next
    /// to the boxes not covered by them (in `cand.sofs`).
    fn outside_only_push_directions(&mut self) -> u32 {
        let mut only = 0b1111u32;
        let mut from_outside = 0u32;
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            if sq == 0 {
                continue;
            }
            for d in 0..4 {
                let nb = self.nb(sq, d);
                let nb2 = self.nb(nb, d);
                if self.empty_floor(nb) && self.empty_floor(nb2) {
                    if self.cand.colors[nb] == LIGHT {
                        if only & (1 << opp(d)) != 0
                            && (self.count_color(nb2, LIGHT, false) > 1 || nb2 == self.game_player || nb2 == self.start_player)
                        {
                            only &= !(1 << opp(d));
                        }
                    } else {
                        from_outside |= 1 << opp(d);
                    }
                }
            }
        }
        only &= from_outside;
        self.cand.sofs.clear();
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            if sq == 0 {
                continue;
            }
            for d in 0..4 {
                if only & (1 << opp(d)) == 0 {
                    let nb = self.nb(sq, d);
                    if self.empty_floor(nb) && self.cand.colors[nb] == WHITE && !self.cand.sofs.contains(&nb) {
                        self.cand.sofs.push(nb);
                    }
                }
            }
        }
        self.cand.sofs_count = self.cand.sofs.len() as i64;
        only
    }

    fn init_tt(&mut self) {
        if self.tt_stamp == u8::MAX {
            self.tt_stamps = [0; TT_SIZE];
            self.tt_stamp = 0;
        }
        self.tt_stamp += 1;
    }

    /// `Check`: true if, for every player area of the kind's color, the
    /// search cannot break the candidate.
    fn check(&mut self, kind: CheckKind) -> (bool, usize) {
        self.kind = kind;
        let mut result = self.off_goal != 0;
        self.reach[R_VISITED].stamp += 2;
        let sof_out = 0usize;
        self.candidate_pushes = 0;
        self.history[0].box_no = 0;
        self.max_depth = MAX_SEARCH_DEPTH;
        if kind == CheckKind::Pulls {
            self.frontier.clear();
            for i in 0..self.cand.boxes.len() {
                for d in 0..4 {
                    let sq = self.nb(self.cand.boxes[i], d);
                    if self.cand.colors[sq] == WHITE && !self.frontier.contains(&sq) {
                        self.frontier.push(sq);
                    }
                }
            }
        }
        let start_color = if kind == CheckKind::Pulls { LIGHT } else { WHITE };
        if result {
            let mut i = self.game_player;
            loop {
                if self.empty_floor(i) && self.reach[R_VISITED].sq[i] != self.reach[R_VISITED].stamp {
                    self.move_player(i);
                    let count = self.calc(0);
                    let vst = self.reach[R_VISITED].stamp;
                    for j in 0..=self.n {
                        if self.reached(0, j) {
                            self.reach[R_VISITED].sq[j] = vst;
                        }
                    }
                    if count + self.cand.boxes.len() as i64 >= self.floor_count - 1
                        && self.cand.center != 0
                        && self.cand.colors[i] != start_color
                        && kind == CheckKind::Pushes
                    {
                        result = false;
                    } else if self.cand.colors[i] == start_color {
                        if count == 1 && kind == CheckKind::Pushes && self.game_player != i && self.start_player != i {
                            // An isolated square the player cannot be on.
                        } else {
                            self.init_tt();
                            let (mut bj, mut rep) = (0i64, MAX_SEARCH_DEPTH as i64 + 1);
                            result = self.search(0, &mut bj, &mut rep);
                        }
                    }
                }
                i = if i < self.n { i + 1 } else { 0 };
                if !result || i == self.game_player {
                    break;
                }
            }
            if result && kind == CheckKind::Pushes && self.cand.flags & PLAYER_INSIDE != 0 && self.cand.center != 0 {
                // The player starts inside: it must not be able to push a box
                // out from any inner room it could be in.
                self.move_player(self.start_player);
                self.calc(0);
                if !self.reached(0, self.cand.center) {
                    self.clear_reach(0);
                    for i in 0..=self.n {
                        if result && self.reach[0].sq[i] == 0 && self.cand.colors[i] == LIGHT {
                            self.move_player(i);
                            self.calc(0);
                            if !self.reached(0, self.cand.center) {
                                self.init_tt();
                                let (mut bj, mut rep) = (0i64, MAX_SEARCH_DEPTH as i64 + 1);
                                result = self.search(0, &mut bj, &mut rep);
                                if !result {
                                    break;
                                }
                            }
                        }
                    }
                    if !result && sof_out > 0 {
                        self.cand.flags |= ONLY_LISTED_OUTSIDE_AREAS;
                    }
                }
            }
        }
        (result, sof_out)
    }

    fn same_boxes(&self, other: &[usize]) -> bool {
        let mut unmatched = 0usize;
        for j in 1..=self.box_count {
            let bp = self.box_pos[j];
            if bp > 0 {
                if bp != other[j] && !(1..=self.box_count).any(|k| other[k] == bp) {
                    return false;
                }
            } else {
                loop {
                    unmatched += 1;
                    if unmatched > self.box_count || other[unmatched] == 0 {
                        break;
                    }
                }
                if unmatched > self.box_count {
                    return false;
                }
            }
        }
        true
    }

    /// `IsADuplicatePosition`: the position repeats one on the current path
    /// or is a known deadlock in the small transposition table.
    fn is_duplicate(&self, depth: usize, player: usize, min_rep: &mut i64) -> bool {
        for i in 1..depth {
            let h = &self.history[i];
            if player == h.player && self.hash == h.hash && self.same_boxes(&h.box_pos) {
                if (i as i64) < *min_rep {
                    *min_rep = i as i64;
                }
                return true;
            }
        }
        let i = (self.hash & (TT_SIZE as i64 - 1)) as usize;
        let t = &self.tt[i];
        if player == t.player && self.hash == t.hash && self.tt_stamp == self.tt_stamps[i] && self.same_boxes(&t.box_pos) {
            return true;
        }
        if self.on_board >= MAX_BOX_COUNT_FOR_TT_SUPERSETS {
            for i in 0..TT_SIZE {
                let t = &self.tt[i];
                if player == t.player && self.tt_stamp == self.tt_stamps[i] && self.on_board >= t.on_board {
                    let ok = (1..=self.box_count).all(|j| {
                        let bp = t.box_pos[j];
                        bp == 0 || bp == self.box_pos[j] || (1..=self.box_count).any(|k| self.box_pos[k] == bp)
                    });
                    if ok {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn add_tt(&mut self, player: usize) {
        let i = (self.hash & (TT_SIZE as i64 - 1)) as usize;
        let t = &mut self.tt[i];
        t.player = player;
        t.hash = self.hash;
        t.box_pos[..=self.box_count].copy_from_slice(&self.box_pos[..=self.box_count]);
        t.on_board = self.on_board;
        self.tt_stamps[i] = self.tt_stamp;
    }

    fn record(&mut self, depth: usize, b: usize) {
        let h = &mut self.history[depth];
        h.box_no = b;
        h.box_pos[1..=self.box_count].copy_from_slice(&self.box_pos[1..=self.box_count]);
        h.hash = self.hash;
        h.player = self.reach[depth].min_pos;
    }

    /// YASS's depth-first deadlock search: true if the candidate holds
    /// (no escape found) from the current position.
    fn search(&mut self, depth: usize, bj: &mut i64, min_rep: &mut i64) -> bool {
        self.candidate_pushes += 1;
        let mut result = self.off_goal != 0 && depth < self.max_depth && self.candidate_pushes <= MAX_CANDIDATE_PUSHES;
        if !result {
            return false;
        }
        let succ = depth + 1;
        let no_jump = MAX_SEARCH_DEPTH as i64 + 1;
        *bj = no_jump;
        let mut rep_succ = no_jump;
        let mut has_legal = false;
        let last = self.history[depth].box_no;
        let mut b = if last != 0 { last } else { 1 };
        while b <= self.box_count {
            if !result {
                break;
            }
            let sq = self.box_pos[b];
            for d in 0..4 {
                if !(result && *bj > depth as i64) {
                    break;
                }
                if self.kind == CheckKind::Pushes {
                    if sq == 0 {
                        break;
                    }
                    let to = self.nb(sq, d);
                    if !(self.reached(depth, self.back(sq, d))
                        && !self.boxes[to]
                        && !self.wall[to]
                        && !self.illegal[to]
                        && self.is_legal_push(b, d, Some(succ)))
                    {
                        continue;
                    }
                    has_legal = true;
                    if self.cand.colors[to] == WHITE || succ == self.max_depth {
                        // The box escapes (or the depth runs out): drop it
                        // from the position the box started its run in.
                        result = self.cand.escaped > 1;
                        *bj = depth as i64;
                        if *bj > 0 && self.history[*bj as usize - 1].box_no == b {
                            *bj -= 1;
                        }
                        while self.history[*bj as usize].box_no == b {
                            *bj -= 1;
                        }
                        if *bj + 1 == self.max_depth as i64 {
                            for i in 1..=depth {
                                if self.history[i].box_no == b && self.history[i - 1].box_no != b {
                                    *bj = i as i64 - 1;
                                }
                            }
                        }
                    }
                    if result && *bj > depth as i64 {
                        self.do_push(b, d, Some(succ));
                        self.calc(succ);
                        let mp = self.reach[succ].min_pos;
                        if !self.is_duplicate(succ, mp, &mut rep_succ) {
                            self.record(succ, b);
                            result = self.search(succ, bj, &mut rep_succ);
                        }
                        self.undo_push(b, d);
                    }
                    if result && *bj == depth as i64 {
                        *bj = no_jump;
                        rep_succ = no_jump;
                        self.remove_box(b);
                        self.cand.escaped -= 1;
                        self.on_board -= 1;
                        self.calc(succ);
                        let mp = self.reach[succ].min_pos;
                        if !self.is_duplicate(succ, mp, &mut rep_succ) {
                            let h = &mut self.history[succ];
                            h.box_no = 0;
                            h.box_pos[b] = 0;
                            h.hash = self.hash;
                            h.player = mp;
                            result = self.search(succ, bj, &mut rep_succ);
                        }
                        self.put_box(b, sq);
                        self.cand.escaped += 1;
                        self.on_board += 1;
                        if *bj == -(depth as i64) {
                            *bj = no_jump;
                        }
                        break;
                    } else if *bj == -(depth as i64) {
                        *bj = no_jump;
                    }
                } else {
                    let n1 = self.nb(sq, d);
                    let n2 = self.nb(n1, d);
                    if !(self.reached(depth, n1) && self.reached(depth, n2) && !self.boxes[n1] && !self.wall[n1] && !self.illegal[n1]) {
                        continue;
                    }
                    has_legal = true;
                    self.do_pull(b, d);
                    self.calc(succ);
                    let mp = self.reach[succ].min_pos;
                    if !self.is_duplicate(succ, mp, &mut rep_succ) {
                        let escaped = self.frontier.iter().any(|&f| self.reached(succ, f));
                        result = self.cand.flags & PLAYER_INSIDE == 0 && !escaped;
                        if result {
                            self.record(succ, b);
                            result = self.search(succ, bj, &mut rep_succ);
                        }
                    }
                    self.undo_pull(b, d);
                }
            }
            b = if b != last { b + 1 } else { 1 };
            if b == last {
                b += 1;
            }
        }
        if result {
            if rep_succ <= depth as i64 {
                if rep_succ < *min_rep {
                    *min_rep = rep_succ;
                }
            } else if *bj > depth as i64 && depth > 0 && self.off_goal > 0 {
                let p = self.history[depth].player;
                self.add_tt(p);
            }
            if !has_legal && self.kind == CheckKind::Pushes && *bj > depth as i64 {
                if self.off_goal != 0 || self.on_board == 0 {
                    if self.history[depth].box_no == 0 {
                        let mut dd = depth;
                        while dd > 0 && self.box_pos[self.history[dd].box_no] == 0 {
                            dd -= 1;
                        }
                        if dd > 0 {
                            *bj = -(dd as i64);
                        }
                    }
                } else {
                    result = false;
                }
            }
        }
        result
    }
}

// ---- Committing and expanding sets ---------------------------------------

impl Y {
    fn box_limit(&self) -> usize {
        self.box_count.min(BOX_LIMIT)
    }

    /// `CommitDeadlockSet`: validates the candidate (by search, or by the
    /// simple checks only) and stores it; may expand it into more fences.
    fn commit(&mut self, search: bool, expand: bool, accept_pseudo_legal: bool) -> bool {
        let violates;
        let mut hash_key = 0i64;
        let mut result = !self.cand.boxes.is_empty()
            && self.cand.boxes.len() <= self.cand.max_box
            && self.cand.goal_count <= self.box_count as i64
            && self.started.elapsed() <= self.limit;
        let overflow = self.sets.len() - 1 >= MAX_DEADLOCK_SETS;
        if result && overflow {
            result = false;
        }
        if result {
            for &sq in &self.cand.boxes {
                hash_key ^= self.sq_hash[sq];
            }
            if self.cand.flags & (CONTROLLER | FREEZE) == 0 && self.sets[1..].iter().any(|s| s.hash == hash_key) {
                result = false;
            }
        }
        result = result && self.calc_info(!search);
        if !result {
            return false;
        }
        if search {
            let (r, v) = self.check_candidate();
            result = r;
            violates = v;
        } else {
            violates = !self.check_simple_deadlocks();
        }
        if !result {
            return false;
        }
        result = !violates || accept_pseudo_legal;
        let mut new_no = 0i64;
        if result {
            self.seq_no += 1;
            let c = &self.cand;
            let sofs = if c.sofs_count > 0 { c.sofs[..c.sofs_count as usize].to_vec() } else { vec![] };
            self.sets.push(SetRec {
                capacity: c.capacity,
                center: c.center,
                flags: c.flags,
                floor_count: c.painted,
                hash: hash_key,
                seq: self.seq_no,
                count: c.boxes.len(),
                sof: c.sof as usize,
                sofs,
            });
            new_no = self.sets.len() as i64 - 1;
            for i in 0..self.cand.boxes.len() {
                let sq = self.cand.boxes[i];
                self.square_sets[sq].push(new_no as usize);
            }
            let line = self.dump_set(new_no as usize, 'C');
            self.log.push(line);
        }
        if (expand || (!result && search)) && self.cand.max_box <= self.box_count && !overflow {
            let count = self.cand.boxes.len();
            for i in 1..=count {
                self.expand(i, expand, accept_pseudo_legal, &mut new_no);
            }
        }
        result
    }

    /// `ExpandDeadlockSet`: moves fence box `index` (1-based; 0 = around
    /// the center) one square outwards into its single open side and
    /// fences in the new opening; commits what results.
    fn expand(&mut self, index: usize, expand_set: bool, accept: bool, parent: &mut i64) -> bool {
        if self.cand.flags & NO_PROGRESS_CANDIDATE != 0 {
            return false;
        }
        let mut result = self.cand.center != 0 && self.cand.boxes.len() <= self.cand.max_box;
        if !result {
            return false;
        }
        let sq = if index > 0 { self.cand.boxes[index - 1] } else { self.cand.center };
        let white = self.count_color(sq, WHITE, false);
        if !(white > 0 && white <= ADJACENT_OPEN_SQUARES_LIMIT) {
            return result;
        }
        if index > 0 {
            self.cand.boxes.remove(index - 1);
        }
        self.cand.colors[sq] = WHITE;
        let saved = self.save_cand();
        self.cand.flags = saved.5 & (DIAGONAL_CENTER | PLAYER_INSIDE | DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS);
        if index > 0 {
            if !self.boxes[sq] {
                self.cand.capacity -= 1;
            }
            if self.goal[sq] {
                self.cand.goal_count -= 1;
            }
        }
        result = self.try_floor(sq);
        if result {
            result = self.expand_inner(white, expand_set, accept, parent);
        } else if white == 1 && ADJACENT_OPEN_SQUARES_LIMIT == 1 && self.cand.center != 0 && self.cand.boxes.len() < self.cand.max_box {
            // Close the gap left by the moved box with an extra box beside
            // the square it moves to.
            for d in 0..4 {
                let nb = self.nb(sq, d);
                if self.cand.colors[nb] == WHITE {
                    if self.legal_reachable(nb) {
                        for extra in [self.lft(nb, d), self.rgt(nb, d)] {
                            if self.cand.colors[extra] == WHITE && self.legal_reachable(extra) && self.try_extra_box(sq, extra, white, expand_set, accept, parent) {
                                result = true;
                            }
                        }
                    }
                    break;
                }
            }
        }
        self.restore_cand(saved);
        if index > 0 {
            self.cand.boxes.insert(index - 1, sq);
        }
        for i in 0..self.cand.boxes.len() {
            let b = self.cand.boxes[i];
            self.cand.colors[b] = DARK;
        }
        result
    }

    fn try_extra_box(&mut self, sq: usize, extra: usize, white: usize, expand_set: bool, accept: bool, parent: &mut i64) -> bool {
        self.cand.boxes.push(extra);
        if !self.boxes[extra] {
            self.cand.capacity += 1;
        }
        if self.goal[extra] {
            self.cand.goal_count += 1;
        }
        self.cand.colors[extra] = DARK;
        let r = self.try_floor(sq) && self.expand_inner(white, expand_set, accept, parent);
        self.cand.boxes.pop();
        if !self.boxes[extra] {
            self.cand.capacity -= 1;
        }
        if self.goal[extra] {
            self.cand.goal_count -= 1;
        }
        self.cand.colors[extra] = WHITE;
        r
    }

    /// `ExpandDeadlockSet__`: commit the expanded fence, first moving any
    /// fence box standing on an illegal square further out.
    fn expand_inner(&mut self, white: usize, expand_set: bool, accept: bool, parent: &mut i64) -> bool {
        let mut on_illegal = 0;
        if self.cand.center != 0 {
            if let Some(i) = self.cand.boxes.iter().position(|&b| !(self.legal_box(b) && self.box_reach[b])) {
                on_illegal = i + 1;
            }
        }
        if on_illegal != 0 {
            return self.expand(on_illegal, expand_set, accept, parent);
        }
        let r = self.commit(true, expand_set, accept);
        let last = self.sets.len() - 1;
        if r && white == 0 && *parent > 0 && self.sets[*parent as usize].flags == self.sets[last].flags {
            self.delete_set(*parent as usize);
            *parent = -*parent;
        }
        r
    }

    fn dump_set(&self, s: usize, tag: char) -> String {
        let set = &self.sets[s];
        let mut line = format!("DS {} {} {} {} F", tag, set.seq, set.capacity, set.center);
        for bit in 0..32 {
            if set.flags & (1 << bit) != 0 {
                line.push_str(&format!(" {}", bit));
            }
        }
        line.push_str(" Q");
        for sq in self.set_squares(s) {
            line.push_str(&format!(" {}", sq));
        }
        line.push_str(&format!(" O {} L", set.sof));
        for &q in &set.sofs {
            line.push_str(&format!(" {}", q));
        }
        line.push_str(&format!(" N {}", set.floor_count));
        line
    }
}

// ---- Pattern generators ----------------------------------------------

const TOP_LEFT: u8 = 1;
const TOP_RIGHT: u8 = 2;
const BOTTOM_LEFT: u8 = 4;
const BOTTOM_RIGHT: u8 = 8;

impl Y {
    /// A cell offset from `c`, or a cell beyond the board (neither wall nor
    /// floor, like YASS's unused board cells) when it falls outside.
    fn at(&self, c: usize, delta: isize) -> usize {
        let x = c as isize + delta;
        if x < 0 || x as usize > self.n {
            self.n + 1
        } else {
            x as usize
        }
    }

    fn count_bgp(&self, sq: usize, b: &mut i64, g: &mut i64) {
        *b += self.boxes[sq] as i64;
        *g += self.goal[sq] as i64;
    }

    /// Non-goal corners (already illegal) and the corner list.
    fn find_corners(&mut self) {
        self.corners = vec![Corner::default()];
        for i in 0..=self.n {
            let (col, row) = (i % self.stride, i / self.stride);
            if col > 0 && col < self.width && row > 0 && row < self.height && !self.wall[i] {
                let (u, dn, l, r) = (self.wall[self.nb(i, 0)], self.wall[self.nb(i, 2)], self.wall[self.nb(i, 1)], self.wall[self.nb(i, 3)]);
                if (u || dn) && (l || r) {
                    let mut types = 0;
                    if u && l {
                        types |= TOP_LEFT;
                    }
                    if u && r {
                        types |= TOP_RIGHT;
                    }
                    if dn && l {
                        types |= BOTTOM_LEFT;
                    }
                    if dn && r {
                        types |= BOTTOM_RIGHT;
                    }
                    self.corners.push(Corner { sq: i, edge: [0; 4], types });
                }
            }
        }
        self.corners.push(Corner { sq: usize::MAX, ..Default::default() });
    }

    fn corner_count(&self) -> usize {
        self.corners.len() - 2
    }

    /// Edge lengths between corners: positive for closed edges (a box on
    /// them never leaves), negative for open straight lines.
    fn closed_edges(&mut self) {
        let cc = self.corner_count();
        for i in 1..cc {
            let sq = self.corners[i].sq;
            let (c1, r1) = ((sq % self.stride) as i64, (sq / self.stride) as i64);
            for j in i + 1..=cc {
                let sq2 = self.corners[j].sq;
                let (c2, r2) = ((sq2 % self.stride) as i64, (sq2 / self.stride) as i64);
                if c1 != c2 && r1 != r2 {
                    continue;
                }
                let (dx, dy) = (c2 - c1, r2 - r1);
                let k = dx.abs().max(dy.abs()) - 1;
                let d = if dx > 0 { 3 } else if dx < 0 { 1 } else if dy > 0 { 2 } else { 0 };
                let mut a = sq;
                let mut blocked = 0;
                for _ in 0..=k + 1 {
                    if self.wall[a] {
                        break;
                    }
                    if !self.floor[self.lft(a, d)] || !self.floor[self.rgt(a, d)] {
                        blocked += 1;
                    }
                    a = self.nb(a, d);
                }
                if blocked == k + 2 {
                    self.corners[i].edge[d] = k + 2;
                    if self.goal[sq2] {
                        self.corners[j].edge[opp(d)] = k + 2;
                    }
                } else if a == self.nb(sq2, d) {
                    self.corners[i].edge[d] = -(k + 2);
                }
            }
        }
    }

    fn closed_edge_with_goals(&mut self) {
        for i in 1..=self.corner_count() {
            let sq = self.corners[i].sq;
            let mut new_sets = 0;
            let goal_corner = self.goal[sq] && !self.illegal[sq] && self.box_reach[sq];
            let mut caps = [0i64; 4];
            let mut squares: [Vec<usize>; 4] = Default::default();
            for d in 0..4 {
                let len = self.corners[i].edge[d];
                if len <= 0 {
                    continue;
                }
                let (mut b, mut g) = (0, 0);
                let mut a = sq;
                for _ in 0..len {
                    self.count_bgp(a, &mut b, &mut g);
                    a = self.nb(a, d);
                }
                if g != 0 && self.init_cand(g - b, 0, self.n) {
                    let mut a = sq;
                    for _ in 0..len {
                        if self.legal_box(a) && self.box_reach[a] {
                            self.add_square(a);
                        }
                        a = self.nb(a, d);
                    }
                    if goal_corner && !self.cand.boxes.is_empty() && len > 2 {
                        new_sets += 1;
                        caps[d] = self.cand.capacity;
                        squares[d] = self.cand.boxes.clone();
                    }
                    self.commit(true, false, false);
                }
            }
            if new_sets > 1 {
                // Edges sharing a goal corner: one set for their union.
                for d in 0..4 {
                    if squares[d].is_empty() || !self.init_cand(caps[d], 0, self.n) {
                        continue;
                    }
                    self.cand.boxes = squares[d].clone();
                    for d2 in d + 1..4 {
                        for k in 0..squares[d2].len() {
                            let a = squares[d2][k];
                            if a != sq {
                                self.add_square(a);
                                if self.boxes[a] {
                                    if !self.goal[a] {
                                        self.cand.capacity -= 1;
                                    }
                                } else if self.goal[a] {
                                    self.cand.capacity += 1;
                                }
                            }
                        }
                    }
                    if self.cand.boxes.len() != squares[d].len() {
                        self.commit(true, false, true);
                    }
                }
            }
        }
    }

    fn four_block_b(&mut self) {
        let lr = |y: &Y, c: usize| y.legal_box(c) && y.box_reach[c];
        for i in 0..=self.n {
            if !(self.floor[i] && lr(self, i)) {
                continue;
            }
            for d in [UP, LEFT] {
                let j = self.nb(i, d);
                if !(self.floor[j] && lr(self, j)) {
                    continue;
                }
                let (l1, r1, l2, r2) = (self.lft(i, d), self.rgt(i, d), self.lft(j, d), self.rgt(j, d));
                if !((self.floor[l1] && self.floor[r2]) || (self.floor[r1] && self.floor[l2])) {
                    continue;
                }
                let stuck = |y: &Y, l: usize, r: usize| y.wall[l] || y.wall[r] || (!lr(y, l) && !lr(y, r));
                if stuck(self, l1, r1) && stuck(self, l2, r2) {
                    let (mut b, mut g) = (0, 0);
                    self.count_bgp(i, &mut b, &mut g);
                    self.count_bgp(j, &mut b, &mut g);
                    if g < 2 && self.init_cand(1 - b, 0, self.box_limit()) {
                        self.add_square(i);
                        self.add_square(j);
                        self.commit(true, false, false);
                    }
                }
            }
        }
    }

    fn three_block(&mut self) {
        let lr = |y: &Y, c: usize| y.floor[c] && y.legal_box(c) && y.box_reach[c];
        for i in 1..=self.n {
            if !self.wall[i] {
                continue;
            }
            for d in 0..4 {
                let j = self.at(i, self.off[d]);
                if !(j <= self.n && lr(self, j) && self.floor[self.at(i, self.off[left(d)])]) {
                    continue;
                }
                let k = self.at(j, self.off[left(d)]);
                if !(k <= self.n && lr(self, k) && self.floor[self.at(k, self.off[left(d)])]) {
                    continue;
                }
                let m = self.at(k, self.off[d]);
                if m <= self.n && lr(self, m) && self.wall[self.at(m, self.off[left(d)])] && self.floor[self.at(m, self.off[right(d)])] {
                    let (mut b, mut g) = (0, 0);
                    for s in [j, k, m] {
                        self.count_bgp(s, &mut b, &mut g);
                    }
                    if g < 3 && self.init_cand(2 - b, 0, self.box_limit()) {
                        self.add_square(j);
                        self.add_square(k);
                        self.add_square(m);
                        self.commit(true, false, false);
                    }
                }
            }
        }
    }

    fn double_l(&mut self) {
        for i in 1..=self.n {
            if !self.floor[i] {
                continue;
            }
            for dir in 0..4 {
                if !self.init_cand(-1, i, self.box_limit()) {
                    continue;
                }
                let rel = |y: &Y, dx: isize, dy: isize| y.at(i, dx * y.off[dir] + dy * y.off[right(dir)]);
                for d in 0..4 {
                    let sq = self.nb(i, d);
                    if self.floor[sq] {
                        if self.legal_reachable(sq) {
                            self.add_square(sq);
                        } else {
                            // No box can stand there: no fence.
                            self.cand.goal_count = self.box_count as i64 + 4;
                        }
                    }
                }
                let sq = self.at(self.back(i, dir), self.off[left(dir)]);
                if self.legal_reachable(sq) && (self.floor[self.back(i, dir)] || self.floor[self.lft(i, dir)]) {
                    self.add_square(sq);
                }
                let sq = self.at(self.nb(i, dir), self.off[right(dir)]);
                if self.legal_reachable(sq) && (self.floor[self.nb(i, dir)] || self.floor[self.rgt(i, dir)]) {
                    self.add_square(sq);
                }
                if dir <= LEFT {
                    self.commit(true, false, false);
                }
                let lr = |y: &Y, c: usize| y.legal_reachable(c);
                if !lr(self, rel(self, 1, 1))
                    && lr(self, rel(self, 1, -1))
                    && lr(self, rel(self, 1, -2))
                    && lr(self, rel(self, 0, -2))
                    && self.wall[rel(self, 0, -1)]
                    && self.floor[rel(self, 1, -3)]
                    && !lr(self, rel(self, 1, -3))
                {
                    let (a, b, c) = (rel(self, 1, -1), rel(self, 1, -2), rel(self, 0, -2));
                    self.remove_square(a);
                    self.add_square(b);
                    self.add_square(c);
                    self.cand.escaped = self.cand.boxes.len() as i64;
                    self.commit(true, false, false);
                } else if self.door[i] && self.wall[self.nb(i, dir)] && self.wall[self.back(i, dir)] && lr(self, self.at(self.back(i, dir), self.off[right(dir)])) {
                    let a = self.at(self.nb(i, dir), self.off[right(dir)]);
                    let b = self.at(self.back(i, dir), self.off[right(dir)]);
                    self.remove_square(a);
                    self.add_square(b);
                    self.cand.escaped = self.cand.boxes.len() as i64;
                    self.commit(true, false, false);
                }
            }
        }
    }

    fn blocked_tunnel(&mut self) {
        for i in 1..=self.n {
            if !self.floor[i] || self.goal[i] {
                continue;
            }
            for d in 0..4 {
                let (f, b) = (self.nb(i, d), self.back(i, d));
                if self.wall[self.lft(i, d)]
                    && self.wall[self.rgt(i, d)]
                    && self.legal_box(b)
                    && self.legal_box(f)
                    && (self.wall[self.lft(f, d)] || self.wall[self.rgt(f, d)])
                {
                    for side in [self.rgt(b, d), self.lft(b, d)] {
                        if self.legal_box(side) && self.init_cand(-1, i, self.box_limit()) {
                            self.add_square(f);
                            self.add_square(b);
                            self.add_square(side);
                            self.commit(true, false, false);
                        }
                    }
                }
            }
        }
    }

    /// `MakeGateDeadlockCandidate`: patterns A..G around the gate (see YASS).
    fn make_gate_candidate(&mut self, s1: usize, s2: usize, s3: usize, d: usize, old_player: usize) -> bool {
        let s2 = if s2 == 0 { s1 } else { s2 };
        let mut s3 = if s3 == 0 { s2 } else { s3 };
        let lr = |y: &Y, c: usize| y.legal_reachable(c);
        let mut result = lr(self, s1)
            && lr(self, s2)
            && lr(self, s3)
            && !(self.goal[s1] && self.goal[s2] && self.goal[s3])
            && (s2 == s1 || s3 == s2 || !(self.goal[self.nb(s1, d)] && self.goal[self.back(s2, d)]))
            && !(s2 == self.nb(s1, d) && (self.wall[self.lft(s2, d)] || self.wall[self.rgt(s2, d)]))
            && self.init_cand(-1, 0, self.box_limit())
            && self.add_square(s1)
            && (s2 == s1 || self.add_square(s2))
            && (s3 == s2 || self.add_square(s3));
        if result {
            if !self.boxes[s1] {
                self.cand.capacity += 1;
            }
            if s2 != s1 && !self.boxes[s2] {
                self.cand.capacity += 1;
            }
            if s3 != s2 && !self.boxes[s3] {
                self.cand.capacity += 1;
            }
            if s2 == self.nb(s1, d) && !lr(self, self.lft(s2, d)) && !lr(self, self.rgt(s2, d)) && self.wall[self.lft(s1, d)] && self.wall[self.rgt(s1, d)] {
                // The second box cannot move sideways: dead whatever the
                // push direction.
            } else {
                self.cand.flags |= DIR[d] | PLAYER_OUTSIDE;
                if s3 != s2 {
                    self.cand.flags |= IS_A_DEADLOCK;
                    self.cand.center = self.nb(s1, d);
                    s3 = (2 * s1 as isize - s3 as isize) as usize;
                    if self.floor[s3] {
                        self.cand.sof = -(s3 as i64);
                        self.cand.flags |= ONLY_LISTED_OUTSIDE_AREAS;
                        if old_player == self.cand.center {
                            self.cand.flags &= !DIR[d];
                        }
                    } else {
                        result = false;
                    }
                }
            }
        }
        result
    }

    fn extended_gate_sets(&mut self, sq: usize, nb: usize, d: usize, old_player: usize) {
        let nb = if nb == sq { 0 } else { nb };
        let sq = self.back(sq, d);
        for s3 in [self.lft(sq, d), self.rgt(sq, d)] {
            if self.make_gate_candidate(sq, nb, s3, d, old_player) {
                self.commit(false, false, true);
            }
        }
    }

    fn set_boxes_on_board(&mut self, on: bool) {
        for b in 1..=self.box_count {
            let sq = self.box_pos[b];
            self.boxes[sq] = on;
        }
    }

    fn gates_and_tunnels(&mut self) {
        let old_player = self.player;
        self.move_player(0);
        self.set_boxes_on_board(false);
        for sq in 0..=self.n {
            if !(self.legal_reachable(sq) && ((self.wall[self.nb(sq, 0)] && self.wall[self.nb(sq, 2)]) || (self.wall[self.nb(sq, 1)] && self.wall[self.nb(sq, 3)]))) {
                continue;
            }
            for d in 0..4 {
                let nb = self.nb(sq, d);
                let opn = self.back(sq, d);
                if !(self.legal_reachable(nb) && self.legal_reachable(opn)) {
                    continue;
                }
                if self.gate[sq] {
                    self.set_boxes_on_board(true);
                    // The near side is `opn` for pushes in direction `dd`.
                    for (side, dd, step) in [(nb, d, self.off[d]), (opn, opp(d), -self.off[d])] {
                        let mut side = side;
                        let mut goals = self.goal[sq] as i64 + self.goal[side] as i64;
                        let mut s2 = side;
                        let mut g = goals;
                        while g == 0 && self.wall[self.lft(s2, d)] && self.wall[self.rgt(s2, d)] && self.legal_reachable(self.at(s2, step)) {
                            s2 = self.at(s2, step);
                            g += self.goal[s2] as i64;
                        }
                        if g == 0 && !self.legal_reachable(self.at(s2, step)) {
                            side = sq; // a one-way tunnel
                        }
                        if self.make_gate_candidate(sq, side, 0, dd, old_player) && self.commit(false, false, false) {
                            self.extended_gate_sets(sq, side, dd, old_player);
                            if side == self.at(sq, step) {
                                let further = self.at(side, step);
                                if self.make_gate_candidate(sq, further, 0, dd, old_player) {
                                    goals += self.goal[further] as i64;
                                    if goals < 2 && self.commit(false, false, false) {
                                        self.extended_gate_sets(sq, further, dd, old_player);
                                    }
                                    if self.floor[self.lft(side, d)] && self.floor[self.rgt(side, d)] && self.make_gate_candidate(side, further, 0, dd, old_player) {
                                        self.commit(false, false, false);
                                    }
                                }
                            }
                        }
                    }
                    self.set_boxes_on_board(false);
                } else if !self.goal[nb] && self.illegal_floor(self.lft(nb, d)) && self.illegal_floor(self.rgt(nb, d)) {
                    if self.init_cand(1, 0, self.box_limit()) && self.add_square(sq) && self.add_square(nb) {
                        self.set_boxes_on_board(true);
                        if self.boxes[sq] {
                            self.cand.capacity -= 1;
                        }
                        if self.boxes[nb] {
                            self.cand.capacity -= 1;
                        }
                        self.commit(false, false, false);
                        self.set_boxes_on_board(false);
                    }
                }
            }
        }
        self.set_boxes_on_board(true);
        self.move_player(old_player);
    }

    fn illegal_floor(&self, c: usize) -> bool {
        !self.wall[c] && self.floor[c] && self.illegal[c]
    }

    fn diagonal_fences(&mut self) {
        let cc = self.corner_count();
        for i in 1..cc {
            let sq = self.corners[i].sq;
            for ct in [TOP_LEFT, TOP_RIGHT, BOTTOM_LEFT, BOTTOM_RIGHT] {
                if self.corners[i].types & ct == 0 {
                    continue;
                }
                let step = if ct == TOP_LEFT || ct == BOTTOM_RIGHT { self.stride - 1 } else { self.stride + 1 };
                if !self.wall[sq - step] {
                    continue;
                }
                let mut a = sq;
                let mut len: i64 = 0;
                let mut j = i + 1;
                loop {
                    len += 1;
                    a += step;
                    if !self.wall[a] {
                        while self.corners[j].sq < a {
                            j += 1;
                        }
                    }
                    if self.corners[j].sq != a {
                        break;
                    }
                }
                let lim = self.box_limit() as i64;
                if self.wall[a] && len > 1 && len <= lim && self.init_cand(-1, sq, self.box_limit()) {
                    let mut a = match ct {
                        TOP_LEFT => sq + 1,
                        TOP_RIGHT => sq - 1,
                        _ => sq - self.stride,
                    };
                    loop {
                        if !self.wall[a] {
                            self.add_square(a);
                        }
                        a += step;
                        len -= 1;
                        if len < 0 {
                            break;
                        }
                    }
                    self.cand.flags |= DIAGONAL_CENTER;
                    self.commit(true, true, false);
                }
            }
        }
    }

    fn current_position(&mut self) {
        if self.init_cand(-1, self.player, self.box_limit()) {
            self.calc(R_DO_PUSH);
            let st = self.reach[R_DO_PUSH].stamp;
            for b in 1..=self.box_count {
                let sq = self.box_pos[b];
                if self.reach[R_DO_PUSH].sq[sq] == st + 1 {
                    self.add_square(sq);
                }
            }
            if !self.cand.boxes.is_empty() {
                self.commit(true, true, false);
            }
        }
    }

    fn fenced_in_areas(&mut self) {
        let mut s = 0;
        while s < self.sets.len() - 1 {
            s += 1;
            if self.sets[s].center != 0 {
                self.load_cand(s);
                let count = self.cand.boxes.len();
                for i in 1..=count {
                    let mut parent = 0;
                    self.expand(i, true, false, &mut parent);
                }
            }
        }
    }

    fn semi_closed_lines(&mut self) {
        let cc = self.corner_count();
        for i in 1..cc {
            let sq = self.corners[i].sq;
            for d in 0..4 {
                let e = self.corners[i].edge[d];
                if e < 0 {
                    let len = -e;
                    self.semi_closed_line(sq, len, d);
                    let end = (sq as isize + (len as isize - 1) * self.off[d]) as usize;
                    self.semi_closed_line(end, len, opp(d));
                }
            }
        }
    }

    /// A line between two corners whose walls on one side have one-square
    /// gaps: boxes on every other square of the line plus boxes in the gaps.
    fn semi_closed_line(&mut self, start: usize, len: i64, d: usize) {
        for g in 0..2 {
            if !self.init_cand(-1, 0, self.box_limit()) {
                continue;
            }
            let mut len = len.abs();
            let mut a = start;
            let mut k = a;
            let mut at_line = Vec::new();
            let mut at_side = Vec::new();
            let mut walled_both = 0;
            for j in 0..len {
                if a == k && !self.legal_reachable(a) {
                    if j == len - 1 && walled_both == 0 {
                        len = -len.abs();
                    }
                    k = self.nb(k, d);
                }
                let mut b = if g == 0 { self.lft(a, d) } else { self.rgt(a, d) };
                if self.floor[b] {
                    if self.wall[self.back(b, d)] && self.wall[self.nb(b, d)] && a == k {
                        if self.try_box(b) {
                            at_side.push(b);
                        } else {
                            len = -len.abs();
                            break;
                        }
                    } else {
                        len = -len.abs();
                        break;
                    }
                } else {
                    b = if g != 0 { self.lft(a, d) } else { self.rgt(a, d) };
                    if self.wall[b] {
                        b = 0;
                    }
                }
                if a == k {
                    if self.try_box(a) {
                        at_line.push(a);
                        if b == 0 {
                            walled_both += 1;
                        }
                    } else {
                        len = -len.abs();
                        break;
                    }
                    k = self.nb(self.nb(k, d), d);
                } else {
                    self.add_floor(a);
                }
                a = self.nb(a, d);
            }
            if len > 0 && self.cand.goal_count == 0 {
                self.cand.flags |= ONLY_LISTED_FLOORS;
                if self.commit(false, false, false) && !at_line.is_empty() {
                    for c in 0..=self.n {
                        self.cand.colors[c] = if self.wall[c] { BLACK } else { WHITE };
                    }
                    for &c in at_line.iter().chain(at_side.iter()) {
                        self.cand.colors[c] = DARK;
                    }
                    let saved = self.cand.clone();
                    for &side in &at_side {
                        self.cand = saved.clone();
                        // A fake center until the area is fenced in.
                        self.cand.center = side;
                        let k = if g == 0 { self.lft(side, d) } else { self.rgt(side, d) };
                        if self.floor[k] && self.try_floor(k) {
                            self.remove_square(side);
                            self.add_floor(side);
                            self.cand.escaped = self.cand.boxes.len() as i64;
                            self.commit(true, true, false);
                        }
                    }
                }
            }
        }
    }

    fn closed_edge_fences(&mut self) {
        let cc = self.corner_count();
        for i in 1..cc {
            let sq = self.corners[i].sq;
            for d in 0..4 {
                let len = self.corners[i].edge[d];
                if !(len > 0 && self.init_cand(-1, sq, self.box_limit())) {
                    continue;
                }
                self.init_colors();
                let (mut b, mut g) = (0, 0);
                let mut a = sq;
                for _ in 0..len {
                    self.count_bgp(a, &mut b, &mut g);
                    self.cand.colors[a] = LIGHT;
                    a = self.nb(a, d);
                }
                let capacity = g - b;
                let mut was_illegal = Vec::new();
                if capacity <= 0 {
                    // A full edge: no box may enter it.
                    let mut a = sq;
                    for _ in 0..len {
                        was_illegal.push(self.illegal[a]);
                        self.illegal[a] = true;
                        a = self.nb(a, d);
                    }
                }
                for pass in 0..2 {
                    for side in 0..2 {
                        for j in 0..len {
                            if self.cand.goal_count > self.box_count as i64 {
                                continue;
                            }
                            let base = (sq as isize + j as isize * self.off[d]) as usize;
                            let a = if side == 0 { self.lft(base, d) } else { self.rgt(base, d) };
                            if self.cand.colors[a] == WHITE {
                                if pass == 0 {
                                    self.try_box(a);
                                } else if !self.try_floor(a) {
                                    self.cand.goal_count = self.box_count as i64 + 1;
                                }
                            }
                        }
                    }
                }
                self.commit(true, true, false);
                if capacity <= 0 {
                    let mut a = sq;
                    for w in was_illegal {
                        self.illegal[a] = w;
                        a = self.nb(a, d);
                    }
                }
            }
        }
    }

    fn overflow_areas(&mut self) {
        let goals = self.goal_pos.len() - 1;
        let mut visited = vec![false; self.n + 1];
        let unreachable = |y: &Y, sq: usize, g: usize| y.target_dist[g][sq] == u32::MAX;
        for sq in 0..=self.n {
            if !self.legal_reachable(sq) || visited[sq] {
                continue;
            }
            let lost: Vec<usize> = (0..goals).filter(|&g| unreachable(self, sq, g)).collect();
            if lost.is_empty() || lost.len() >= goals / 2 || !self.init_cand((goals - lost.len()) as i64, 0, self.n) {
                continue;
            }
            let mut empty = 0;
            for idx in sq..=self.n {
                if self.legal_reachable(idx) && !visited[idx] && lost.iter().all(|&g| unreachable(self, idx, g)) && self.add_square(idx) {
                    if !self.boxes[idx] {
                        empty += 1;
                    } else {
                        self.cand.capacity -= 1;
                    }
                }
            }
            self.cand.capacity = self.cand.capacity.min(empty);
            if self.commit(false, false, false) {
                for &b in &self.cand.boxes {
                    visited[b] = true;
                }
            }
        }
    }

    pub(crate) fn run(&mut self) {
        self.find_corners();
        self.closed_edges();
        self.closed_edge_with_goals();
        self.four_block_b();
        self.gates_and_tunnels();
        self.double_l();
        self.three_block();
        self.blocked_tunnel();
        self.diagonal_fences();
        self.current_position();
        self.fenced_in_areas();
        self.semi_closed_lines();
        self.closed_edge_fences();
        self.frozen_goals();
        self.overflow_areas();
        for s in (1..self.sets.len()).rev() {
            if self.sets[s].center != 0 && self.is_redundant(s) {
                self.delete_set(s);
            }
        }
        self.pairs_enabled = true;
    }
}

// ---- Frozen goals: controller/freeze pairs -----------------------------------

/// The flags of one board cell, for YASS's "replace the square by a wall,
/// then restore it" moves.
#[derive(Clone, Copy, Default)]
struct Cell {
    wall: bool,
    floor: bool,
    goal: bool,
    illegal: bool,
    box_reach: bool,
    gate: bool,
    door: bool,
    boxed: bool,
}

impl Y {
    fn cell(&self, c: usize) -> Cell {
        Cell {
            wall: self.wall[c],
            floor: self.floor[c],
            goal: self.goal[c],
            illegal: self.illegal[c],
            box_reach: self.box_reach[c],
            gate: self.gate[c],
            door: self.door[c],
            boxed: self.boxes[c],
        }
    }

    fn set_cell(&mut self, c: usize, v: Cell) {
        self.wall[c] = v.wall;
        self.floor[c] = v.floor;
        self.goal[c] = v.goal;
        self.illegal[c] = v.illegal;
        self.box_reach[c] = v.box_reach;
        self.gate[c] = v.gate;
        self.door[c] = v.door;
        self.boxes[c] = v.boxed;
    }

    fn goal_no_at(&self, sq: usize) -> usize {
        (1..self.goal_pos.len()).find(|&g| self.goal_pos[g] == sq).unwrap_or(0)
    }

    fn set_count(&self) -> usize {
        self.sets.len() - 1
    }

    /// Squares a box can be pulled to from `sources` (YASS's pull searches
    /// from goals: `CalculateDistanceToNearestGoalForAllSquares` and the
    /// pull variant of `CalculateBoxPullOrPushDistances`). Every side of a
    /// source counts as reached; the player may not end a pull walled in on
    /// three sides unless that is its start square.
    fn pull_reach(&mut self, sources: &[usize]) -> Vec<bool> {
        let n = self.n;
        let mut seen = vec![[false; 4]; n + 2];
        let mut queue = Vec::new();
        for &s in sources {
            for d in 0..4 {
                seen[s][d] = true;
                if !self.wall[self.nb(s, d)] {
                    queue.push((s, self.nb(s, d)));
                }
            }
        }
        let saved_player = self.player;
        let mut head = 0;
        let mut last = usize::MAX;
        while head < queue.len() {
            let (b, p) = queue[head];
            head += 1;
            self.boxes[b] = true;
            if b != last || !self.reached(R_DO_PUSH, p) {
                last = b;
                self.player = p;
                self.calc(R_DO_PUSH);
            }
            for d in 0..4 {
                let to = self.nb(b, d);
                let pt = self.nb(to, d);
                let painted_in = |y: &Y| y.wall[y.nb(pt, d)] && y.wall[y.lft(pt, d)] && y.wall[y.rgt(pt, d)];
                if !self.wall[to]
                    && !seen[to][d]
                    && self.reached(R_DO_PUSH, to)
                    && !self.wall[pt]
                    && !self.boxes[pt]
                    && !self.boxes[to]
                    && !self.illegal[to]
                    && (pt == self.start_player || !painted_in(self))
                {
                    seen[to][d] = true;
                    queue.push((to, pt));
                }
            }
            self.boxes[b] = false;
        }
        self.player = saved_player;
        (0..=n).map(|c| !self.wall[c] && seen[c].iter().any(|&x| x)).collect()
    }

    /// `CalculateDistanceToNearestGoalForAllSquares` (as reachability): the
    /// squares from which some goal still on the board can be reached.
    fn reaches_goal(&mut self) -> Vec<bool> {
        self.set_boxes_on_board(false);
        let sources: Vec<usize> = self.goal_pos[1..].iter().copied().filter(|&g| self.goal[g]).collect();
        let r = self.pull_reach(&sources);
        self.set_boxes_on_board(true);
        r
    }

    /// `CalculateDistanceToNearestBoxStartPositionForAllSquares` without
    /// the player: squares some start box can be pushed to.
    fn reached_from_starts(&mut self) -> Vec<bool> {
        self.set_boxes_on_board(false);
        let n = self.n;
        let mut seen = vec![[false; 4]; n + 2];
        let mut queue = Vec::new();
        let starts: Vec<usize> = self.box_pos[1..=self.box_count].to_vec();
        for &s in &starts {
            if self.wall[s] {
                continue;
            }
            for d in 0..4 {
                let nb = self.nb(s, d);
                if !self.wall[nb] {
                    queue.push((s, nb));
                    seen[s][opp(d)] = true;
                } else {
                    seen[s][d] = true;
                }
            }
        }
        let saved_player = self.player;
        let mut head = 0;
        let mut last = usize::MAX;
        while head < queue.len() {
            let (b, p) = queue[head];
            head += 1;
            self.boxes[b] = true;
            if b != last || !self.reached(R_DO_PUSH, p) {
                last = b;
                self.player = p;
                self.calc(R_DO_PUSH);
            }
            for d in 0..4 {
                let to = self.nb(b, d);
                if !self.wall[to] && !seen[to][d] && self.reached(R_DO_PUSH, self.back(b, d)) && !self.boxes[to] && !self.illegal[to] {
                    seen[to][d] = true;
                    queue.push((to, b));
                }
            }
            self.boxes[b] = false;
        }
        self.player = saved_player;
        let mut r: Vec<bool> = (0..=n).map(|c| !self.wall[c] && seen[c].iter().any(|&x| x)).collect();
        for &s in &starts {
            r[s] = true;
        }
        self.set_boxes_on_board(true);
        r
    }

    /// `CalculateReachableGoalsForAllSquares` (pulling from each goal): for
    /// every square, the goals a box there can still reach.
    fn reachable_goals(&mut self) -> Vec<Vec<bool>> {
        let goals = self.goal_pos.len() - 1;
        let mut sets = vec![vec![false; goals + 1]; self.n + 1];
        for g in 1..=goals {
            let sq = self.goal_pos[g];
            if self.goal[sq] && !self.wall[sq] {
                let had = self.boxes[sq];
                self.boxes[sq] = false;
                let r = self.pull_reach(&[sq]);
                self.boxes[sq] = had;
                for c in 0..=self.n {
                    if r[c] {
                        sets[c][g] = true;
                    }
                }
            }
        }
        sets
    }

    /// `CreateFreezeSet`: the frozen goals, after their controller set.
    fn create_freeze_set(&mut self, goals_in_set: usize, in_set: &[bool], freezing: bool, overflow: bool) -> bool {
        if !self.init_cand(goals_in_set as i64 - 1, 0, goals_in_set) {
            return false;
        }
        self.cand.flags = FREEZE | PLAYER_OUTSIDE | if freezing { 0 } else { TEST_FREEZING_SQUARE };
        if overflow {
            self.cand.flags |= OVERFLOW_SET;
        }
        for g in 1..self.goal_pos.len() {
            let sq = self.goal_pos[g];
            if in_set[g] && self.add_square(sq) && self.boxes[sq] {
                self.cand.capacity -= 1;
            }
        }
        self.cand.boxes.len() == self.cand.max_box && self.commit(false, false, false)
    }

    fn undo_pair(&mut self, old_count: usize) {
        while self.set_count() > old_count {
            let last = self.set_count();
            self.delete_set(last);
        }
    }

    fn frozen_goals(&mut self) {
        let old_player = self.player;
        self.move_player(0);
        self.set_boxes_on_board(false);
        let goals = self.goal_pos.len() - 1;
        self.find_deadlocks(&[], true);
        for g in 1..=goals {
            let gs = self.goal_pos[g];
            self.goal[gs] = false;
            let freezing = self.is_freezing_move(0, gs, false);
            self.find_deadlocks(&[g], freezing);
            for d in [UP, LEFT] {
                self.boxes[gs] = true;
                let nb = self.nb(gs, d);
                if self.goal[nb] {
                    if self.is_freezing_move(0, nb, false) {
                        let g2 = self.goal_no_at(nb);
                        self.find_deadlocks(&[g, g2], true);
                    } else if d == UP && self.goal[self.lft(gs, d)] && self.goal[self.lft(nb, d)] {
                        // A 2x2 block of goals.
                        self.boxes[nb] = true;
                        let (a, b) = (self.lft(gs, d), self.lft(nb, d));
                        if !self.is_freezing_move(0, a, false) && !self.is_freezing_move(0, b, false) {
                            let set = [g, self.goal_no_at(nb), self.goal_no_at(a), self.goal_no_at(b)];
                            self.find_deadlocks(&set, true);
                        }
                        self.boxes[nb] = false;
                    }
                }
                self.boxes[gs] = false;
            }
            self.goal[gs] = true;
        }
        self.set_boxes_on_board(true);
        self.move_player(old_player);
    }

    /// `FindDeadlocks`: with boxes frozen on the goals in `set` (walls now),
    /// some goals may become unreachable or some areas may only reach a few
    /// goals; each such area becomes a controller set followed by the
    /// freeze set of the frozen goals.
    fn find_deadlocks(&mut self, set: &[usize], freezing: bool) {
        let goals = self.goal_pos.len() - 1;
        let mut in_set = vec![false; goals + 1];
        for &g in set {
            in_set[g] = true;
        }
        let old_board: Vec<Cell> = (0..=goals).map(|g| self.cell(self.goal_pos[g])).collect();
        let mut goals_in_set = 0;
        for g in 1..=goals {
            if in_set[g] {
                let gs = self.goal_pos[g];
                self.set_cell(gs, Cell { wall: true, ..Default::default() });
                self.reach[R_DO_PUSH].sq[gs] = UNREACHABLE;
                goals_in_set += 1;
            }
        }
        if goals_in_set == 1 || freezing {
            let from_starts = self.reached_from_starts();
            let mut unreachable = 0;
            for g in 1..=goals {
                if !in_set[g] {
                    if from_starts[self.goal_pos[g]] {
                        self.goal[self.goal_pos[g]] = false;
                    } else {
                        unreachable += 1;
                    }
                }
            }
            if unreachable != 0 {
                // The controller set: squares from which the unreachable goals
                // can be reached; it must hold enough boxes for them before
                // the goals in `set` freeze.
                let to_goals = self.reaches_goal();
                if self.set_count() < MAX_DEADLOCK_SETS - 2 && self.init_cand(unreachable, 0, self.n) {
                    let mut old_count = self.set_count() as i64;
                    self.cand.flags = CONTROLLER | PLAYER_OUTSIDE;
                    for sq in 0..=self.n {
                        if !self.wall[sq] && to_goals[sq] {
                            if self.add_square(sq) {
                                if self.boxes[sq] {
                                    self.cand.capacity -= 1;
                                }
                            } else {
                                old_count = -1;
                            }
                        }
                    }
                    if old_count == self.set_count() as i64
                        && self.cand.goal_count == unreachable
                        && self.commit(false, false, false)
                        && self.create_freeze_set(goals_in_set, &in_set, freezing, false)
                        && goals_in_set == 1
                        && freezing
                        && self.set_count() < MAX_DEADLOCK_SETS - 2
                    {
                        self.corner_goal_neighbors(set[0], &old_board, unreachable, &to_goals);
                    }
                    if old_count >= 0 {
                        if (self.set_count() as i64 - old_count) % 2 == 0 {
                            for i in old_count as usize + 1..=self.set_count() {
                                self.sets[i].center = 0;
                            }
                        } else {
                            self.undo_pair(old_count as usize);
                        }
                    }
                }
            }
            for g in 1..=goals {
                if !in_set[g] {
                    let gs = self.goal_pos[g];
                    self.goal[gs] = true;
                }
            }
            if freezing {
                // Squares that can no longer reach any goal: a box there plus
                // the frozen goals is a deadlock.
                let to_goals = self.reaches_goal();
                for sq in 0..=self.n {
                    if !(self.legal_reachable(sq) && !to_goals[sq]) {
                        continue;
                    }
                    self.set_boxes_on_board(false);
                    if !self.is_freezing_move(0, sq, false) && self.init_cand(goals_in_set as i64, 0, self.n) {
                        self.set_boxes_on_board(true);
                        for g in 1..=goals {
                            if in_set[g] {
                                let gs = self.goal_pos[g];
                                if self.add_square(gs) && self.boxes[gs] {
                                    self.cand.capacity -= 1;
                                }
                            }
                        }
                        if self.add_square(sq) && self.boxes[sq] {
                            self.cand.capacity -= 1;
                        }
                        if self.cand.boxes.len() == goals_in_set + 1 {
                            self.commit(false, false, false);
                        }
                    }
                }
                self.area_overflow_and_underflow(goals_in_set, &in_set);
            } else if goals_in_set == 1 {
                self.gate_freeze_sets(set[0], &in_set, freezing);
            }
        }
        for g in 1..=goals {
            if in_set[g] {
                let gs = self.goal_pos[g];
                self.set_cell(gs, old_board[g]);
                self.reach[R_DO_PUSH].sq[gs] = 0;
            }
        }
        self.set_boxes_on_board(false);
    }

    /// A freezing corner goal whose two neighbors (one a goal) also trap
    /// boxes: the neighbors form a second freeze set for the same
    /// controller set.
    fn corner_goal_neighbors(&mut self, g0: usize, old_board: &[Cell], unreachable: i64, to_goals: &[bool]) {
        let gsq = self.goal_pos[g0];
        for d in 0..4 {
            let nd = left(d);
            let sq = self.nb(gsq, d);
            let nsq = self.nb(gsq, nd);
            let old_goal = |c: usize| (1..old_board.len()).any(|g| self.goal_pos[g] == c && old_board[g].goal);
            if (old_goal(sq) || old_goal(nsq))
                && !self.wall[sq]
                && !self.goal[sq]
                && !self.wall[nsq]
                && !self.goal[nsq]
                && self.wall[self.back(gsq, d)]
                && self.wall[self.back(gsq, nd)]
                && self.wall[self.rgt(sq, d)]
                && self.wall[self.lft(nsq, nd)]
                && self.set_count() < MAX_DEADLOCK_SETS - 2
                && self.init_cand(unreachable, 0, self.n)
            {
                self.set_cell(gsq, old_board[g0]);
                let mut i = self.goal_no_at(sq) as i64;
                let j = self.goal_no_at(nsq);
                self.cand.flags = CONTROLLER | PLAYER_OUTSIDE;
                for s in 0..=self.n {
                    if !self.wall[s] && to_goals[s] {
                        if self.add_square(s) {
                            if self.boxes[s] {
                                self.cand.capacity -= 1;
                            }
                        } else {
                            i = -i.abs();
                        }
                    }
                }
                if i > 0 && self.cand.goal_count == unreachable && self.commit(false, false, false) && self.init_cand(1, 0, 2) {
                    self.cand.flags = FREEZE | PLAYER_OUTSIDE;
                    let (a, b) = (self.goal_pos[i as usize], self.goal_pos[j]);
                    if self.add_square(a) && self.add_square(b) {
                        if self.boxes[a] {
                            self.cand.capacity -= 1;
                        }
                        if self.boxes[b] {
                            self.cand.capacity -= 1;
                        }
                        self.commit(false, false, false);
                    }
                }
                self.set_cell(gsq, Cell { wall: true, ..Default::default() });
            }
        }
    }

    /// A single (non-corner) goal near a walled gate: when a box freezes
    /// there, the area behind the gate may hold at most its goals.
    fn gate_freeze_sets(&mut self, g0: usize, in_set: &[bool], freezing: bool) {
        let goals = self.goal_pos.len() - 1;
        let gsq = self.goal_pos[g0];
        for d in 0..4 {
            let mut distance = 0;
            let mut sq = gsq;
            self.cand.goal_count = 0;
            loop {
                if self.goal[sq] {
                    self.cand.goal_count += 1;
                }
                let nb = self.nb(sq, d);
                if self.floor[nb] {
                    if self.gate[sq] && self.wall[self.lft(sq, d)] && self.wall[self.rgt(sq, d)] {
                        self.set_boxes_on_board(false);
                        self.boxes[sq] = true;
                        self.player = nb;
                        let area = self.calc(R_DO_PUSH);
                        self.boxes[sq] = false;
                        if area > 4 {
                            let j = (1..=goals).filter(|&g| self.reached(R_DO_PUSH, self.goal_pos[g])).count() as i64;
                            if self.cand.goal_count + 1 + j < goals as i64 && self.set_count() < MAX_DEADLOCK_SETS - 2 && self.init_cand(self.cand.goal_count + j, 0, self.n) {
                                let mut old_count = self.set_count() as i64;
                                self.cand.flags = CONTROLLER | OVERFLOW_SET | PLAYER_OUTSIDE;
                                for b in 1..=self.box_count {
                                    let bp = self.box_pos[b];
                                    if self.reached(R_DO_PUSH, bp) {
                                        self.boxes[bp] = true;
                                    }
                                }
                                for i in 0..=self.n {
                                    if self.reached(R_DO_PUSH, i) && self.legal_reachable(i) {
                                        if self.add_square(i) {
                                            if self.boxes[i] {
                                                self.cand.capacity -= 1;
                                            }
                                        } else {
                                            old_count = -1;
                                        }
                                    }
                                }
                                if old_count == self.set_count() as i64 && self.commit(false, false, false) && !self.create_freeze_set(1, in_set, freezing, true) {
                                    self.undo_pair(old_count as usize);
                                }
                            }
                        }
                        distance = 4;
                    } else {
                        distance += 1;
                        sq = nb;
                    }
                } else {
                    distance = 4;
                }
                if distance > 2 {
                    break;
                }
            }
        }
    }

    fn area_overflow_and_underflow(&mut self, goals_in_set: usize, in_set: &[bool]) {
        self.set_boxes_on_board(false);
        if goals_in_set == 0 {
            return;
        }
        let reach = self.reachable_goals();
        let count: Vec<usize> = reach.iter().map(|s| s.iter().filter(|&&x| x).count()).collect();
        self.area_overflow(goals_in_set, in_set, &reach, &count);
        self.area_underflow(goals_in_set, in_set, &reach);
    }

    /// Areas from which only a few goals remain reachable may hold at most
    /// that many boxes once the goals in the freeze set are frozen.
    fn area_overflow(&mut self, goals_in_set: usize, in_set: &[bool], reach: &[Vec<bool>], count: &[usize]) {
        let goals = self.goal_pos.len() - 1;
        let subset = |a: usize, b: usize| count[a] > 0 && count[a] <= count[b] && (1..=goals).all(|g| !reach[a][g] || reach[b][g]);
        self.set_boxes_on_board(false);
        let visited: Vec<bool> = self.wall.clone();
        let mut sub_count = vec![0usize; self.n + 1];
        for sq in 0..=self.n {
            if self.legal_reachable(sq) {
                sub_count[sq] = (0..=self.n).filter(|&i| count[i] > 0 && self.legal_reachable(i) && (i == sq || subset(i, sq))).count();
            }
        }
        for sq in 0..=self.n {
            if !(sub_count[sq] > 1 && !visited[sq] && self.legal_reachable(sq)) {
                continue;
            }
            if !(count[sq] > 0 && count[sq] < goals - goals_in_set && sub_count[sq] > count[sq]) {
                continue;
            }
            if !(self.set_count() < MAX_DEADLOCK_SETS - 2 && self.init_cand(count[sq] as i64, 0, self.n)) {
                continue;
            }
            self.set_boxes_on_board(true);
            let mut old_count = self.set_count() as i64;
            self.cand.flags = CONTROLLER | OVERFLOW_SET | PLAYER_OUTSIDE;
            for i in 0..=self.n {
                if self.legal_reachable(i) && subset(i, sq) {
                    if self.add_square(i) {
                        if self.boxes[i] {
                            self.cand.capacity -= 1;
                        }
                    } else {
                        old_count = -1;
                    }
                }
            }
            if old_count == self.set_count() as i64
                && self.cand.goal_count < sub_count[sq] as i64
                && self.cand.goal_count < self.cand.boxes.len() as i64
                && self.commit(false, false, false)
            {
                if self.create_freeze_set(goals_in_set, in_set, true, true) {
                    for i in sq + 1..=self.n {
                        if count[i] == count[sq] && subset(i, sq) && subset(sq, i) {
                            sub_count[i] = 0;
                        }
                    }
                } else {
                    self.undo_pair(old_count as usize);
                }
            }
            self.set_boxes_on_board(false);
        }
    }

    /// Goals reachable only from a small area: that area must already hold
    /// enough boxes for them before the goals in the freeze set freeze.
    fn area_underflow(&mut self, goals_in_set: usize, in_set: &[bool], reach: &[Vec<bool>]) {
        let goals = self.goal_pos.len() - 1;
        let n = self.n;
        let gsubset = |a: usize, b: usize| (0..=n).all(|sq| !reach[sq][a] || reach[sq][b]);
        self.set_boxes_on_board(false);
        let mut sub = vec![0usize; goals + 1];
        for g in 1..=goals {
            if !in_set[g] {
                sub[g] = (1..=goals).filter(|&i| !in_set[i] && (i == g || gsubset(i, g))).count();
            }
        }
        for g in 1..=goals {
            if !(sub[g] > 0 && sub[g] < goals - goals_in_set && self.set_count() < MAX_DEADLOCK_SETS - 2 && self.init_cand(sub[g] as i64, 0, self.n)) {
                continue;
            }
            self.set_boxes_on_board(true);
            let mut reached = 0i64;
            let limit = if sub[g] > 1 { self.floor_count / 2 } else { self.floor_count / 4 };
            let mut old_count = self.set_count() as i64;
            self.cand.flags = CONTROLLER | PLAYER_OUTSIDE;
            for sq in 0..=self.n {
                if reach[sq][g] {
                    if reached < limit && self.add_square(sq) {
                        reached += 1;
                        if self.boxes[sq] {
                            self.cand.capacity -= 1;
                        }
                    } else {
                        old_count = -1;
                        break;
                    }
                }
            }
            if reached <= limit && old_count == self.set_count() as i64 && self.cand.goal_count == sub[g] as i64 && self.commit(false, false, false) {
                if self.create_freeze_set(goals_in_set, in_set, true, false) {
                    for i in g + 1..=goals {
                        if sub[i] == sub[g] && gsubset(i, g) && gsubset(g, i) {
                            sub[i] = 0;
                        }
                    }
                } else {
                    self.undo_pair(old_count as usize);
                }
            }
            self.set_boxes_on_board(false);
        }
    }
}

// ---- Public interface ---------------------------------------------------

/// Our direction index (level.rs: up, down, left, right) for YASS's (up,
/// left, down, right).
#[allow(dead_code)]
const OUR_DIR: [usize; 4] = [0, 2, 1, 3];

/// The precalculated sets of a level, indexed for push checks.
#[allow(dead_code)]
pub struct DeadSets {
    pub sets: Vec<DeadSet>,
    /// For each of our squares, the sets containing it (ascending indices
    /// into `sets`).
    pub square_sets: Vec<Vec<u32>>,
    /// Most boxes each set's squares may hold: `capacity` + start boxes on
    /// its squares. A set "has room" while it holds fewer than this.
    pub limits: Vec<i32>,
    /// Squares YASS treats as walls (filled dead-end tubes, boxes frozen on
    /// goals at the start).
    yass_wall: Vec<bool>,
    /// Squares no box may stand on in YASS (dead or unreachable for boxes).
    illegal: Vec<bool>,
}

#[allow(dead_code)]
impl DeadSets {
    pub fn new(board: &Board) -> DeadSets {
        let n = board.num_squares;
        let mut yass_wall = vec![true; n];
        let mut illegal = vec![true; n];
        let mut sets = Vec::new();
        if let Some(mut y) = Y::new(board, Duration::from_secs(300)) {
            y.run();
            sets = y.public_sets(board);
            for c in 0..=y.n {
                if let Some(sq) = y.our_square(board, c) {
                    yass_wall[sq as usize] = y.wall[c];
                    illegal[sq as usize] = y.wall[c] || y.illegal[c] || !y.box_reach[c];
                }
            }
        }
        let mut square_sets = vec![Vec::new(); n];
        let mut limits = Vec::with_capacity(sets.len());
        for (i, s) in sets.iter().enumerate() {
            for &sq in &s.squares {
                square_sets[sq as usize].push(i as u32);
            }
            let on = s.squares.iter().filter(|&&sq| board.start_boxes.contains(&sq)).count() as i32;
            limits.push(s.capacity + on);
        }
        DeadSets { sets, square_sets, limits, yass_wall, illegal }
    }

    /// Further boxes set `s` can take in the position `boxes`.
    pub fn capacity(&self, s: usize, boxes: &[bool]) -> i32 {
        self.limits[s] - self.sets[s].squares.iter().filter(|&&q| boxes[q as usize]).count() as i32
    }

    fn member(&self, sq: u16, s: usize) -> bool {
        self.square_sets[sq as usize].binary_search(&(s as u32)).is_ok()
    }

    /// `IsALegalPush`'s test against the precalculated sets (without its
    /// hard-coded 4-block test): does pushing the box on `from` to `to` (in
    /// our direction `dir`) overflow a set? Returns the set's index.
    ///
    /// `boxes` is the occupancy before the push. `reach_after` marks the
    /// squares the player can reach after the push (player on `from`, the
    /// box on `to`); it is only consulted for sets that need the player
    /// outside a fence. Unlike YASS, the squares known to be outside a fence
    /// are the precalculated ones only (YASS also remembers new ones found
    /// during its search), so this may miss a deadlock YASS would catch but
    /// never reports one YASS would not.
    pub fn push_overflows(&self, board: &Board, boxes: &[bool], reach_after: &[bool], from: u16, to: u16, dir: usize) -> Option<usize> {
        let yass_dir = OUR_DIR.iter().position(|&d| d == dir).unwrap();
        let mut deferred = Vec::new();
        for &s in &self.square_sets[to as usize] {
            let s = s as usize;
            let set = &self.sets[s];
            if set.flags & CONTROLLER != 0 || self.member(from, s) || self.capacity(s, boxes) > 0 {
                continue;
            }
            let f = set.flags;
            if f & PLAYER_OUTSIDE == 0 {
                return Some(s); // a plain set: too many boxes
            }
            if f & DIR[yass_dir] != 0 || (Some(from) == set.square_outside_fence && f & FREEZE == 0) {
                return Some(s); // pushing this way, the player is outside
            }
            if f & FREEZE == 0 {
                deferred.push(s);
            } else if s > 0 && self.freeze_triggers(board, s, boxes, from, to) {
                // The push completes a freeze set while its controller set
                // holds the wrong number of boxes.
                if f & PLAYER_OUTSIDE_FREEZE == 0 {
                    return Some(s);
                }
                deferred.push(s);
            }
        }
        let mut after = boxes.to_vec();
        after[from as usize] = false;
        after[to as usize] = true;
        for s in deferred {
            let set = &self.sets[s];
            let f = set.flags;
            let center_unreached = set.center.is_some_and(|c| !reach_after[c as usize]);
            if !((center_unreached && f & (PLAYER_OUTSIDE | CONTROLLER | FREEZE) == PLAYER_OUTSIDE) || f & PLAYER_OUTSIDE_FREEZE != 0) {
                continue;
            }
            if set.square_outside_fence.is_some_and(|q| reach_after[q as usize]) {
                return Some(s);
            }
            if f & (DISCONNECTED_INNER_FLOORS | UNSPECIFIED_INNER_FLOORS | ONLY_LISTED_OUTSIDE_AREAS) == 0 {
                if let Some(c) = set.center {
                    // The fenced room still has all its floors: nothing
                    // inside the fence moved, so the player is outside.
                    if !after[c as usize] && self.room_size(board, &after, c) == set.floor_count {
                        return Some(s);
                    }
                }
            }
            if set.squares_outside_fence.iter().any(|&q| reach_after[q as usize]) {
                return Some(s);
            }
        }
        None
    }

    fn freeze_triggers(&self, board: &Board, s: usize, boxes: &[bool], from: u16, to: u16) -> bool {
        let f = self.sets[s].flags;
        let ctl = self.capacity(s - 1, boxes);
        let ctl_dead = if f & OVERFLOW_SET == 0 {
            ctl > 0 || (ctl == 0 && self.member(from, s - 1))
        } else {
            ctl < -1 || (ctl == -1 && !self.member(from, s - 1))
        };
        ctl_dead && (f & TEST_FREEZING_SQUARE == 0 || self.is_freezing_move(board, boxes, from, to))
    }

    /// Floors reachable from `c` without crossing boxes or walls.
    fn room_size(&self, board: &Board, boxes: &[bool], c: u16) -> i32 {
        let mut seen = vec![false; board.num_squares];
        let mut stack = vec![c];
        seen[c as usize] = true;
        let mut count = 0;
        while let Some(q) = stack.pop() {
            count += 1;
            for &nb in &board.neighbors[q as usize] {
                if nb != crate::level::NONE && !seen[nb as usize] && !boxes[nb as usize] && !self.yass_wall[nb as usize] {
                    seen[nb as usize] = true;
                    stack.push(nb);
                }
            }
        }
        count
    }

    /// YASS's `IsAFreezingMove` (goal freezes counting) on our board: would
    /// the box, moved from `from` to `to`, be blocked along both axes?
    fn is_freezing_move(&self, board: &Board, boxes: &[bool], from: u16, to: u16) -> bool {
        let mut b = boxes.to_vec();
        b[from as usize] = false;
        let mut wall: Vec<bool> = self.yass_wall.clone();
        let mut memo = vec![0u8; board.num_squares];
        let mut non_goal = false;
        self.illegal[to as usize]
            || (self.blocked(board, &b, &mut wall, &mut memo, to, UP, &mut non_goal) && self.blocked(board, &b, &mut wall, &mut memo, to, LEFT, &mut non_goal))
    }

    #[allow(clippy::too_many_arguments)]
    fn blocked(&self, board: &Board, boxes: &[bool], wall: &mut Vec<bool>, memo: &mut Vec<u8>, c: u16, d: usize, non_goal: &mut bool) -> bool {
        let dir = if d == UP { LEFT } else { UP };
        let nbr = |q: u16, yd: usize| board.neighbors[q as usize][OUR_DIR[yd]];
        let is_wall = |wall: &Vec<bool>, q: u16| q == crate::level::NONE || wall[q as usize];
        let mut result;
        if dir == UP && memo[c as usize] != 0 {
            result = memo[c as usize] == 2;
        } else {
            let n1 = nbr(c, opp(dir));
            let n2 = nbr(c, dir);
            let (w1, w2) = (is_wall(wall, n1), is_wall(wall, n2));
            wall[c as usize] = true;
            result = w1 || w2 || (self.illegal[n1 as usize] && self.illegal[n2 as usize]);
            if !(result && *non_goal) && !w1 && boxes[n1 as usize] && self.blocked(board, boxes, wall, memo, n1, dir, non_goal) {
                result = true;
            }
            if !(result && *non_goal) && !w2 && boxes[n2 as usize] && self.blocked(board, boxes, wall, memo, n2, dir, non_goal) {
                result = true;
            }
            wall[c as usize] = self.yass_wall[c as usize];
        }
        if result && !board.is_goal[c as usize] {
            *non_goal = true;
        }
        if dir == UP {
            memo[c as usize] = 1 + result as u8;
        }
        result
    }
}

/// The precalculated sets for the level's start position (empty when YASS
/// would reject the level).
#[allow(dead_code)]
pub fn compute(board: &Board) -> Vec<DeadSet> {
    DeadSets::new(board).sets
}

/// Commit-time and final sets in the instrumented YASS's dump format
/// (YASS square numbers), for diff-testing.
pub fn dump(board: &Board) -> String {
    let Some(mut y) = Y::new(board, Duration::from_secs(300)) else {
        return String::new();
    };
    y.run();
    let mut s = y.log.join("\n");
    s.push('\n');
    for i in 1..y.sets.len() {
        s.push_str(&y.dump_set(i, 'F'));
        s.push('\n');
    }
    s.push_str(&format!("DS END {} {}\n", y.width, y.height));
    s
}

#[allow(dead_code)]
impl Y {
    fn our_square(&self, board: &Board, c: usize) -> Option<u16> {
        let (x, yy) = (c % self.stride, c / self.stride);
        if x == 0 || yy == 0 || x > board.width || yy > board.height {
            return None;
        }
        let sq = board.sq_index[(yy - 1) * board.width + x - 1];
        (sq != crate::level::NONE).then_some(sq)
    }

    fn public_sets(&self, board: &Board) -> Vec<DeadSet> {
        (1..self.sets.len())
            .map(|s| {
                let set = &self.sets[s];
                let map = |c: usize| self.our_square(board, c);
                DeadSet {
                    squares: self.set_squares(s).into_iter().filter_map(map).collect(),
                    capacity: set.capacity as i32,
                    center: if set.center != 0 { map(set.center) } else { None },
                    floor_count: set.floor_count as i32,
                    flags: set.flags,
                    square_outside_fence: if set.sof != 0 { map(set.sof) } else { None },
                    squares_outside_fence: set.sofs.iter().filter_map(|&c| map(c)).collect(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{parse_collection, Board};

    fn board(text: &str) -> Board {
        Board::from_level(&parse_collection(text)[0]).unwrap()
    }

    const LEVEL: &str = r"
    #####
    #   #
    #$  #
  ###  $##
  #  $ $ #
### # ## #   ######
#   # ## #####  ..#
# $  $          ..#
##### ### #@##  ..#
    #     #########
    #######
";

    /// Filling a plain set to its limit and pushing one more box into it
    /// from outside is an overflow; the same push into a set with room is
    /// not reported by that set.
    #[test]
    fn plain_sets_overflow_at_their_limit() {
        let b = board(LEVEL);
        let ds = DeadSets::new(&b);
        assert!(ds.sets.len() > 20, "{} sets", ds.sets.len());
        let reach = vec![true; b.num_squares];
        let mut checked = 0;
        for (s, set) in ds.sets.iter().enumerate() {
            if set.flags & (PLAYER_OUTSIDE | CONTROLLER | FREEZE) != 0 || set.squares.len() < 2 || ds.limits[s] < 0 {
                continue;
            }
            let limit = ds.limits[s] as usize;
            if limit >= set.squares.len() {
                continue;
            }
            let to = set.squares[limit];
            let Some(from) = b.neighbors[to as usize].iter().copied().find(|&q| q != crate::level::NONE && !set.squares.contains(&q)) else {
                continue;
            };
            let dir = (0..4).find(|&d| b.neighbors[from as usize][d] == to).unwrap();
            let mut boxes = vec![false; b.num_squares];
            for &q in &set.squares[..limit] {
                boxes[q as usize] = true;
            }
            boxes[from as usize] = true;
            assert!(ds.push_overflows(&b, &boxes, &reach, from, to, dir).is_some(), "set {s} not detected");
            // With one box fewer the set has room for this push.
            if limit > 0 {
                boxes[set.squares[0] as usize] = false;
                let hit = ds.push_overflows(&b, &boxes, &reach, from, to, dir);
                assert_ne!(hit, Some(s));
            }
            checked += 1;
        }
        assert!(checked > 10);
    }

    /// Sets valid only with the player outside the fence: the push
    /// direction recorded in the set proves it; otherwise the player's
    /// reach decides.
    #[test]
    fn player_outside_sets_need_the_player_outside() {
        let b = board(LEVEL);
        let ds = DeadSets::new(&b);
        let (s, set) = ds
            .sets
            .iter()
            .enumerate()
            .find(|(s, set)| set.flags & PLAYER_OUTSIDE != 0 && set.flags & (CONTROLLER | FREEZE) == 0 && set.squares.len() == 2 && ds.limits[*s] == 1 && set.flags & (DIR[3]) != 0)
            .expect("a gate set with a push direction");
        // Push right into the second square with the first one filled.
        let to = set.squares[1];
        let from = b.neighbors[to as usize][2];
        let mut boxes = vec![false; b.num_squares];
        boxes[set.squares[0] as usize] = true;
        boxes[from as usize] = true;
        let nobody = vec![false; b.num_squares];
        assert_eq!(ds.push_overflows(&b, &boxes, &nobody, from, to, 3), Some(s));
        // Reaching the same squares by a push from above needs the player's
        // position, which this set cannot judge: no overflow.
        let from2 = b.neighbors[to as usize][0];
        if from2 != crate::level::NONE && !set.squares.contains(&from2) {
            boxes[from as usize] = false;
            boxes[from2 as usize] = true;
            assert_ne!(ds.push_overflows(&b, &boxes, &nobody, from2, to, 1), Some(s));
        }
    }
}
