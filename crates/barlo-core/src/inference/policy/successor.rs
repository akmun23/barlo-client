//! The v5 encoder additions and ordered macro picker. The common policy
//! stays private so the older picker cannot run on successor weights.
use super::{
    ActionSchema, ForwardOutput, Inputs, ModelConfig, Policy, PolicyOutput, add_slice, inf,
};
use crate::Result;
use candle_core::Tensor;
use std::collections::HashMap;

pub struct Successor(Policy);

pub(super) fn add_shapes(out: &mut HashMap<String, Vec<usize>>, d: usize) {
    for (name, hidden, input, output) in [
        ("glob", 128, 34, d),
        ("item", 128, 11, d),
        ("pick", 64, 44, 1),
    ] {
        for (i, n, m) in [(0, hidden, input), (2, output, hidden)] {
            out.insert(format!("computed.{name}.{i}.weight"), vec![n, m]);
            out.insert(format!("computed.{name}.{i}.bias"), vec![n]);
        }
    }
    for (name, n, m) in [
        ("fool.weight", 64, d),
        ("history.weight", d, 673),
        ("successor_order.gate.weight", 1, 7),
        ("successor_order.pick.weight", 1, 7),
        ("ordered_prefix.position", 24, d),
        ("ordered_prefix.ordinal.weight", d, 24),
    ] {
        out.insert(format!("computed.{name}"), vec![n, m]);
    }
}

impl Policy {
    fn computed(&self, name: &str, x: &[f32], cols: usize) -> Result<Vec<f32>> {
        let rows = x.len() / cols;
        let x = Tensor::from_slice(x, (rows, cols), &self.device).map_err(inf)?;
        let layer = |x: &Tensor, i| {
            self.linear(
                x,
                &format!("computed.{name}.{i}.weight"),
                Some(&format!("computed.{name}.{i}.bias")),
            )
        };
        let h = layer(&x, 0)?.gelu_erf().map_err(inf)?;
        layer(&h, 2)?
            .flatten_all()
            .map_err(inf)?
            .to_vec1()
            .map_err(inf)
    }

    pub(super) fn add_computed(
        &self,
        x: &Inputs,
        seq: &mut [Vec<f32>],
        positions: &[usize],
    ) -> Result<()> {
        let (glob, fool) = x.encoder_global();
        let mut delta = self.computed("glob", &glob, 34)?;
        let emb = self
            .tensor("computed.fool.weight")?
            .get(fool as usize)
            .map_err(inf)?
            .to_vec1()
            .map_err(inf)?;
        add_slice(&mut delta, &emb);
        add_slice(
            &mut delta,
            &self.linear_slice_vec(
                &x.encoder_history(),
                1,
                673,
                "computed.history.weight",
                None,
            )?,
        );
        add_slice(&mut seq[1], &delta);
        let mut rows = Vec::new();
        let mut indices = Vec::new();
        for (i, item) in x.items.iter().enumerate() {
            let at = positions[4 + i];
            if item[3] > 0. && at != 0 {
                rows.extend_from_slice(item);
                for k in 0..7 {
                    rows.push(f32::from(self.card_gi[i] == k));
                }
                indices.push(at);
            }
        }
        if !indices.is_empty() {
            let added = self.computed("item", &rows, 11)?;
            for (i, delta) in indices.into_iter().zip(added.chunks_exact(self.d_model)) {
                add_slice(&mut seq[i], delta);
            }
        }
        Ok(())
    }
}

impl Successor {
    pub(crate) fn build(cfg: ModelConfig, bytes: &[u8]) -> Result<Self> {
        if cfg.d_model > 384
            || cfg.layers > 8
            || cfg.value_bins != 64
            || cfg.value_range.as_deref() != Some(&[-2., 42.])
        {
            return Err(inf("unsupported successor configuration"));
        }
        Ok(Self(Policy::build(cfg, ActionSchema::V2, bytes, true)?))
    }

