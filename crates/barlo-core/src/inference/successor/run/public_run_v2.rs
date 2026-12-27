//! Versioned local live evidence. Profile unlocks are public and ordered, not
//! guessed from a final roster. A fixed per-run card-ID origin is witnessed at
//! the initial decision, and all canonical equality checks remain strict.
use serde_json::{Value, json};
use successor_sim::{Action, Game};
#[path = "buffoon_art.rs"]
mod art;
#[path = "sort_id_translation.rs"]
mod ids;
const MAX_EVENTS: usize = 12000;
fn keys(v: &Value, expected: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == expected.len() && expected.iter().all(|k| o.contains_key(*k)))
}
fn names(v: &Value) -> Result<Vec<String>, String> {
    let a = v.as_array().ok_or("profile list must be array")?;
    if a.len() > 1024 {
        return Err("profile list exceeds bound".into());
    }
    let mut x = Vec::new();
    for v in a {
        let s = v
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
            .ok_or("invalid profile key")?;
        if x.last().is_some_and(|p: &String| p.as_str() >= s) {
            return Err("noncanonical profile key order".into());
        }
        x.push(s.into());
    }
    Ok(x)
}
fn profile(v: &Value) -> Result<(Vec<String>, Vec<String>), String> {
    if !keys(v, &["locked", "tags_locked"]) {
        return Err("malformed profile witness".into());
    }
    Ok((names(&v["locked"])?, names(&v["tags_locked"])?))
}
fn profile_template(dump: &Value, p: &(Vec<String>, Vec<String>)) -> Result<Game, String> {
    let mut x = dump.clone();
    x["locked"] = json!(p.0);
    x["tags_locked"] = json!(p.1);
    let game = Game::from_dump(&x).map_err(|e| e.to_string())?;
    let canon = game.to_dump();
    if canon["locked"] != x["locked"] || canon["tags_locked"] != x["tags_locked"] {
        return Err("unsupported profile key".into());
    }
    Ok(game)
}
fn subset(a: &[String], b: &[String]) -> bool {
    a.iter().all(|x| b.binary_search(x).is_ok())
}
fn first_regular_buffoon(game: &Game) -> Option<u64> {
    let d = game.to_dump();
    if d["ante"].as_i64() != Some(1)
        || d["round"].as_i64() != Some(1)
        || d["state"].as_str() != Some("SHOP")
        || d["first_shop_buffoon"].as_bool() != Some(true)
        || d["used_packs"][0].as_str() != Some("p_buffoon_normal_1")
    {
        return None;
    }
    d["shop_booster"].as_array()?.iter().find(|v| {
        v["key"].as_str() == Some("p_buffoon_normal_1")
            && v["ability"]["booster_pos"].as_i64() == Some(1)
    })?["sort_id"]
        .as_u64()
}
// Only the named vanilla display callbacks that the bridge explicitly
// observes may consume allocator IDs without moving an owned card. The
// original fixed card-ID origin remains unchanged across every event.
fn ui_allocator_event(game: &mut Game, code: &str, offset: u64) -> Result<(), String> {
    let parts: Vec<_> = code.split(' ').collect();
    if parts.len() != 5 || parts[0] != "ui_alloc" {
        return Err("malformed UI allocator event".into());
    }
    let number = |s: &str| {
        s.parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == s)
            .ok_or("invalid UI allocator counter")
    };
    let before = number(parts[2])?;
    let after = number(parts[3])?;
    let count = number(parts[4])?;
    let owned = game.areas.deck.len()
        + game.areas.hand.cards.len()
        + game.areas.play.len()
        + game.areas.discard.len();
    let bound = match parts[1] {
        "view_deck" if count == owned as u64 => 512,
        "used_vouchers"
            if game.to_dump()["used_vouchers"]
                .as_array()
                .is_some_and(|v| v.len() as u64 == count) =>
        {
            32
        }
        "hand_tip" => 5,
        "usage" => 10,
        "collection_jokers"
        | "collection_tarots"
        | "collection_boosters"
        | "collection_planets"
        | "collection_spectrals"
        | "collection_vouchers"
        | "collection_seals"
        | "collection_enhance"
        | "collection_editions"
        | "collection_decks"
        | "collection_joker_page"
        | "collection_tarot_page"
        | "collection_spectral_page"
        | "collection_booster_page"
        | "collection_voucher_page" => 512,
        _ => return Err("unsupported UI allocator source or count".into()),
    };
    if count == 0 || count > bound || before.checked_add(count) != Some(after) {
        return Err("UI allocator count mismatch".into());
    }
    let before = before
        .checked_sub(offset)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("UI allocator before origin")?;
    let after = after
        .checked_sub(offset)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("UI allocator after origin")?;
    if game.areas.last_id != before || after <= before {
        return Err("UI allocator before-counter mismatch".into());
    }
    game.areas.last_id = after;
    Ok(())
}

