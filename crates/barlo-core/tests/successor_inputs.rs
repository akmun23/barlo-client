use barlo_core::inference::successor::{Inputs, config};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use successor_sim::balatro::{BalEnv, load_starts};

fn environment(script: &str, unknown: bool) -> BalEnv {
    let mut start = load_starts(script, &[script.lines().count() - 1])
        .unwrap()
        .pop()
        .unwrap();
    if unknown {
        // A table snapshot alone cannot certify public history.
        start.game = successor_sim::Game::from_dump(&start.game.to_dump()).unwrap();
    }
    let mut env = BalEnv::try_new(successor_sim::balatro::BalConfig {
        record: true,
        ..config()
    })
    .unwrap();
    env.set_start(Some(start.into()), false);
    env.reset_index(0).unwrap();
    env
}

#[test]
fn rejects_missing_run_evidence() {
    let mut env = environment("seed TEST deck b_red stake 1", true);
    assert!(
        Inputs::read(&mut env)
            .err()
            .unwrap()
            .to_string()
            .contains("history unknown")
    );
}

#[test]
fn python_inputs_bit_exact() {
    let scripts: BTreeMap<String, String> =
        serde_json::from_str(include_str!("data/successor/scripts.json")).unwrap();
    let mut expected: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_str(include_str!("data/successor/inputs.json")).unwrap();
    for (name, script) in scripts {
        let mut row = expected.remove(&name).unwrap();
        let x = Inputs::read(&mut environment(&script, false)).unwrap();
        macro_rules! check {
            ($key:literal,$array:expr) => {{
                let mut h = Sha256::new();
                for v in $array.iter() {
                    h.update(v.to_le_bytes());
                }
                assert_eq!(
                    hex::encode(h.finalize()),
                    row.remove($key).unwrap(),
                    "{name} {}",
                    $key
                );
            }};
        }
        check!("obs", x.obs);
        check!("sel", x.sel);
        check!("mask", x.mask);
        check!("specs", x.specs.as_flattened());
        check!("hctx", x.hctx);
        check!("glob", x.glob);
        check!("items", x.items.as_flattened());
        check!("plays", x.plays);
        check!("values", x.values.as_flattened());
        check!("history", x.history);
        check!("zone_counts", x.zone_counts);
        check!("order_picks", x.order_picks.as_flattened());
        check!("order_features", x.order_features.as_flattened());
        check!("order_valid", x.order_valid.map(u8::from));
        check!("order_selector", x.order_selector);
        check!("order_masks", x.order_masks);
        check!("input_public_history", x.encoder_history());
        let (glob, fool) = x.encoder_global();
        check!("input_glob", glob);
        check!("input_fool", [fool]);
        check!("input_forced", [x.forced()]);
        assert_eq!(
            pointer_digest(&x),
            row.remove("pointer").unwrap(),
            "{name} pointer facts"
        );
        assert!(row.is_empty());
    }
    assert!(expected.is_empty());
}

fn pointer_digest(x: &Inputs) -> String {
    let mut h = Sha256::new();
    let mut selectors: Vec<_> = (0..153)
        .filter_map(|a| successor_sim::balatro::sel_verb_index(a).map(|v| (v, a)))
        .collect();
    selectors.sort_unstable();
    assert_eq!(selectors.len(), 33);
    for (v, a) in selectors {
        if x.mask[a] == 0 || x.specs[v][1] < 0 {
            continue;
        }
        let mut prefix = vec![];
        loop {
            let facts = x.pointer_facts(a, &prefix).unwrap();
            h.update(facts.allow.map(u8::from));
            for value in facts
                .leads
                .as_flattened()
                .iter()
                .chain(facts.orders.as_flattened())
            {
                h.update(value.to_le_bytes());
            }
            h.update(facts.hand.to_le_bytes());
            let slot = facts.allow.iter().position(|&b| b).unwrap();
            if slot == 24 {
                break;
            }
            prefix.push(slot as i32);
        }
    }
    hex::encode(h.finalize())
}

#[test]
fn rejects_private_environment_and_illegal_prefixes() {
    let mut cfg = config();
    cfg.hide_face_down = false;
    let mut private = BalEnv::try_new(cfg).unwrap();
    assert!(Inputs::read(&mut private).is_err());
    let mut env = environment("seed TEST deck b_red stake 1\nselect", false);
    let x = Inputs::read(&mut env).unwrap();
    assert!(x.pointer_facts(153, &[]).is_err());
    assert!(x.pointer_facts(152, &[0, 0]).is_err());
    assert!(x.pointer_facts(152, &[24]).is_err());
    assert!(x.pointer_facts(152, &[-1]).is_err());
    assert!(x.pointer_facts(1, &[0, 1, 2, 3, 4, 5]).is_err());
}

#[test]
fn native_tables_match_python_receipt() {
    use successor_sim::balatro as b;
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../src/inference/successor/schema.json")).unwrap();
    let actions: Vec<_> = (0..b::N_ACTIONS)
        .map(|a| b::action_name(a).unwrap())
        .collect();
    assert_eq!(schema["actions"], serde_json::json!(actions));
    let selectors = schema["selectors"].as_array().unwrap();
    assert_eq!(selectors.len(), b::N_SEL_VERBS);
    for (a, name) in actions.iter().enumerate() {
        assert_eq!(
            b::sel_verb_index(a),
            selectors.iter().position(|v| v == name)
        );
    }
    assert_eq!(
        schema["actor_zones"],
        serde_json::json!(b::ACTOR_ZONE_LIMITS)
    );
    assert_eq!(
        schema["fool_center_map"],
        serde_json::json!(b::public_fool_center_map())
    );
    assert_eq!(
        schema["limits"],
        serde_json::json!([
            b::MAX_HAND_PICKS,
            b::MAX_REORDER_PICKS,
            b::MAX_HAND_REORDER_PICKS
        ])
    );
    assert_eq!(schema["picks"], b::MAX_PICKS);
}

