// A real Balatro process allocates card sort IDs globally (including earlier UI
// cards and other runs), while the successor replay starts at zero. Translate
// one constant positive origin over ALL physical card zones and the counter;
// do not ignore IDs, remap identities individually, or accept gaps.
use serde_json::Value;
const CARD_ZONES: [&str; 9] = [
    "deck",
    "hand",
    "discard",
    "jokers",
    "consumables",
    "shop_jokers",
    "shop_vouchers",
    "shop_booster",
    "pack_cards",
];

pub fn translated_live_ids(observed: &Value, replayed: &Value) -> Option<(Value, u64)> {
    let live_last = observed.get("sort_id")?.as_u64()?;
    let replay_last = replayed.get("sort_id")?.as_u64()?;
    let offset = live_last.checked_sub(replay_last)?;
    let mut out = observed.clone();
    let mut seen_live = std::collections::BTreeSet::new();
    let mut seen_replay = std::collections::BTreeSet::new();
    for key in CARD_ZONES {
        let a = observed.get(key)?;
        let b = replayed.get(key)?;
        match (a.as_array(), b.as_array()) {
            (Some(a), Some(b)) if a.len() == b.len() => {
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    let lid = x.get("sort_id")?.as_u64()?;
                    let rid = y.get("sort_id")?.as_u64()?;
                    if rid == 0
                        || rid > replay_last
                        || lid > live_last
                        || lid.checked_sub(offset) != Some(rid)
                        || !seen_live.insert(lid)
                        || !seen_replay.insert(rid)
                    {
                        return None;
                    }
                    out[key][i]["sort_id"] = y["sort_id"].clone();
                }
            }
            (None, None) if a.is_null() && b.is_null() => {}
            _ => return None,
        }
    }
    out["sort_id"] = replayed["sort_id"].clone();
    Some((out, offset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixtures() -> (Value, Value) {
        let mut b = json!({"sort_id":3,"deck":[{"sort_id":3,"face":"A"},{"sort_id":1,"face":"K"}],"hand":[{"sort_id":2,"face":"Q"}],"discard":[],"jokers":[],"consumables":[],"shop_jokers":[],"shop_vouchers":[],"shop_booster":[],"pack_cards":null,"dollars":4});
        let a = b.clone();
        b["sort_id"] = json!(189);
        b["deck"][0]["sort_id"] = json!(189);
        b["deck"][1]["sort_id"] = json!(187);
        b["hand"][0]["sort_id"] = json!(188);
        (a, b)
    }
    #[test]
    fn offset_exact() {
        let (b, a) = fixtures();
        let (x, d) = translated_live_ids(&a, &b).unwrap();
        assert_eq!(d, 186);
        assert_eq!(x, b);
        assert_eq!(translated_live_ids(&b, &b), Some((b.clone(), 0)));
    }
    #[test]
    fn invalid_id_or_order() {
        let (b, mut a) = fixtures();
        a["deck"][0]["sort_id"] = json!(188);
        assert!(translated_live_ids(&a, &b).is_none());
        let (b, mut a) = fixtures();
        a["deck"].as_array_mut().unwrap().swap(0, 1);
        assert!(translated_live_ids(&a, &b).is_none());
        let (b, mut a) = fixtures();
        a["sort_id"] = json!(190);
        assert!(translated_live_ids(&a, &b).is_none());
    }
    #[test]
    fn other_fields_not_ignored() {
        let (b, mut a) = fixtures();
        a["deck"][0]["face"] = json!("2");
        assert_ne!(translated_live_ids(&a, &b).unwrap().0, b);
        let (b, mut a) = fixtures();
        a["dollars"] = json!(5);
        assert_ne!(translated_live_ids(&a, &b).unwrap().0, b);
    }
}