    fn forward(&self, x: &Inputs) -> Result<ForwardOutput> {
        x.validate_for_actor()?;
        let p = &self.0;
        let mut out = p.forward(&[x.obs.as_slice(), x.sel.as_slice()].concat(), Some(x))?;
        for (action, selector) in [(140, 20), (152, 32)] {
            let mut best = [0.; 7];
            for (i, f) in x.order_features.iter().enumerate() {
                if x.order_valid[i]
                    && x.order_selector[i] == selector
                    && (best[6] == 0. || f[0] > best[0])
                {
                    best[..6].copy_from_slice(f);
                    best[6] = 1.;
                }
            }
            out.logits[action] +=
                p.linear_slice_vec(&best, 1, 7, "computed.successor_order.gate.weight", None)?[0];
        }
        if !out.logits.iter().all(|l| l.is_finite()) || !out.value.is_finite() {
            return Err(inf("nonfinite successor output"));
        }
        Ok(out)
    }

    fn pick(&self, x: &Inputs, out: &ForwardOutput, action: usize) -> Result<Vec<i32>> {
        let p = &self.0;
        let Some(v) = successor_sim::balatro::sel_verb_index(action) else {
            return Ok(vec![]);
        };
        if x.specs[v][1] < 0 {
            return Ok(vec![]);
        }
        let d = p.d_model;
        let (q0, items, keys) =
            p.pick_setup(&out.hand_h, &out.sel_h, &out.joker_h, v, p.sel_ht[v])?;
        let positions = p
            .tensor("computed.ordered_prefix.position")?
            .flatten_all()
            .map_err(inf)?
            .to_vec1::<f32>()
            .map_err(inf)?;
        let mut cond = vec![0.; d];
        let mut weighted = vec![0.; d];
        let mut ordinal = [0.; 24];
        let mut picks = Vec::new();
        let glob = x.encoder_global().0;
        loop {
            let step = picks.len();
            let facts = x.pointer_facts(action, &picks)?;
            if step == 24 {
                if !facts.allow[24] {
                    return Err(inf("incomplete ordered macro"));
                }
                break;
            }
            let mut summary = p.linear_slice_vec(
                &ordinal,
                1,
                24,
                "computed.ordered_prefix.ordinal.weight",
                None,
            )?;
            add_slice(&mut summary, &weighted);
            add_slice(&mut summary, &cond);
            let mut q =
                p.linear_slice_vec(&summary, 1, d, "sel_cond.weight", Some("sel_cond.bias"))?;
            add_slice(&mut q, &q0);
            if facts.hand >= 0 {
                add_slice(&mut q, p.embs.row(&p.embs.hand_emb, facts.hand, 13));
            }
            let mut scores = if matches!(v, 20 | 32) {
                p.linear_slice_vec(
                    facts.orders.as_flattened(),
                    25,
                    7,
                    "computed.successor_order.pick.weight",
                    None,
                )?
            } else if p.sel_he[v] {
                let mut features = Vec::with_capacity(25 * 44);
                for row in facts.leads {
                    features.extend(row);
                    features.extend(glob);
                }
                p.computed("pick", &features, 44)?
            } else {
                vec![0.; 25]
            };
            let mut best = f32::NEG_INFINITY;
            let mut slot = 24;
            for (i, s) in scores.iter_mut().enumerate() {
                if !facts.allow[i] {
                    continue;
                }
                let key = if i == 24 {
                    &p.embs.sel_stop[..]
                } else {
                    &keys[i * d..(i + 1) * d]
                };
                *s += key.iter().zip(&q).map(|(k, q)| k * q).sum::<f32>() * (d as f32).powf(-0.5);
                if !s.is_finite() {
                    return Err(inf("nonfinite successor pointer logit"));
                }
                if *s > best {
                    best = *s;
                    slot = i;
                }
            }
            if slot == 24 {
                break;
            }
            picks.push(slot as i32);
            ordinal[slot] = (step + 1) as f32 / 24.;
            for j in 0..d {
                let token = items[slot * d + j];
                cond[j] += token;
                weighted[j] += token * positions[step * d + j];
            }
        }
        Ok(picks)
    }

