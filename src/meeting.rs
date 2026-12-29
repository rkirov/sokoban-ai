//! Where a forward and a backward search meet.
//!
//! FESS posts every position it expands, and so do the backward searches. A
//! position posted from both sides solves the level: FESS's path to it, then
//! the backward search's path from it. (Posting from A* and the
//! packing-order search too solved no further level, see EXPERIMENTS.md.) Two positions are the same when the
//! boxes stand on the same squares and the player is in the same region
//! (named by its smallest square); where in the region the player stands
//! does not matter, walking is free.
//!
//! Neither side aims for the other, so meetings are luck, but they cost one
//! table insert per expansion (Sasquatch #12: they meet after 0.6 s, while
//! each search alone runs past 10 s).

use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;

type Path = Vec<(u16, u8)>;

/// A search that posts positions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Forward,
    BackwardUnit,
    BackwardCells,
    BackwardMacro,
}

#[derive(Default)]
pub struct Meeting {
    /// Hash of a position -> the first search to post it and its node there.
    /// (After a hash collision the two paths do not fit; the caller replays
    /// the solution.)
    seen: [Mutex<FxHashMap<u64, (Side, u32)>>; 16],
    /// The two nodes of the first meeting.
    met: Mutex<Option<[(Side, u32); 2]>>,
    /// The two halves of the solution, handed in by the searches as they stop.
    halves: Mutex<(Option<Path>, Option<Path>)>,
}

impl Meeting {
    /// Post an expanded position (sorted boxes, smallest square the player
    /// reaches). True if it completes a solution: the race should stop.
    pub fn post(&self, boxes: &[u16], region: u16, side: Side, node: u32) -> bool {
        let mut h = FxHasher::default();
        (boxes, region).hash(&mut h);
        let key = h.finish();
        let other = *self.seen[(key >> 60) as usize].lock().unwrap().entry(key).or_insert((side, node));
        if (other.0 == Side::Forward) == (side == Side::Forward) {
            return false;
        }
        self.met.lock().unwrap().get_or_insert([other, (side, node)]);
        true
    }

    /// Called by every posting search when it stops: if one of its nodes is
    /// in the meeting, hand in the pushes of its half.
    pub fn hand_in(&self, side: Side, path: impl FnOnce(u32) -> Path) {
        let Some(met) = *self.met.lock().unwrap() else { return };
        if let Some(&(_, node)) = met.iter().find(|m| m.0 == side) {
            let path = path(node);
            let mut halves = self.halves.lock().unwrap();
            if side == Side::Forward {
                halves.0 = Some(path);
            } else {
                halves.1 = Some(path);
            }
        }
    }

    /// The joined solution, once both searches have stopped.
    pub fn solution(&self) -> Option<Path> {
        match &*self.halves.lock().unwrap() {
            (Some(first), Some(rest)) => Some([first.as_slice(), rest].concat()),
            _ => None,
        }
    }
}
