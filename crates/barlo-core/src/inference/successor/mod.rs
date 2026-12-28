//! Unreleased v5. Only accepts the matching simulator's observed environment.
mod computed;
mod pointer;
mod run;
pub use pointer::PickFacts;

use crate::{Error, Result};
use sim::balatro::{self, ACTOR_ZONE_LIMITS, BalConfig, BalEnv, sel_verb_index};
use sim::{CardMask, Game, belief, joker_belief, obs};
use successor_sim as sim;

pub fn config() -> BalConfig {
    BalConfig {
        hide_face_down: true,
        reorder_mask: false,
        max_steps: 3000,
        endless_ante: 8,
        disable_softlocks: true,
        reward_win_log: true,
        reward_skip_deferred: true,
        ..Default::default()
    }
}

pub struct Inputs {
    pub obs: [f32; 8282],
    pub sel: [f32; 44],
    pub mask: [u8; 153],
    pub specs: [[i32; 3]; 33],
    pub hctx: [i32; 32],
    pub zone_counts: [i32; 9],
    pub history: [f32; 673],
    pub glob: [f32; 34],
    pub items: [[f32; 4]; 78],
    pub plays: [i32; 64],
    pub values: [[f32; 2]; 64],
    pub order_picks: [[i32; 24]; 12],
    pub order_features: [[f32; 6]; 12],
    pub order_valid: [bool; 12],
    pub order_selector: [i32; 12],
    pub order_masks: [i32; 12],
}

fn unsupported(reason: &str) -> Error {
    Error::Inference(format!("Unsupported successor input: {reason}"))
}

fn public_context(g: &Game) -> Result<[f32; 673]> {
    let mut row = [0.; 673];
    row[..96].copy_from_slice(&obs::public_tag_context(g));
    let known = !g.history.raw_history_unknown;
    if known {
        row[96..144].copy_from_slice(&obs::public_history_context_v1(g));
    }
    row[144..197].copy_from_slice(&obs::public_discard_context_v1(g));
    row[197..200].copy_from_slice(&[1., f32::from(known), 1.]);
    row[200..250].copy_from_slice(&obs::public_copy_context_v1(g));
    row[250..401].copy_from_slice(&joker_belief::public_joker_memory(g));
    row[401] = f32::from(belief::public_hidden_marks_available(g));
    row[402..658].copy_from_slice(belief::public_hidden_slot_marks(g).as_flattened());
    row[658..].copy_from_slice(&balatro::public_resource_context_v1(g));
    for (index, reason) in [
        (197, "tags unavailable"),
        (198, "run history unknown"),
        (199, "seen discards unavailable"),
        (250, "Joker memory unavailable"),
        (401, "hidden slot evidence unsupported"),
    ] {
        if row[index] != 1. {
            return Err(unsupported(reason));
        }
    }
    validate_context(&row, g.areas.hand.cards.len(), g.areas.jokers.len())?;
    Ok(row)
}

fn validate_context(row: &[f32; 673], hand: usize, jokers: usize) -> Result<()> {
    let copies = &row[200..250];
    for i in 0..24 {
        let (p, known) = (copies[i], copies[i + 24]);
        if !(0.0..=1.0).contains(&p)
            || !matches!(known, 0.0 | 1.0)
            || (known == 0. && !matches!(p, 0.0 | 0.5))
            || (i >= hand && (p != 0. || known != 0.))
        {
            return Err(unsupported("invalid public copy history"));
        }
    }
    if copies[48] < 0.
        || !(0.0..=1.0).contains(&copies[49])
        || row[144..197].iter().any(|v| *v < 0. || v.fract() != 0.)
        || row[251..401].iter().any(|v| *v < 0.)
        || row[251..401].iter().sum::<f32>() > jokers as f32 + 1e-4
    {
        return Err(unsupported("invalid discard, copy or Joker memory"));
    }
    for (i, mark) in row[402..658].as_chunks::<8>().0.iter().enumerate() {
        let limits = [1., 9., 5., 5., 4., 8191., 1., 65535.];
        if mark
            .iter()
            .zip(limits)
            .any(|(&v, max)| v.fract() != 0. || v < 0. || v > max)
            || ((i >= hand || mark[0] == 0.) && mark.iter().any(|&v| v != 0.))
            || (mark[1] == 7. && (mark[4] != 0. || mark[5] != 0.))
        {
            return Err(unsupported("invalid hidden slot evidence"));
        }
    }
    let resources = &row[658..];
    if !row.iter().all(|v| v.is_finite())
        || resources[2] <= 0.
        || resources[..3]
            .iter()
            .chain(&resources[14..])
            .any(|x| x.fract() != 0.)
        || resources[3..6]
            .iter()
            .chain(&resources[7..])
            .any(|&v| v < 0.)
        || (resources[7..12].iter().sum::<f32>() - 1.).abs() > 1e-6
    {
        return Err(unsupported("invalid public resources or history"));
    }
    Ok(())
}