/// Exact replay, returns native-coordinate Game and legal reorder gates. Input
/// dump is never rewritten or exposed as actor observations.
pub fn replay(dump: &Value) -> Result<(Game, bool, bool), String> {
    let j = &dump["az"]["public_run"];
    if !keys(
        j,
        &[
            "version",
            "known",
            "count",
            "events",
            "initial_profile",
            "initial_sort_id",
            "first_buffoon_art",
        ],
    ) || j["version"].as_u64() != Some(2)
        || j["known"].as_bool() != Some(true)
    {
        return Err("malformed or unknown public-run v2".into());
    }
    let events = j["events"]
        .as_array()
        .ok_or("missing transition evidence")?;
    if events.len() > MAX_EVENTS || j["count"].as_u64() != Some(events.len() as u64) {
        return Err("incomplete transition history".into());
    }
    let mut locks = profile(&j["initial_profile"])?;
    let mut game = profile_template(dump, &locks)?.restart_with_profile();
    game.set_tracing(false);
    let live = Game::from_dump(dump).map_err(|e| e.to_string())?;
    let native_initial = game.to_dump()["sort_id"]
        .as_u64()
        .ok_or("missing native origin")?;
    let offset = j["initial_sort_id"]
        .as_u64()
        .ok_or("missing initial sort ID witness")?
        .checked_sub(native_initial)
        .ok_or("negative ID origin")?;
    let bound_art = if j["first_buffoon_art"].is_null() {
        None
    } else {
        let a = &j["first_buffoon_art"];
        if !keys(a, &["sort_id", "slot", "variant"])
            || a["slot"].as_u64() != Some(1)
            || a["variant"].as_str() != Some("p_buffoon_normal_2")
        {
            return Err("malformed first Buffoon art witness".into());
        }
        Some(
            a["sort_id"]
                .as_u64()
                .ok_or("missing Buffoon ID")?
                .checked_sub(offset)
                .ok_or("invalid Buffoon ID")?,
        )
    };
    let (mut joker, mut hand) = (false, false);
    let mut witnessed_art = false;
    for (i, event) in events.iter().enumerate() {
        if event["n"].as_u64() != Some((i + 1) as u64) || game.is_terminal() {
            return Err("missing/out-of-sequence transition".into());
        }
        if keys(event, &["n", "profile"]) {
            let next = profile(&event["profile"])?;
            if next == locks || !subset(&next.0, &locks.0) || !subset(&next.1, &locks.1) {
                return Err("nonmonotonic or duplicate profile update".into());
            }
            let template = profile_template(dump, &next)?;
            game.history.locked = template.history.locked;
            game.history.locked_tags = template.history.locked_tags;
            locks = next;
            continue;
        }
        if !keys(event, &["n", "code"]) {
            return Err("malformed transition event".into());
        }
        let code = event["code"]
            .as_str()
            .filter(|s: &&str| s.len() <= 64)
            .ok_or("invalid transition action")?;
        if code.starts_with("ui_alloc ") {
            ui_allocator_event(&mut game, code, offset)?;
            continue;
        }
        match code {
            "reorder_hand" if !hand && game.areas.hand.cards.len() >= 2 => hand = true,
            "reorder_jokers" if !joker && game.areas.jokers.len() >= 2 => joker = true,
            _ => {
                let action: Action = code.parse().map_err(|_| "unknown transition action")?;
                game.step_observed(action)
                    .map_err(|e| format!("cannot replay transition {}: {e}", i + 1))?;
                if successor_sim::balatro::actor_capacity_overflow(&game)
                    || game.hypothetical_sort_error()
                {
                    return Err("unsupported public evidence or zone overflow".into());
                }
                match action {
                    Action::MoveHand { .. } | Action::SortHand(_) => (),
                    Action::MoveJoker { .. } => joker = true,
                    _ => {
                        joker = false;
                        hand = false
                    }
                }
            }
        }
        if let Some(id) = bound_art {
            if first_regular_buffoon(&game) == Some(id) {
                witnessed_art = true
            }
        }
    }
    if bound_art.is_some() && !witnessed_art {
        return Err("first Buffoon art does not bind to original replay slot".into());
    }
    let mut observed = live.to_dump();
    let mut replayed = game.to_dump();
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
        return Err("incomplete hand result evidence".into());
    }
    let (mut norm, actual_offset) = ids::translated_live_ids(&observed, &replayed)
        .ok_or("nonuniform card identity allocation")?;
    if actual_offset != offset {
        return Err("card identity origin changed".into());
    }
    if norm != replayed {
        if let Some(id) = bound_art {
            if let Some((exact, _, _)) = art::exact_first_buffoon_art(&norm, &replayed, Some(id)) {
                norm = exact;
            }
        }
    }
    if norm != replayed {
        let field = norm
            .as_object()
            .and_then(|o| o.keys().find(|k| norm[*k] != replayed[*k]))
            .map_or("state", String::as_str);
        return Err(format!(
            "run history unknown: replay differs at {field}. No advice for this state"
        ));
    }
    Ok((game, joker, hand))
}
#[cfg(test)]
mod tests {
    use super::*;
    use successor_sim::{Back, Stake};
    fn root() -> (Value, Game) {
        let game = Game::new_run("TEST", Back::Red, Stake::White);
        let mut d = game.to_dump();
        d["locked"] = json!(["j_joker"]);
        d["tags_locked"] = json!(["tag_rare"]);
        let g = Game::from_dump(&d).unwrap().restart_with_profile();
        (g.to_dump(), g)
    }
    fn evidence(d: &mut Value, initial: &Value, events: Vec<Value>, offset: u64) {
        d["az"] = json!({"steamodded":false,"public_run":{"version":2,"known":true,"count":events.len(),"events":events,"initial_profile":{"locked":initial["locked"],"tags_locked":initial["tags_locked"]},"initial_sort_id":initial["sort_id"].as_u64().unwrap()+offset,"first_buffoon_art":null}});
        for k in [
            "deck",
            "hand",
            "discard",
            "jokers",
            "consumables",
            "shop_jokers",
            "shop_vouchers",
            "shop_booster",
            "pack_cards",
        ] {
            if let Some(a) = d[k].as_array_mut() {
                for x in a {
                    x["sort_id"] = json!(x["sort_id"].as_u64().unwrap() + offset);
                }
            }
        }
        d["sort_id"] = json!(d["sort_id"].as_u64().unwrap() + offset)
    }
    #[test]
    fn profile_change_and_constant_origin() {
        let (init, mut game) = root();
        game.step_observed("select".parse().unwrap()).unwrap();
        let unlocked = (Vec::new(), Vec::new());
        let template = profile_template(&game.to_dump(), &unlocked).unwrap();
        game.history.locked = template.history.locked;
        game.history.locked_tags = template.history.locked_tags;
        game.step_observed("discard 1".parse().unwrap()).unwrap();
        let mut d = game.to_dump();
        let e = vec![
            json!({"n":1,"code":"select"}),
            json!({"n":2,"profile":{"locked":[],"tags_locked":[]}}),
            json!({"n":3,"code":"discard 1"}),
        ];
        evidence(&mut d, &init, e, 186);
        let (g, _, _) = replay(&d).unwrap();
        assert_eq!(g.to_dump(), game.to_dump());
        let mut bad = d.clone();
        bad["az"]["public_run"]["initial_sort_id"] = json!(0);
        assert!(replay(&bad).is_err());
        let mut bad = d.clone();
        bad["az"]["public_run"]["events"][1]["profile"]["locked"] =
            json!(["j_joker", "j_ice_cream"]);
        assert!(replay(&bad).is_err());
        let mut bad = d.clone();
        bad["az"]["public_run"]["events"][1]["profile"]["locked"] = json!(["j_unknown"]);
        assert!(replay(&bad).is_err());
        let mut bad = d.clone();
        bad["az"]["public_run"]["events"][1]["profile"]["locked"] = json!(["j_joker"]);
        assert!(replay(&bad).is_err());
    }
    #[test]
    fn zero_origin_and_missing_event_refused() {
        let (init, mut game) = root();
        let mut d = init.clone();
        evidence(&mut d, &init, vec![], 186);
        assert!(replay(&d).is_ok());
        game.step_observed("select".parse().unwrap()).unwrap();
        let mut d = game.to_dump();
        evidence(&mut d, &init, vec![], 186);
        assert!(replay(&d).is_err());
    }

