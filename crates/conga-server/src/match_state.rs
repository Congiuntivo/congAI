//! Match-level state: scores across hands, dealer rotation, elimination
//! tracking, overall status. This is orchestration, not rules — the
//! per-hand engine (`RuleSet`) stays unaware of match concerns.
//!
//! Elimination (C5 / D60) lives here for that reason. A seat whose score
//! passes the limit leaves the table and the next hand is dealt only to
//! the seats that remain, so a 4-player match with two seats out deals
//! an ordinary 2-seat hand. `MatchState` owns the two mappings that
//! needs: [`active_scores`](MatchState::active_scores) and
//! [`hand_dealer`](MatchState::hand_dealer) on the way in to `new_hand`,
//! and [`table_seat`](MatchState::table_seat) on the way back out.
//!
//! At two seats none of this is observable, because the match ends on
//! the first elimination.

use conga_core::{HandResult, MatchStatus, RuleSet, Seat};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchState {
    pub seats_count: u8,
    /// Cumulative points per seat, in seat order. Can go below zero because
    /// of the -10 and -50 closer bonuses.
    pub scores: Vec<i32>,
    /// The table seat that deals the next hand. The seat after `dealer`
    /// plays first (rule 16 and C3). Always an active seat while the
    /// match is in progress.
    pub dealer: Seat,
    pub hands_played: u32,
    pub status: MatchStatus,
    /// Table seats still at the table, ascending (C5).
    active: Vec<Seat>,
}

impl MatchState {
    pub fn new(seats_count: u8, starting_dealer: Seat) -> Self {
        assert!(
            (2..=4).contains(&seats_count),
            "seats_count must be in 2..=4, got {seats_count}"
        );
        assert!(
            starting_dealer.index() < seats_count,
            "starting_dealer {} out of range for {} seats",
            starting_dealer.index(),
            seats_count
        );
        MatchState {
            seats_count,
            scores: vec![0; seats_count as usize],
            dealer: starting_dealer,
            hands_played: 0,
            status: MatchStatus::InProgress,
            active: (0..seats_count).map(Seat::new).collect(),
        }
    }

    /// Table seats still at the table, ascending.
    pub fn active_seats(&self) -> &[Seat] {
        &self.active
    }

    /// Scores of the active seats, in the order the next hand sees them.
    /// This is what `new_hand` takes, so the seat count of the hand it
    /// deals shrinks as seats are eliminated (C5).
    pub fn active_scores(&self) -> Vec<i32> {
        self.active
            .iter()
            .map(|seat| self.scores[seat.index() as usize])
            .collect()
    }

    /// The dealer's seat *within the next hand*, i.e. its position in the
    /// active slice. `new_hand` indexes into the score line it is handed,
    /// so a table dealer on seat 3 of a table down to two seats deals as
    /// hand seat 1.
    ///
    /// `dealer` rotates by one among the seats that played the last hand,
    /// so it can point at a seat that hand eliminated; the deal then
    /// passes on to the next seat still at the table.
    pub fn hand_dealer(&self) -> Seat {
        let mut seat = self.dealer;
        for _ in 0..self.seats_count {
            if let Some(pos) = self.active.iter().position(|s| *s == seat) {
                return Seat::new(pos as u8);
            }
            seat = seat.next(self.seats_count);
        }
        panic!("no seat left at the table to deal the next hand");
    }

    /// The table seat sitting at `hand_seat` of the current hand. The
    /// inverse of the `active_scores` ordering, used to route a hand's
    /// turns, points and observations back to the right player (C5).
    pub fn table_seat(&self, hand_seat: Seat) -> Seat {
        match self.active.get(hand_seat.index() as usize) {
            Some(seat) => *seat,
            None => panic!(
                "hand seat {} outside the {} active seats",
                hand_seat.index(),
                self.active.len()
            ),
        }
    }

    /// Fold a hand's result into the running scores, bump the hand count
    /// and rotate the dealer to the next active seat (rule 16). `result`
    /// carries one entry per *active* seat, since that is the hand that
    /// was dealt. Consults the rule set's `match_status` with the active
    /// seats' new scores and updates `self.status`, then drops any seat
    /// the hand put over the limit.
    pub fn finish_hand<R: RuleSet>(&mut self, rules: &R, result: &HandResult) {
        assert_eq!(
            result.points.len(),
            self.active.len(),
            "HandResult has wrong seat count"
        );
        for (seat, add) in self.active.iter().zip(result.points.iter()) {
            self.scores[seat.index() as usize] += *add;
        }
        self.hands_played += 1;

        // Status is read off the active seats only, so rule 16's
        // all-out-together tie-break ranks the seats that were still at
        // the table rather than one eliminated hands ago.
        self.status = match rules.match_status(&self.active_scores()) {
            MatchStatus::Winner(hand_seat) => MatchStatus::Winner(self.table_seat(hand_seat)),
            MatchStatus::InProgress => MatchStatus::InProgress,
        };

        // Rotate before dropping anyone, so the dealer keeps moving by
        // exactly one seat per hand among the seats that just played.
        self.dealer = self.next_active_after(self.dealer);
        self.active = self
            .active
            .iter()
            .copied()
            .filter(|seat| still_at_table(rules, self.scores[seat.index() as usize]))
            .collect();
    }

    pub fn is_finished(&self) -> bool {
        !matches!(self.status, MatchStatus::InProgress)
    }

    /// The first active seat strictly after `from`, walking round the
    /// table. With nobody left at the table it comes back round to the
    /// plain `+1`, which is only reachable on an all-out-together finish
    /// where no further hand is dealt.
    fn next_active_after(&self, from: Seat) -> Seat {
        let mut seat = from.next(self.seats_count);
        for _ in 0..self.seats_count {
            if self.active.contains(&seat) {
                return seat;
            }
            seat = seat.next(self.seats_count);
        }
        seat
    }
}

/// Does a seat on `score` points stay at the table?
///
/// The limit is a rule (rule 12: out above 100), so it belongs to
/// `conga-rules` and `RuleSet` exposes it only through `match_status`.
/// Asking about the pair `[score, 0]` gets the answer without copying
/// the number into this crate: a seat on 0 points is in by construction,
/// since that is where every match starts, so `InProgress` means two
/// seats are in and `score` is one of them, while a `Winner` means the
/// 0 is the only one left and `score` is out.
fn still_at_table<R: RuleSet>(rules: &R, score: i32) -> bool {
    matches!(rules.match_status(&[score, 0]), MatchStatus::InProgress)
}
