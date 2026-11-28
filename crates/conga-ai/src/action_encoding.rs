//! Action-class encoding for the policy head (m7 slice 5c).
//!
//! Each `Action` maps to a small integer class so the classifier's
//! `[f32; NUM_ACTION_CLASSES]` output can be indexed by legal actions.
//! The vocabulary is deliberately coarse — meld-identity differences
//! within a `LayMeld` are collapsed and `AddToMeld`'s `meld_index` is
//! dropped. This is enough for a policy clone of the ladder-top agents
//! whose choices between fine meld variants are already well-covered
//! by the engine's canonical action order.
//!
//! Layout (123 classes total):
//!
//! | Range       | Class                              |
//! | ---         | ---                                |
//! | 0           | `DrawStock`                        |
//! | 1           | `DrawDiscard`                      |
//! | 2..42       | `Discard(card)` by card index      |
//! | 42..82      | `Close(card)` by card index        |
//! | 82..122     | `AddToMeld { card, _ }` by card    |
//! | 122         | `LayMeld(_)` (any meld)            |
//! | 123         | `Pass`                             |
//!
//! `action_class` returns `Some(class)` for every `Action` the engine
//! can emit, which is why `NUM_ACTION_CLASSES = 124`.

use conga_core::Action;

/// Number of discrete action classes exposed to the policy head.
pub const NUM_ACTION_CLASSES: usize = 124;

const CLASS_DRAW_STOCK: usize = 0;
const CLASS_DRAW_DISCARD: usize = 1;
const CLASS_DISCARD_BASE: usize = 2;
const CLASS_CLOSE_BASE: usize = 42;
const CLASS_ADD_TO_MELD_BASE: usize = 82;
const CLASS_LAY_MELD: usize = 122;
const CLASS_PASS: usize = 123;

/// Map an `Action` to its discrete class in `0..NUM_ACTION_CLASSES`.
pub fn action_class(action: &Action) -> usize {
    match action {
        Action::DrawStock => CLASS_DRAW_STOCK,
        Action::DrawDiscard => CLASS_DRAW_DISCARD,
        Action::Discard(card) => CLASS_DISCARD_BASE + card.index() as usize,
        Action::Close(card) => CLASS_CLOSE_BASE + card.index() as usize,
        Action::AddToMeld { card, .. } => CLASS_ADD_TO_MELD_BASE + card.index() as usize,
        Action::LayMeld(_) => CLASS_LAY_MELD,
        Action::Pass => CLASS_PASS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conga_core::{Card, Hand, Meld, MeldKind, Rank, Suit};

    fn c(suit: Suit, rank: u8) -> Card {
        Card::new(suit, Rank::new(rank).unwrap())
    }

    #[test]
    fn class_ranges_are_distinct() {
        let classes = [
            action_class(&Action::DrawStock),
            action_class(&Action::DrawDiscard),
            action_class(&Action::Discard(c(Suit::Clubs, 1))),
            action_class(&Action::Close(c(Suit::Clubs, 1))),
            action_class(&Action::AddToMeld {
                card: c(Suit::Clubs, 1),
                meld_index: 0,
            }),
            action_class(&Action::LayMeld(Meld {
                kind: MeldKind::Set,
                cards: Hand::EMPTY,
            })),
            action_class(&Action::Pass),
        ];
        let mut sorted = classes.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), classes.len());
    }

    #[test]
    fn every_class_in_range() {
        let cards = [c(Suit::Clubs, 1), c(Suit::Hearts, 10), c(Suit::Spades, 7)];
        for card in cards {
            assert!(action_class(&Action::Discard(card)) < NUM_ACTION_CLASSES);
            assert!(action_class(&Action::Close(card)) < NUM_ACTION_CLASSES);
            assert!(
                action_class(&Action::AddToMeld {
                    card,
                    meld_index: 0,
                }) < NUM_ACTION_CLASSES
            );
        }
        assert!(action_class(&Action::Pass) == 123);
        assert!(
            action_class(&Action::LayMeld(Meld {
                kind: MeldKind::Set,
                cards: Hand::EMPTY,
            })) == 122
        );
    }

    #[test]
    fn discard_and_close_separated_by_40() {
        let card = c(Suit::Hearts, 5);
        assert_eq!(
            action_class(&Action::Close(card)) - action_class(&Action::Discard(card)),
            40
        );
    }
}