impl Inputs {
    /// Shared display fields. Never use the legacy policy to evaluate this packet.
    pub(crate) fn display_input(&self) -> super::observe::PolicyInput {
        super::observe::PolicyInput {
            obs: self.obs.to_vec(),
            sel: self.sel.to_vec(),
            mask: self.mask.to_vec(),
            specs: self.specs.as_flattened().to_vec(),
            hctx: self.hctx.to_vec(),
            reorder_may_matter: self.mask[balatro::ACT_REORDER_JOKERS] != 0
                || self.mask[balatro::ACT_REORDER_HAND] != 0,
        }
    }

    pub fn read(env: &mut BalEnv) -> Result<Self> {
        if env.actor_public_config() != (true, false) {
            return Err(unsupported("incompatible public environment"));
        }
        let counts = balatro::actor_zone_counts(env.game());
        for (n, (name, limit)) in counts.into_iter().zip(ACTOR_ZONE_LIMITS) {
            if n > limit {
                return Err(unsupported(&format!(
                    "{name} has {n} entries, limit {limit}"
                )));
            }
        }
        let history = public_context(env.game())?;
        let mut x = Self {
            obs: [0.; 8282],
            sel: [0.; 44],
            mask: [0; 153],
            specs: [[0; 3]; 33],
            hctx: [0; 32],
            zone_counts: counts.map(sim::num::id),
            history,
            glob: [0.; 34],
            items: [[0.; 4]; 78],
            plays: [-1; 64],
            values: [[0.; 2]; 64],
            order_picks: [[-1; 24]; 12],
            order_features: [[0.; 6]; 12],
            order_valid: [false; 12],
            order_selector: [-1; 12],
            order_masks: [0; 12],
        };
        env.write_all_obs(
            &mut x.obs,
            &mut x.sel,
            &mut x.mask,
            x.specs.as_flattened_mut(),
            &mut x.hctx,
        );
        x.validate_actions()?;
        computed::compute(
            env.game(),
            &mut Vec::new(),
            &mut x.glob,
            x.items.as_flattened_mut(),
            &mut x.plays,
            x.values.as_flattened_mut(),
        );
        if !x
            .obs
            .iter()
            .chain(&x.sel)
            .chain(&x.glob)
            .chain(x.items.as_flattened())
            .chain(x.values.as_flattened())
            .all(|v| v.is_finite())
            || !balatro::public_fool_center_map()
                .iter()
                .any(|&(id, _)| f32::from(id) == x.glob[32])
        {
            return Err(unsupported("invalid features or Fool identity"));
        }
        x.orders(env)?;
        Ok(x)
    }

    fn validate_actions(&self) -> Result<()> {
        if !self.mask.contains(&1) || self.mask.iter().any(|&m| m > 1) {
            return Err(unsupported("no legal decision or invalid action mask"));
        }
        for (a, &legal) in self.mask.iter().enumerate() {
            let Some(v) = sel_verb_index(a) else { continue };
            let [lo, hi, bits] = self.specs[v];
            if (legal == 0 || hi == -1) && [lo, hi, bits] != [0, -1, 0]
                || hi < -1
                || lo < 0
                || (hi >= 0 && lo > hi)
                || !(0..1 << 24).contains(&bits)
            {
                return Err(unsupported("invalid selection specification"));
            }
            if v == 20 || v == 32 {
                let n = self.zone_counts[usize::from(v == 20)];
                if legal == 1 && (n < 2 || [lo, hi, bits] != [n, n, (1 << n) - 1]) {
                    return Err(unsupported("invalid order specification"));
                }
            } else if hi > 5 {
                return Err(unsupported("selection exceeds five cards"));
            }
        }
        Ok(())
    }