    #[test]
    fn first_buffoon_art_survives_other_pack_and_shop_close() {
        // Existing Python/Rust shop witness, with the observed action mask encoded
        // using Action's decimal bitset representation.
        let mut game = Game::new_run("BBET95AQ", Back::Blue, Stake::Gold);
        let initial = game.to_dump();
        let mut events = Vec::new();
        for code in ["select", "move_hand 5 6", "play 103", "cash_out"] {
            game.step_observed(code.parse().unwrap()).unwrap();
            events.push(json!({"n":events.len()+1,"code":code}));
        }
        let id = first_regular_buffoon(&game).expect("known first normal Buffoon shop");
        // Open the other booster; skip it; leave the first Buffoon unbought;
        // then enter the next blind (native new_round clears the used-pack slot).
        for code in [
            None,
            Some("open 1"),
            Some("skip_pack"),
            Some("end_shop"),
            Some("select"),
        ] {
            if let Some(code) = code {
                game.step_observed(code.parse().unwrap()).unwrap();
                events.push(json!({"n":events.len()+1,"code":code}));
            }
            let mut d = game.to_dump();
            if d["used_packs"][0].as_str() == Some("p_buffoon_normal_1") {
                d["used_packs"][0] = json!("p_buffoon_normal_2");
                for card in d["shop_booster"].as_array_mut().unwrap() {
                    if card["sort_id"].as_u64() == Some(id) {
                        card["key"] = json!("p_buffoon_normal_2");
                    }
                }
            }
            evidence(&mut d, &initial, events.clone(), 186);
            d["az"]["public_run"]["first_buffoon_art"] =
                json!({"sort_id":id+186,"slot":1,"variant":"p_buffoon_normal_2"});
            let decoded = replay(&d).unwrap_or_else(|e| panic!("after {code:?}: {e}"));
            assert_eq!(decoded.0.to_dump(), game.to_dump());
            let mut wrong = d.clone();
            wrong["az"]["public_run"]["first_buffoon_art"]["sort_id"] = json!(id + 187);
            assert!(
                replay(&wrong).is_err(),
                "wrong physical witness after {code:?}"
            );
        }
    }