    pub fn predict(&self, x: &Inputs) -> Result<PolicyOutput> {
        let out = self.forward(x)?;
        let (action, action_logprob) = self.0.greedy(&x.mask, &out)?;
        if x.mask[action] != 1 || !action_logprob.is_finite() {
            return Err(inf("invalid successor action"));
        }
        let mut picks = self.pick(x, &out, action)?;
        picks.resize(24, -1);
        Ok(PolicyOutput {
            action,
            action_logprob,
            action_prob: action_logprob.exp(),
            picks,
            logits: out.logits,
            value: out.value,
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use safetensors::tensor::TensorView;
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use successor_sim::balatro::{BalEnv, load_starts};

    pub(crate) fn fixture() -> (Value, Vec<u8>) {
        let data: Value =
            serde_json::from_str(include_str!("../../../tests/data/successor/network.json"))
                .unwrap();
        let shapes: HashMap<String, Vec<usize>> =
            serde_json::from_value(data["shapes"].clone()).unwrap();
        let raw: Vec<_> = shapes
            .into_iter()
            .map(|(name, shape)| {
                let n: usize = shape.iter().product();
                let norm = name.contains("norm") && name.ends_with(".weight");
                let mut raw = Vec::new();
                for i in 0..n.div_ceil(32) {
                    let block = Sha256::digest(format!("{name}/{i}"));
                    for &b in block.iter().take(n - i * 32) {
                        let f = b as i8 as f32 / 1024. + f32::from(norm);
                        raw.extend_from_slice(&f.to_le_bytes());
                    }
                }
                (name, shape, raw)
            })
            .collect();
        let views = raw.iter().map(|(name, shape, raw)| {
            (
                name,
                TensorView::new(safetensors::Dtype::F32, shape.clone(), raw).unwrap(),
            )
        });
        (data, safetensors::serialize(views, None).unwrap())
    }

    #[test]
    fn local_successor_dispatch() {
        use crate::{compat::ModelManifest, inference::CandleEngine, models::ModelStore};
        use serde_json::json;
        use successor_sim::{Back, Game, Stake};
        let (data, bytes) = fixture();
        let tensors: serde_json::Map<_, _> = data["shapes"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, shape)| (name.clone(), json!({"shape":shape,"dtype":"float32"})))
            .collect();
        let receipt: Value =
            serde_json::from_str(include_str!("../successor/schema.json")).unwrap();
        let manifest = json!({
            "format":"barlo-safetensors-v5","min_client_version":"1.4.1+successor.1",
            "contract":{"obs_schema":"barlo-obs-successor-v1","action_schema":"barlo-actions-successor-v1",
            "env_schema":"barlo-env-successor-v1","sim_commit":"14558ea4d05e44e9d2446eaf372495b184651cd1",
            "arch":{"id":"successor","version":1},"runtime":"candle-successor-v1","state":{"kind":"public-run-v1"},
            "required_features":["computed-v1","public-context-673-v1","order-proposals-v1","ordered-prefix-v1","pointer-facts-v1"],"optional_features":[]},
            "config":data["config"],"arch":"successor","successor_contract":receipt,"tensors":tensors,
            "safetensors":{"file":"model.safetensors","bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(&bytes))}
        });
        ModelManifest::parse_value(&manifest).unwrap();
        let mut bad = manifest.clone();
        bad["n_actions"] = json!(152);
        assert!(ModelManifest::parse_value(&bad).is_err());
        let mut bad = manifest.clone();
        bad["tensors"].as_object_mut().unwrap().remove("readout");
        assert!(ModelManifest::parse_value(&bad).is_err());
        for (path, replacement) in [
            ("/min_client_version", json!("1.4.1")),
            ("/min_client_version", json!("1.5.0")),
            ("/contract/required_features", json!([])),
            ("/contract/optional_features", json!(["unknown"])),
            ("/successor_contract/actions", json!([])),
            ("/contract/sim_commit", json!("old")),
            ("/tensors/readout/shape", json!([25])),
            ("/tensors/readout/dtype", json!("float16")),
            ("/config/value_bins", json!(32)),
            ("/contract", Value::Null),
        ] {
            let mut bad = manifest.clone();
            *bad.pointer_mut(path).unwrap() = replacement;
            assert!(ModelManifest::parse_value(&bad).is_err(), "{path}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path();
        std::fs::write(src.join("model.json"), manifest.to_string()).unwrap();
        std::fs::write(src.join("model.safetensors"), &bytes).unwrap();
        let store = ModelStore::new(src.join("installed"));
        let installed = store
            .install_local_dir("local-test", "test", src, "Test")
            .unwrap();
        assert!(store.is_successor_revision("local-test", "test"));
        store
            .verify_ready_revision("local-test", "test", None)
            .unwrap();
        let engine = CandleEngine::load(&installed.path).unwrap();
        assert!(engine.is_successor());
        let mut dump = Game::new_run("TEST", Back::Red, Stake::White).to_dump();
        assert!(
            engine
                .recommend_successor(&dump, "local-test", "Test")
                .unwrap_err()
                .to_string()
                .contains("Bridge")
        );
        dump["az"] = json!({"steamodded":false,"public_run":{"version":1,"known":true,"events":[],"count":0}});
        let rec = engine
            .recommend_successor(&dump, "local-test", "Test")
            .unwrap();
        assert!(rec.entity_action.is_some());
        assert_eq!(rec.state.phase, "blind_select");
        let mut corrupt = bytes;
        *corrupt.last_mut().unwrap() ^= 1;
        std::fs::write(src.join("model.safetensors"), corrupt).unwrap();
        assert!(CandleEngine::load(src).is_err());
    }

    #[test]
    fn successor_matches_python() {
        let (data, bytes) = fixture();
        let model = Successor::build(
            serde_json::from_value(data["config"].clone()).unwrap(),
            &bytes,
        )
        .unwrap();
        let scripts: Value =
            serde_json::from_str(include_str!("../../../tests/data/successor/scripts.json"))
                .unwrap();
        let mut max = 0f32;
        let mut count = 0;
        for (name, script) in scripts.as_object().unwrap() {
            let script = script.as_str().unwrap();
            let point = load_starts(script, &[script.lines().count() - 1])
                .unwrap()
                .pop()
                .unwrap();
            let mut env = BalEnv::try_new(crate::inference::successor::config()).unwrap();
            env.set_start(Some(point.into()), false);
            env.reset_index(0).unwrap();
            let x = Inputs::read(&mut env).unwrap();
            let reference = &data["cases"][name];
            let pred = model.predict(&x).unwrap();
            crate::inference::CandleEngine::decode_successor(&x, pred.action, &pred.picks_clean())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let logits: Vec<f32> = serde_json::from_value(reference["logits"].clone()).unwrap();
            assert_eq!(logits.len(), pred.logits.len());
            for (a, b) in pred.logits.iter().zip(logits) {
                max = max.max((a - b).abs());
            }
            assert!(max < 1e-4, "{name} drift {max}");
            assert_eq!(reference["action"], pred.action, "{name}");
            assert_eq!(reference["picks"], serde_json::json!(pred.picks), "{name}");
            let out = model.forward(&x).unwrap();
            for (a, expected) in reference["orders"].as_object().unwrap() {
                let picks = model.pick(&x, &out, a.parse().unwrap()).unwrap();
                assert_eq!(*expected, serde_json::json!(picks), "{name} action {a}");
                crate::inference::CandleEngine::decode_successor(&x, a.parse().unwrap(), &picks)
                    .unwrap_or_else(|e| panic!("{name} action {a}: {e}"));
                count += 1;
            }
        }
        eprintln!(
            "{} states, {count} selectors, max logit drift {max}",
            scripts.as_object().unwrap().len()
        );
    }
}
