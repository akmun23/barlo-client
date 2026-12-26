//! Single-lane port of the pinned vec_env.rs computed inputs.
use sim::balatro::MAX_HAND;
use sim::card::{CardMask, Kind, PlayingCard, SuitTest};
use sim::data::{BlindKind, Enhancement, Suit};
use sim::game::{Game, Phase};
use sim::obs::{BuildPreview, ItemZone, build_preview, top_plays_limited, unseen_pool};
use successor_sim as sim;

const FACTS: usize = 19;

const COMP_COLS: usize = 4;
const COMP_PLAYS: usize = 64;
/// Whether the ranks (bit r for rank 2..=14) hold a straight, with an ace also low.
fn straight(ranks: u32, need: u32, shortcut: bool) -> bool {
    let ranks = ranks | (ranks >> 14 & 1) << 1;
    let (mut run, mut gap) = (0, false);
    for r in 1..=14 {
        if ranks >> r & 1 != 0 {
            run += 1;
            gap = false;
            if run >= need {
                return true;
            }
        } else if shortcut && !gap && run > 0 {
            gap = true;
        } else {
            run = 0;
            gap = false;
        }
    }
    false
}

/// Public facts that the observation lacks: the whole deck's enhancements, seals, editions and size (its order
/// stays hidden), what The Fool would copy, and in a round the chances to draw to a flush or a straight.
fn facts(g: &Game, out: &mut [f32]) {
    let a = &g.areas;
    for c in a
        .deck
        .iter()
        .chain(&a.hand.cards)
        .chain(&a.play)
        .chain(&a.discard)
    {
        if c.enhancement != Enhancement::Base {
            out[c.enhancement as usize - 1] += 0.125;
        }
        if let Some(seal) = c.seal {
            out[8 + seal as usize] += 0.125;
        }
        out[12] += if c.core.edition.is_some() { 0.125 } else { 0.0 };
        out[13] += 1.0 / 52.0;
    }
    out[18] = match g.history.last_tarot_planet {
        Some(Kind::Tarot(t)) => 1.0 + f32::from(t as u8),
        Some(Kind::Planet(p)) => 31.0 + f32::from(p as u8),
        _ => 0.0,
    };
    if g.flow.phase != Phase::Round {
        return;
    }
    let flags = a.eval_flags();
    let seen = || a.hand.cards.iter().filter(|c| !c.core.face_down);
    // With the cards discarded unseen: without them the counts would tell which those were.
    let unseen = || unseen_pool(a);
    let left = unseen().count().max(1) as f32;
    let of = |c: &PlayingCard, s: Suit| c.is_suit(s, SuitTest::Flush, flags.smeared);
    // Which unseen cards The Pillar weakens does not show, and a weakened Wild card has one suit only.
    let pillar = g.blind.active(BlindKind::Pillar);
    let later = |c: &PlayingCard, s: Suit| of(c, s) || pillar && c.enhancement == Enhancement::Wild;
    let (held, more) = Suit::ALL
        .iter()
        .map(|&s| {
            (
                seen().filter(|c| of(c, s)).count(),
                unseen().filter(|c| later(c, s)).count(),
            )
        })
        .max()
        .unwrap_or((0, 0));
    let ranks = seen()
        .filter(|c| c.enhancement != Enhancement::Stone)
        .fold(0u32, |m, c| m | 1 << (c.rank as u32));
    out[14] = held as f32 / 5.0;
    out[15] = more as f32 / left;
    let Some(four_fingers) =
        sim::joker_belief::public_joker_active(g, sim::data::Joker::FourFingers)
    else {
        return;
    };
    let Some(shortcut) = sim::joker_belief::public_joker_active(g, sim::data::Joker::Shortcut)
    else {
        return;
    };
    let need = if four_fingers { 4 } else { 5 };
    let ready = straight(ranks, need, shortcut);
    out[16] = if ready {
        0.0
    } else {
        unseen()
            .filter(|c| {
                c.enhancement != Enhancement::Stone
                    && straight(ranks | 1 << (c.rank as u32), need, shortcut)
            })
            .count() as f32
            / left
    };
    out[17] = f32::from(u8::from(ready));
}

