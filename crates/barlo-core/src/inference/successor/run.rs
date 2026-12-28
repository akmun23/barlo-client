//! Rebuild observed beliefs from the companion's self-contained journal.
//! Never certify a dump by clearing raw_history_unknown.
use super::{Inputs, config, unsupported};
use crate::Result;
use serde::Deserialize;
use serde_json::Value;
use successor_sim::{Action, Game, balatro::BalEnv};
pub(super) mod public_run_v2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    n: usize,
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    version: u32,
    known: bool,
    count: Option<usize>,
    events: Option<Vec<Event>>,
}

impl Inputs {
    pub fn from_dump(dump: &Value) -> Result<Self> {
        let evidence = &dump["az"]["public_run"];
        if evidence["version"] == 2 {
            let (game, joker, hand) = public_run_v2::replay(dump).map_err(|e| unsupported(&e))?;
            let mut env = BalEnv::from_game(game, config(), joker, hand)
                .map_err(|e| unsupported(&e.to_string()))?;
            return Self::read(&mut env);
        }
        if evidence["version"] != 1 {
            return Err(unsupported(
                "repair the Client Bridge Mod in Setup, restart Balatro and start a new run (public-run v1 required)",
            ));
        }
        let journal: Journal = serde_json::from_value(evidence.clone())
            .map_err(|_| unsupported("invalid public-run journal"))?;
        if journal.version != 1 || !journal.known {
            return Err(unsupported(
                "run history unknown. Start a new run with the bridge active",
            ));
        }
        let events = journal
            .events
            .ok_or_else(|| unsupported("missing transition evidence"))?;
        if events.len() > 12000 || Some(events.len()) != journal.count {
            return Err(unsupported("incomplete transition history"));
        }
        let live = Game::from_dump(dump).map_err(|e| unsupported(&e.to_string()))?;
        let mut game = live.restart_with_profile();
        game.set_tracing(false);
        let (mut joker, mut hand) = (false, false);
        for (i, event) in events.iter().enumerate() {
            if event.n != i + 1 || event.code.len() > 64 || game.is_terminal() {
                return Err(unsupported("missing or out-of-sequence transition"));
            }
            match event.code.as_str() {
                "reorder_hand" if !hand && game.areas.hand.cards.len() >= 2 => hand = true,
                "reorder_jokers" if !joker && game.areas.jokers.len() >= 2 => joker = true,
                code => {
                    let action: Action = code
                        .parse()
                        .map_err(|_| unsupported("unknown transition action"))?;
                    game.step_observed(action).map_err(|e| {
                        unsupported(&format!("cannot replay transition {}: {e}", event.n))
                    })?;
                    if successor_sim::balatro::actor_capacity_overflow(&game)
                        || game.hypothetical_sort_error()
                    {
                        return Err(unsupported(&format!(
                            "unsupported public evidence or zone overflow at transition {}",
                            event.n
                        )));
                    }
                    match action {
                        Action::MoveHand { .. } | Action::SortHand(_) => (),
                        Action::MoveJoker { .. } => joker = true,
                        _ => {
                            joker = false;
                            hand = false;
                        }
                    }
                }
            }
        }
        // Compare in the simulator's canonical dump representation. Neither
        // arbitrary wrapper fields nor private simulator-only beliefs enter it.
        let mut observed = live.to_dump();
        let mut replayed = game.to_dump();
        // These simulator-only results come from step_observed. The bridge
        // lacks them and the raw importer otherwise synthesizes zero. When
        // provided, require a complete matching set.
        let results = [
            "last_hand_score",
            "last_hand_chips",
            "last_hand_mult",
            "last_hand_blind",
        ];
        if results.iter().all(|k| dump.get(*k).is_none()) {
            for key in results {
                observed.as_object_mut().unwrap().remove(key);
                replayed.as_object_mut().unwrap().remove(key);
            }
        } else if results.iter().any(|k| !dump[*k].is_number()) {
            return Err(unsupported("incomplete hand result evidence"));
        }
        if observed != replayed {
            let field = observed
                .as_object()
                .and_then(|o| o.keys().find(|k| observed[*k] != replayed[*k]))
                .map_or("state", String::as_str);
            return Err(unsupported(&format!(
                "run history unknown: replay differs at {field}. No advice for this state"
            )));
        }
        let mut env = BalEnv::from_game(game, config(), joker, hand)
            .map_err(|e| unsupported(&e.to_string()))?;
        Self::read(&mut env)
    }
}
