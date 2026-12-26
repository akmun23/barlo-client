//! Single active lane of the native pointer protocol. STOP is slot 24.
use super::{Inputs, unsupported};
use crate::Result;
use successor_sim::balatro::{
    ACT_DISCARD, ACT_PLAY, ACT_PLAY_HAND, ACT_REORDER_HAND, ACT_REORDER_JOKERS, HandWords,
    sel_verb_index,
};

const STOP: usize = 24;
const NEXT: usize = STOP + 1;
const STEP: usize = 10;

pub struct PickFacts {
    pub allow: [bool; NEXT],
    pub leads: [[f32; STEP]; NEXT],
    pub orders: [[f32; 7]; NEXT],
    pub hand: i64,
}

impl Inputs {
    /// A prefix contains only actual picks. Once STOP is selected there is
    /// no further step for this lane.
    pub fn pointer_facts(&self, action: usize, prefix: &[i32]) -> Result<PickFacts> {
        let verb = sel_verb_index(action)
            .filter(|_| self.mask.get(action) == Some(&1))
            .ok_or_else(|| unsupported("not a legal selection action"))?;
        let [lo, hi, bits] = self.specs[verb];
        if hi < 0 || prefix.len() > hi as usize {
            return Err(unsupported("invalid pick count"));
        }
        let words = HandWords::new(&self.hctx);
        let reorder = matches!(action, ACT_REORDER_JOKERS | ACT_REORDER_HAND);
        let declared = match action {
            ACT_PLAY => Some(HandWords::NOTHING),
            ACT_PLAY_HAND..ACT_REORDER_HAND => Some(action - ACT_PLAY_HAND),
            _ => None,
        };
        let elig = bits as u32;
        let mut chosen = 0u32;
        let mut facts = PickFacts {
            allow: [false; NEXT],
            leads: [[0.; STEP]; NEXT],
            orders: [[0.; 7]; NEXT],
            hand: -1,
        };
        // Check the entire supplied prefix with the same rule as the next card.
        for step in 0..=prefix.len() {
            let missing = if reorder {
                0
            } else {
                words.forced() & elig & !chosen
            };
            let left = hi as usize - step;
            let owed = missing.count_ones() as usize;
            let (cards, stop) = if let Some(target) = declared {
                let rule = words.picks(target, chosen);
                ((rule.cards | missing) & !chosen, rule.can_stop)
            } else {
                let open = if owed > left {
                    0
                } else if owed == left {
                    missing
                } else {
                    elig & !chosen
                };
                (open, step >= lo as usize)
            };
            let cards = if left > 0 { cards } else { 0 };
            if let Some(&slot) = prefix.get(step) {
                if !(0..24).contains(&slot) || cards & (1 << slot) == 0 {
                    return Err(unsupported("illegal ordered pick"));
                }
                chosen |= 1 << slot;
            } else {
                for (i, ok) in facts.allow[..STOP].iter_mut().enumerate() {
                    *ok = cards & card(i) != 0;
                }
                facts.allow[STOP] = stop && missing == 0;
            }
        }
        if !facts.allow.contains(&true) {
            return Err(unsupported("no legal next pick"));
        }
        if declared.is_some() || action == ACT_DISCARD {
            facts.hand = words.hand_type(chosen) as i64;
            let out = &mut facts.leads;
            if action == ACT_DISCARD {
                discard_features(chosen, &self.plays, &self.values, out);
            } else {
                play_features(chosen, words.forced(), &self.plays, &self.values, out);
            }
        } else if reorder && prefix.len() < STOP {
            for (j, picks) in self.order_picks.iter().enumerate() {
                if self.order_valid[j]
                    && self.order_selector[j] == verb as i32
                    && picks.starts_with(prefix)
                {
                    let next = usize::try_from(picks[prefix.len()]).unwrap_or(STOP);
                    let best = &mut facts.orders[next];
                    let features = self.order_features[j];
                    if best[6] == 0. || features[0] > best[0] {
                        best[..6].copy_from_slice(&features);
                        best[6] = 1.;
                    }
                }
            }
        }
        Ok(facts)
    }
}
/// The bits of `next`, none for stopping.
fn card(next: usize) -> u32 {
    if next == STOP { 0 } else { 1 << next }
}

fn play_features(
    have: u32,
    forced: u32,
    plays: &[i32],
    values: &[[f32; 2]; 64],
    out: &mut [[f32; STEP]; NEXT],
) {
    let mut best = [[0.0f32; 4]; NEXT];
    for (&mask, value) in plays.iter().zip(values) {
        let Ok(mask) = u32::try_from(mask) else {
            continue;
        };
        for (next, best) in best.iter_mut().enumerate() {
            let then = have | card(next) | forced;
            if mask & then == then {
                best[2] = best[2].max(value[0]);
                best[3] = best[3].max(value[1]);
                if mask == then {
                    best[0] = best[0].max(value[0]);
                    best[1] = best[1].max(value[1]);
                }
            }
        }
    }
    // After stopping nothing more can be reached.
    let stop = best[STOP];
    best[STOP] = [stop[0], stop[1], stop[0], stop[1]];
    let top = best.iter().fold([f32::NEG_INFINITY; 2], |t, b| {
        [t[0].max(b[2]), t[1].max(b[3])]
    });
    for (out, b) in out.iter_mut().zip(&best) {
        out[..8].copy_from_slice(&[
            b[0],
            b[1],
            b[2],
            b[3],
            b[0] - stop[0],
            b[1] - stop[1],
            b[2] - top[0],
            b[3] - top[1],
        ]);
    }
}

fn discard_features(
    have: u32,
    plays: &[i32],
    values: &[[f32; 2]; 64],
    out: &mut [[f32; STEP]; NEXT],
) {
    for (&mask, value) in plays.iter().zip(values) {
        let Ok(mask) = u32::try_from(mask) else {
            continue;
        };
        for (next, out) in out.iter_mut().enumerate() {
            if mask & (have | card(next)) == 0 {
                out[8] = out[8].max(value[0]);
                out[9] = out[9].max(value[1]);
            }
        }
    }
}