#[test]
fn live_journal_restarts_and_refuses_gaps() {
    use serde_json::json;
    use successor_sim::{Back, Game, Stake};
    let mut game = Game::new_run("TEST", Back::Red, Stake::White);
    let mut events = vec![];
    for code in ["select", "move_hand 1 4", "reorder_hand", "discard 3"] {
        if code != "reorder_hand" {
            game.step_observed(code.parse().unwrap()).unwrap();
        }
        events.push(json!({"n":events.len()+1,"code":code}));
        let mut dump = game.to_dump();
        assert!(Inputs::from_dump(&dump).is_err());
        dump["az"] = json!({"steamodded":false,"public_run":{"version":1,"known":false}});
        assert!(Inputs::from_dump(&dump).is_err());
        dump["az"]["public_run"] =
            json!({"version":1,"known":true,"events":events,"count":events.len()});
        let first = Inputs::from_dump(&dump).unwrap();
        let restored = Inputs::from_dump(
            &serde_json::from_slice(&serde_json::to_vec(&dump).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(first.history, restored.history);
        assert_eq!(first.mask[152] == 0, code == "reorder_hand");
        let mut wrong = dump.clone();
        wrong["dollars"] = json!(1000);
        assert!(Inputs::from_dump(&wrong).is_err());
        dump["az"]["public_run"]["events"][0]["n"] = json!(2);
        assert!(Inputs::from_dump(&dump).is_err());
    }
}

#[test]
fn journal_recovers_every_fixture() {
    use serde_json::json;
    let scripts: BTreeMap<String, String> =
        serde_json::from_str(include_str!("data/successor/scripts.json")).unwrap();
    for (name, script) in scripts {
        let mut env = environment(&script, false);
        let events: Vec<_> = env
            .script()
            .lines()
            .skip(1)
            .enumerate()
            .map(|(i, line)| {
                let parts: Vec<_> = line.split_whitespace().collect();
                let mask = |at| {
                    parts[at..]
                        .iter()
                        .fold(0u32, |m, v| m | (1 << v.parse::<u32>().unwrap()))
                };
                let code = match parts[0] {
                    "play" | "discard" => format!("{} {}", parts[0], mask(1)),
                    "pick" | "use" | "buy_use" => format!("{} {} {}", parts[0], parts[1], mask(2)),
                    "sell_cons" => format!("sell_consumable {}", parts[1]),
                    "dbg_reorder_identity" => "reorder_jokers".into(),
                    "dbg_reorder_hand" => "reorder_hand".into(),
                    _ => line.to_string(),
                };
                json!({"code":code,"n":i+1})
            })
            .collect();
        let mut dump = env.game().to_dump();
        dump["az"] = json!({"steamodded":false,"public_run":{"version":1,"known":true,"events":events,"count":events.len()}});
        let native = Inputs::from_dump(&dump).unwrap();
        for key in [
            "last_hand_score",
            "last_hand_chips",
            "last_hand_mult",
            "last_hand_blind",
        ] {
            dump.as_object_mut().unwrap().remove(key);
        }
        let recovered = Inputs::from_dump(&dump).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(native.history, recovered.history);
        let original = Inputs::read(&mut env).unwrap();
        assert_eq!(original.history, recovered.history, "{name}");
        assert_eq!(original.mask, recovered.mask, "{name}");
        assert_eq!(original.obs, recovered.obs, "{name}");
        assert_eq!(original.glob, recovered.glob, "{name}");
        assert_eq!(original.order_picks, recovered.order_picks, "{name}");
    }
}

#[test]
fn watcher_switches_contract_even_for_unchanged_file() {
    use barlo_core::game::{StateWatcher, WatchEvent};
    use serde_json::json;
    use successor_sim::{Back, Game, Stake};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("barlo_state.json");
    let mut game = Game::new_run("TEST", Back::Red, Stake::White);
    game.step_observed("select".parse().unwrap()).unwrap();
    let mut dump = game.to_dump();
    let mut watcher = StateWatcher::new(&path);
    std::fs::write(&path, dump.to_string()).unwrap();
    assert!(matches!(watcher.poll(), WatchEvent::New { .. }));
    watcher.set_successor(true);
    assert!(matches!(watcher.poll(),WatchEvent::Error(s) if s.contains("Bridge")));
    dump["az"] = json!({"steamodded":false,"public_run":{"version":1,"known":true,"events":[{"n":1,"code":"select"}],"count":1}});
    std::fs::write(&path, dump.to_string()).unwrap();
    let WatchEvent::New {
        input: Some(input), ..
    } = watcher.poll()
    else {
        panic!("expected v5 observation")
    };
    assert_eq!(input.specs[32 * 3 + 1], 8);
    watcher.set_successor(false);
    assert!(matches!(watcher.poll(), WatchEvent::New { .. }));
}
