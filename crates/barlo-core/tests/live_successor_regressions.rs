// Exact synthetic regressions for the source-proven client native repairs.
use successor_sim::{Back, BlindKind, Game, HandType, Stake};
fn fresh(kind: BlindKind) -> Game {
    let mut g = Game::new_run("TEST", Back::Red, Stake::White);
    g.step_observed("select".parse().unwrap()).unwrap();
    g.blind.kind = Some(kind);
    g.blind.triggered = true;
    g
}
#[test]
fn plant_discard_clears_flag() {
    let mut g = fresh(BlindKind::Plant);
    g.step_observed("discard 3".parse().unwrap()).unwrap();
    assert!(!g.blind.triggered)
}
#[test]
fn psychic_preview_true_without_play() {
    let mut g = fresh(BlindKind::Psychic);
    g.blind.triggered = false;
    g.step_observed("discard 3".parse().unwrap()).unwrap();
    assert!(g.blind.triggered);
    assert_eq!(g.round.hands_played, 0.0)
}
#[test]
fn arm_preview_no_level_change() {
    let mut g = fresh(BlindKind::Arm);
    g.hands[HandType::HighCard].level = 2.;
    g.step_observed("discard 1".parse().unwrap()).unwrap();
    assert!(g.blind.triggered);
    assert_eq!(g.hands[HandType::HighCard].level, 2.0)
}
#[test]
fn ox_preview_no_cash_change() {
    let mut g = fresh(BlindKind::Ox);
    g.round.most_played_hand = HandType::HighCard;
    let dollars = g.run.dollars;
    g.step_observed("discard 1".parse().unwrap()).unwrap();
    assert!(g.blind.triggered);
    assert_eq!(g.run.dollars, dollars)
}
#[test]
fn disabled_plant_does_not_change_flag() {
    let mut g = fresh(BlindKind::Plant);
    g.blind.disabled = true;
    g.step_observed("discard 3".parse().unwrap()).unwrap();
    assert!(g.blind.triggered)
}
use successor_sim::{Spectral, card::Consumable, inject::Inject};
#[test]
fn creators_keep_owned_cards_with_vanilla_false_flag() {
    for (kind, count) in [
        (Spectral::Familiar, 3),
        (Spectral::Grim, 2),
        (Spectral::Incantation, 4),
    ] {
        let mut g = Game::new_run("TEST", Back::Red, Stake::White);
        g.step_observed("select".parse().unwrap()).unwrap();
        g.inject(Inject::Consumable {
            card: Consumable::Spectral(kind),
            edition: None,
        });
        let id = g.to_dump()["sort_id"].as_u64().unwrap();
        let before = g.areas.hand.cards.len() + g.areas.deck.len() + g.areas.discard.len();
        g.step_observed("use 0 0".parse().unwrap()).unwrap();
        let d = g.to_dump();
        let mut new = Vec::new();
        for k in ["hand", "deck", "discard"] {
            for c in d[k].as_array().unwrap() {
                if c["sort_id"].as_u64().unwrap() > id {
                    new.push(c)
                }
            }
        }
        assert_eq!(new.len(), count);
        assert!(
            new.iter()
                .all(|c| c["added_to_deck"].as_bool() == Some(false))
        );
        assert_eq!(
            g.areas.hand.cards.len() + g.areas.deck.len() + g.areas.discard.len(),
            before + count - 1
        );
    }
}

use successor_sim::game::{BlindSlot, OrbitalChoices, PerBlind};
#[test]
fn orbital_choices_use_ante_keys_not_visit_order() {
    let mut game = Game::new_run("TEST", Back::Red, Stake::White);
    let mut lower = OrbitalChoices {
        ante: 0,
        hands: PerBlind::all(Some(HandType::Pair)),
    };
    lower.hands[BlindSlot::Big] = Some(HandType::Flush);
    let initial = game.tags.orbital_choices[0];
    game.tags.orbital_choices.push(lower);
    let reversed = game.to_dump();
    assert_eq!(reversed["orbital_choices"][0]["ante"].as_i64(), Some(0));
    assert_eq!(
        reversed["orbital_choices"][0]["Big"].as_str(),
        Some("Flush")
    );
    assert_eq!(
        reversed["orbital_choices"][1]["ante"].as_i64(),
        Some(initial.ante as i64)
    );
    game.tags.orbital_choices.swap(0, 1);
    assert_eq!(reversed, game.to_dump());
    assert_eq!(Game::from_dump(&reversed).unwrap().to_dump(), reversed);
    game.tags.orbital_choices[0].hands[BlindSlot::Big] = Some(HandType::Straight);
    assert_ne!(reversed, game.to_dump());
    let mut duplicate = reversed.clone();
    let entry = duplicate["orbital_choices"][0].clone();
    duplicate["orbital_choices"]
        .as_array_mut()
        .unwrap()
        .push(entry);
    assert!(Game::from_dump(&duplicate).is_err());
}
