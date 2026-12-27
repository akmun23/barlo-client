use serde_json::Value;
const ONE: &str = "p_buffoon_normal_1";
const TWO: &str = "p_buffoon_normal_2";

/// Accept only the independently witnessed, original first Buffoon art variant.
/// A non-first booster can be opened while the first remains in the shop.
/// Closing that exact shop clears its card area but retains used_packs until
/// new_round. Normalize only the witnessed slot, and only if the entire
/// otherwise canonical dump is equal. No other booster art is aliased.
pub fn exact_first_buffoon_art(
    observed: &Value,
    replayed: &Value,
    known_id: Option<u64>,
) -> Option<(Value, u64, Option<usize>)> {
    if observed["ante"].as_i64() != Some(1)
        || observed["round"].as_i64() != Some(1)
        || observed["first_shop_buffoon"].as_bool() != Some(true)
        || replayed["first_shop_buffoon"].as_bool() != Some(true)
        || observed["used_packs"][0].as_str() != Some(TWO)
        || replayed["used_packs"][0].as_str() != Some(ONE)
    {
        return None;
    }
    let a = observed["shop_booster"].as_array()?;
    let b = replayed["shop_booster"].as_array()?;
    if a.len() != b.len() {
        return None;
    }
    let mut x = observed.clone();
    let phase = observed["state"].as_str()?;
    let (id, index) = if let Some(i) = a
        .iter()
        .position(|v| v["ability"]["booster_pos"].as_i64() == Some(1))
    {
        // Only initial SHOP may bind an ID; a retained shop card in a pack
        // requires the previous original-slot witness.
        if phase != "SHOP"
            && !(known_id.is_some()
                && matches!(
                    phase,
                    "TAROT_PACK"
                        | "PLANET_PACK"
                        | "SPECTRAL_PACK"
                        | "STANDARD_PACK"
                        | "BUFFOON_PACK"
                ))
        {
            return None;
        }
        let id = a[i]["sort_id"].as_u64()?;
        if b[i]["ability"]["booster_pos"].as_i64() != Some(1)
            || a[i]["key"].as_str() != Some(TWO)
            || b[i]["key"].as_str() != Some(ONE)
            || b[i]["sort_id"].as_u64() != Some(id)
            || known_id.is_some_and(|want| want != id)
        {
            return None;
        }
        x["shop_booster"][i]["key"] = Value::from(ONE);
        (id, Some(i))
    } else {
        // close_shop clears these arrays but deliberately leaves booster_slots
        // until new_round. No absent-card normalization in an open shop/pack.
        if phase != "BLIND_SELECT"
            || observed["shop_open"].as_bool() != Some(false)
            || replayed["shop_open"].as_bool() != Some(false)
            || ["shop_jokers", "shop_vouchers", "shop_booster"]
                .iter()
                .any(|k| {
                    !observed[*k].as_array().is_some_and(|v| v.is_empty())
                        || !replayed[*k].as_array().is_some_and(|v| v.is_empty())
                })
        {
            return None;
        }
        (known_id?, None)
    };
    x["used_packs"][0] = Value::from(ONE);
    if &x != replayed {
        return None;
    }
    Some((x, id, index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cases() -> (Value, Value) {
        let mut b = json!({"ante":1,"round":1,"state":"SHOP","shop_open":true,"first_shop_buffoon":true,"used_packs":[ONE,"p_standard_normal_1"],"shop_jokers":[],"shop_vouchers":[],"shop_booster":[{"sort_id":56,"key":ONE,"cost":4,"ability":{"booster_pos":1}},{"sort_id":57,"key":"p_standard_normal_1","cost":4,"ability":{"booster_pos":2}}]});
        let a = b.clone();
        b["used_packs"][0] = json!(TWO);
        b["shop_booster"][0]["key"] = json!(TWO);
        (b, a)
    }
    #[test]
    fn only_first() {
        let (a, b) = cases();
        assert_eq!(
            exact_first_buffoon_art(&a, &b, None),
            Some((b.clone(), 56, Some(0)))
        );
        assert!(exact_first_buffoon_art(&a, &b, Some(56)).is_some());
        assert!(exact_first_buffoon_art(&a, &b, Some(57)).is_none());
    }
    #[test]
    fn changed_cost_size_slot_or_round_refused() {
        let (a, b) = cases();
        for (p, v) in [
            ("/shop_booster/0/cost", json!(5)),
            ("/shop_booster/0/key", json!("p_buffoon_jumbo_2")),
            ("/shop_booster/0/ability/booster_pos", json!(2)),
            ("/round", json!(2)),
            ("/used_packs/0", json!("p_buffoon_jumbo_2")),
            ("/shop_booster/1/key", json!(TWO)),
        ] {
            let mut x = a.clone();
            *x.pointer_mut(p).unwrap() = v;
            assert!(exact_first_buffoon_art(&x, &b, None).is_none(), "{p}");
        }
    }

    #[test]
    fn retained_and_absent_art_require_witness_and_documented_phase() {
        let (mut a, mut b) = cases();
        for d in [&mut a, &mut b] {
            d["state"] = json!("TAROT_PACK");
            d["used_packs"][1] = json!("USED");
            d["shop_booster"].as_array_mut().unwrap().pop();
        }
        assert!(exact_first_buffoon_art(&a, &b, None).is_none());
        assert_eq!(
            exact_first_buffoon_art(&a, &b, Some(56)),
            Some((b.clone(), 56, Some(0)))
        );
        for d in [&mut a, &mut b] {
            d["shop_booster"] = json!([]);
        }
        assert!(exact_first_buffoon_art(&a, &b, Some(56)).is_none());
        for d in [&mut a, &mut b] {
            d["state"] = json!("BLIND_SELECT");
            d["shop_open"] = json!(false);
        }
        assert!(exact_first_buffoon_art(&a, &b, None).is_none());
        assert_eq!(
            exact_first_buffoon_art(&a, &b, Some(56)),
            Some((b.clone(), 56, None))
        );
        a["shop_open"] = json!(true);
        assert!(exact_first_buffoon_art(&a, &b, Some(56)).is_none());
    }
}