    #[test]
    fn permanent_display_events_are_ordered_gaps_not_id_rebases() {
        let (initial, mut game) = root();
        let offset = 186_u64;
        let copies = u32::try_from(game.areas.deck.len()).unwrap();
        let start = game.areas.last_id;
        let mut events = Vec::new();
        for (source, count) in [
            ("view_deck", copies),
            ("view_deck", copies),
            ("hand_tip", 3),
            ("usage", 2),
            ("collection_jokers", 20),
        ] {
            let before = u64::from(game.areas.last_id) + offset;
            game.areas.last_id += count;
            let after = u64::from(game.areas.last_id) + offset;
            events.push(json!({"n":events.len()+1,"code":format!("ui_alloc {source} {before} {after} {count}")}));
        }
        assert_eq!(game.areas.last_id, start + 2 * copies + 25);
        game.step_observed("select".parse().unwrap()).unwrap();
        events.push(json!({"n":events.len()+1,"code":"select"}));
        let mut dump = game.to_dump();
        evidence(&mut dump, &initial, events, offset);
        assert_eq!(replay(&dump).unwrap().0.to_dump(), game.to_dump());
        let first = u64::from(start) + offset;
        let bad = [
            format!(
                "ui_alloc view_deck {first} {} {}",
                first + u64::from(copies) - 1,
                copies - 1
            ),
            format!(
                "ui_alloc unknown {first} {} {}",
                first + u64::from(copies),
                copies
            ),
            format!(
                "ui_alloc view_deck {} {} {}",
                first + 1,
                first + 1 + u64::from(copies),
                copies
            ),
            format!("ui_alloc hand_tip {first} {} 6", first + 6),
            format!("ui_alloc usage {first} {} 11", first + 11),
        ];
        for code in bad {
            let mut d = dump.clone();
            d["az"]["public_run"]["events"][0]["code"] = json!(code);
            assert!(replay(&d).is_err());
        }
        let mut d = dump.clone();
        d["hand"][0]["sort_id"] = json!(999);
        assert!(replay(&d).is_err());
    }
}