    fn orders(&mut self, env: &BalEnv) -> Result<()> {
        let mut roots = Vec::with_capacity(2);
        for &mask in &self.plays {
            if mask == -1 {
                continue;
            }
            if mask <= 0 || mask >= 1 << self.zone_counts[0] {
                return Err(unsupported("invalid play mask"));
            }
            if roots.len() < 2 {
                roots.push(CardMask::from_bits(mask as u32));
            }
        }
        let (joker, held) = env.order_available();
        let proposals = obs::order_proposals(env.game(), &roots, joker, held);
        for (i, p) in proposals.iter().enumerate() {
            let n = match p.selector {
                20 if joker => self.zone_counts[1],
                32 if held => self.zone_counts[0],
                _ => return Err(unsupported("unknown or disabled order selector")),
            } as usize;
            let mut sorted = p.picks;
            sorted[..n].sort_unstable();
            if n < 2
                || sorted[..n].iter().copied().ne(0..n as i32)
                || sorted[n..].iter().any(|&v| v != -1)
                || !roots.iter().any(|m| m.bits() == p.mask)
                || !p.features.iter().all(|v| v.is_finite())
                || proposals[..i]
                    .iter()
                    .filter(|q| q.selector == p.selector)
                    .count()
                    >= 6
                || proposals[..i]
                    .iter()
                    .any(|q| (q.selector, q.mask, q.picks) == (p.selector, p.mask, p.picks))
            {
                return Err(unsupported("invalid order proposal"));
            }
            self.order_valid[i] = true;
            self.order_selector[i] = p.selector;
            self.order_masks[i] = p.mask as i32;
            self.order_features[i] = p.features;
            self.order_picks[i] = p.picks;
        }
        Ok(())
    }

    pub fn encoder_history(&self) -> [f32; 673] {
        let mut history = self.history;
        // Look up representatives in the raw marks, never in the rewritten row.
        let marks = &self.history[402..658];
        for (i, slot) in marks.as_chunks::<8>().0.iter().enumerate() {
            if slot[7] > 0. {
                let first = marks
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .take(i)
                    .position(|m| m[7] == slot[7])
                    .unwrap_or(i);
                history[402 + i * 8 + 7] = (first + 1) as f32 / 32.;
            }
        }
        history
    }

    pub fn encoder_global(&self) -> ([f32; 34], i64) {
        let mut glob = self.glob;
        let fool = glob[32] as i64;
        glob[32] = 0.;
        (glob, fool)
    }

    pub fn forced(&self) -> i32 {
        self.hctx[..24]
            .iter()
            .enumerate()
            .fold(0, |bits, (i, x)| bits | ((x >> 9) & 1) << i)
    }
}

impl Inputs {
    pub(crate) fn validate_for_actor(&self) -> Result<()> {
        self.validate_actions()?;
        for (i, &n) in self.zone_counts.iter().enumerate() {
            if self.obs[7854 + i] != n as f32 || n < 0 || n as usize > ACTOR_ZONE_LIMITS[i].1 {
                return Err(unsupported("zone counts disagree with observation"));
            }
        }
        for i in 0..24 {
            let row = &self.obs[108 + i * 39..];
            if (row[0] > 0.) != (i < self.zone_counts[0] as usize)
                || (self.history[402 + i * 8] == 1.) != (row[0] > 0. && row[7] > 0.)
            {
                return Err(unsupported("hand and hidden marks disagree"));
            }
        }
        Ok(())
    }
}

#[cfg(feature = "local-judged")]
pub mod research_bridge;