/// What a player could work out from the visible game, written for the policy instead of learnt by it.
///
/// In a round: what the plays score (face-down cards are redealt, chance is sampled). Outside: how the build
/// measures up to the coming blinds, and what each item on offer or owned joker changes about that.
pub(super) fn compute(
    g: &Game,
    cache: &mut Vec<BuildPreview>,
    glob: &mut [f32],
    items: &mut [f32],
    plays: &mut [i32],
    values: &mut [f32],
) {
    glob.fill(0.0);
    items.fill(0.0);
    plays.fill(-1);
    values.fill(0.0);
    facts(g, &mut glob[14..14 + FACTS]);
    let mut g = g.clone();
    g.update_derived();
    let feat = |x: f64| x as f32;
    if g.flow.phase == Phase::Round {
        let need = (g.blind.chips - g.round.chips).max(1.0);
        let hands = g.round.hands_left.max(1.0);
        let top = top_plays_limited(&g, COMP_PLAYS, MAX_HAND);
        let share = |x: f64| feat((x / need).clamp(0.0, 1.0));
        let log = |x: f64| feat(((x + 1.0) / need).ln().clamp(-6.0, 3.0));
        for (k, c) in top.iter().enumerate() {
            plays[k] = i32::try_from(c.mask.bits()).expect("a hand mask fits");
            values[2 * k] = share(c.mean);
            values[2 * k + 1] = feat(c.p_clear);
        }
        if let Some(first) = top.first() {
            let best = top.iter().map(|c| c.mean).fold(0.0, f64::max);
            glob[0] = 1.0;
            glob[1] = share(best);
            glob[2] = log(best);
            glob[3] = feat(first.p_clear);
            glob[4] = log(best * hands);
            glob[5] = feat((best * hands / need).min(4.0));
            glob[6] = feat((first.min / need).clamp(0.0, 1.0));
            // Per hand card: the best play with it, the best one that leaves it, and whether the best play uses it.
            for card in 0..MAX_HAND {
                let has = |m: CardMask| (m.bits() >> card) & 1 != 0;
                if card >= g.areas.hand.cards.len() {
                    break;
                }
                let of = |with: bool| {
                    top.iter()
                        .filter(|c| has(c.mask) == with)
                        .map(|c| c.mean)
                        .fold(0.0, f64::max)
                };
                items[COMP_COLS * card..COMP_COLS * (card + 1)].copy_from_slice(&[
                    share(of(true)),
                    share(of(false)),
                    f32::from(u8::from(has(first.mask))),
                    1.0,
                ]);
            }
        }
        return;
    }
    let Some(preview) = build_preview(&g, cache) else {
        return;
    };
    glob[7] = 1.0;
    for (k, c) in [&preview.cap_boss, &preview.cap_next]
        .into_iter()
        .enumerate()
    {
        glob[8 + 3 * k..11 + 3 * k].copy_from_slice(&[
            c.log_ratio(),
            c.ratio_feat(),
            feat(c.p_clear),
        ]);
    }
    let zones = [
        (24, 20, ItemZone::Joker, g.areas.jokers.len()),
        (44, 10, ItemZone::Consumable, g.areas.consumables.len()),
        (54, 8, ItemZone::ShopCard, g.areas.shop_jokers.len()),
        (62, 4, ItemZone::ShopVoucher, g.areas.shop_vouchers.len()),
        (70, 8, ItemZone::Pack, g.areas.pack_cards.len()),
    ];
    for (at, room, zone, n) in zones {
        debug_assert!(n <= room);
        for i in 0..n {
            if let Some(p) = preview.item_feats(&g, zone, i) {
                items[COMP_COLS * (at + i)..COMP_COLS * (at + i + 1)]
                    .copy_from_slice(&p.to_columns());
            }
        }
    }
}
