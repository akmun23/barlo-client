//! Explicit, local-only judged policy. Never enter the signed model-store path.
use super::{Inner, InstalledRevisionView, Latest, ModelCard, Recommendation};
use barlo_core::inference::successor::research_bridge::{LocalJudgedBridge, ResearchRoot};
use barlo_core::inference::{CandleEngine, EntityActionInfo};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MODEL_ID: &str = "local-judged-policy";
const REV: &str = "1d764ddb82ad";
const DISPLAY: &str = "Barlo judged + wide Joker review (local)";
const MODEL_SHA: &str = "1d764ddb82ad336adf4dab27be81f607bb8dd2fe9ce71b759d4ca3ae88657bd5";
const NATIVE_SHA: &str = "62795a4ed7697200349ccb5a2c912456abfeb0339c6eeffa2f67e6d9efb10c3c";
const BANK: [u64; 2] = [360000014000, 360000019000];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    python: PathBuf,
    script: PathBuf,
    model: PathBuf,
    model_sha: String,
    native_sha: String,
    copy_bank: [u64; 2],
}
impl Config {
    fn load(path: PathBuf) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err("BARLO_LOCAL_JUDGED_CONFIG must be absolute.".into());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Read judged config: {e}"))?;
        let cfg: Self = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid judged config: {e}"))?;
        if cfg.model_sha != MODEL_SHA || cfg.native_sha != NATIVE_SHA || cfg.copy_bank != BANK {
            return Err("Judged config does not match the qualified policy contract.".into());
        }
        for p in [&cfg.python, &cfg.script, &cfg.model] {
            if !p.is_absolute() || !p.is_file() {
                return Err(format!("Missing absolute judged runtime file: {}", p.display()));
            }
        }
        Ok(cfg)
    }
}
pub struct JudgedMode {
    config: Option<Result<Config, String>>,
    enabled: AtomicBool,
    session: Mutex<Session>,
    next_id: std::sync::atomic::AtomicU64,
}
#[derive(Default)]
struct Session {
    bridge: Option<LocalJudgedBridge>,
    identity: Option<String>,
    last_count: Option<u64>,
    generation: u64,
    cached: Option<(String, Recommendation)>,
}
impl Session {
    fn run_id(&mut self, identity: String, count: u64) -> String {
        if self.identity.as_ref() != Some(&identity) || self.last_count.is_some_and(|old| count < old) {
            self.generation = self.generation.wrapping_add(1);
            self.identity = Some(identity.clone());
            self.cached = None;
        }
        self.last_count = Some(count);
        format!("{identity}:{}", self.generation)
    }
}
impl JudgedMode {
    pub fn new() -> Self {
        let config = std::env::var_os("BARLO_LOCAL_JUDGED_CONFIG").map(|p| Config::load(PathBuf::from(p)));
        Self {
            enabled: AtomicBool::new(config.is_some()),
            config,
            session: Mutex::new(Session::default()),
            next_id: std::sync::atomic::AtomicU64::new(1),
        }
    }
    pub fn selected(&self) -> bool { self.enabled.load(Ordering::Acquire) }
    pub fn select(&self, revision: &str) -> Result<(), String> {
        if revision != REV { return Err("Unknown judged model revision.".into()); }
        self.config()?;
        self.enabled.store(true, Ordering::Release);
        Ok(())
    }
    pub fn deselect(&self) {
        self.enabled.store(false, Ordering::Release);
        if let Ok(mut session) = self.session.try_lock() {
            *session = Session::default();
        }
    }
    fn config(&self) -> Result<&Config, String> {
        self.config.as_ref().ok_or_else(|| "No explicit local judged config is configured.".to_string())?
            .as_ref().map_err(Clone::clone)
    }
    pub fn card(&self) -> Option<ModelCard> {
        self.config.as_ref()?;
        let valid = self.config();
        let config = valid.as_ref().ok();
        let path = config.map(|c| c.model.clone()).unwrap_or_default();
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Some(ModelCard {
            id: MODEL_ID.into(), display_name: DISPLAY.into(),
            description: "Local combined actor, learned judge and wide Joker-order review. Exact public-state preview; no actor-only fallback.".into(),
            headline: "Local judged runtime".into(), revision: REV.into(), role: "local".into(),
            decks: serde_json::Value::String("all".into()), stakes: vec![1,2,3,4,5,6,7,8],
            downloadable: false, unavailable_reason: valid.err(), installed: true,
            safetensors_sha256: None, safetensors_bytes: None, hf_card_url: None,
            author: String::new(), author_url: String::new(), benchmarks: None,
            selected: self.selected(),
            installed_revisions: vec![InstalledRevisionView {
                revision: REV.into(), path: path.display().to_string(), bytes,
                sha256: MODEL_SHA.into(), installed_at: 0, selected: self.selected(), matches_registry:false,
            }],
        })
    }
}
pub fn selection() -> (String,String,String,PathBuf) {
    (MODEL_ID.into(), REV.into(), DISPLAY.into(), PathBuf::new())
}
fn error(msg: impl ToString) -> (String,String) { ("inference_failed".into(), msg.to_string()) }

// Bind every recommendation and command to the original public observation.
pub fn current(inner: &Inner, latest: &Latest) -> bool {
    inner.judged.selected()
        && inner.latest.lock().ok().and_then(|v| v.as_ref().map(|l|
            !l.stale && l.seq == latest.seq && l.fingerprint == latest.fingerprint
                && l.mod_sig == latest.mod_sig && l.action_protocol == latest.action_protocol
        )).unwrap_or(false)
}

pub fn recommend(inner: &Inner, latest: &Latest) -> Result<Recommendation, (String,String)> {
    if latest.stale || !latest.successor || latest.input.is_none() {
        return Err(("stale".into(), "Waiting for a fresh public-run v2 observation.".into()));
    }
    let cfg = inner.judged.config().map_err(error)?;
    let root = ResearchRoot::from_dump(&latest.state).map_err(error)?;
    let journal = &latest.state["az"]["public_run"];
    let count = journal["count"].as_u64().ok_or_else(|| error("Missing public run event count."))?;
    let origin = journal["initial_sort_id"].as_u64().ok_or_else(|| error("Missing public run origin."))?;
    let identity = format!("{}:{}:{}", latest.profile.as_deref().unwrap_or(""), root.run_identity(), origin);
    let mut session = inner.judged.session.lock().map_err(|_| error("Judged session lock poisoned"))?;
    if !current(inner, latest) {
        return Err(("stale".into(), "Game state or selected model changed before judged inference.".into()));
    }
    let run_id = session.run_id(identity, count);
    // Duplicate UI-inference requests must not advance the judge RNG twice.
    if let Some((fingerprint, rec)) = session.cached.as_ref()
        && fingerprint == &latest.fingerprint {
        return Ok(rec.clone());
    }
    if session.bridge.is_none() {
        session.bridge = Some(LocalJudgedBridge::spawn(&cfg.python, &cfg.script, &cfg.model, &cfg.model_sha, &cfg.native_sha, cfg.copy_bank).map_err(error)?);
    }
    let id = inner.judged.next_id.fetch_add(1, Ordering::Relaxed);
    let response = session.bridge.as_mut().expect("judged session").recommend(&root, &run_id, id);
    let out = match response {
        Ok(out) => out,
        Err(e) => {
            session.bridge = None;
            session.cached = None;
            return Err(error(e));
        }
    };
    if out.model_sha != cfg.model_sha || out.native_sha != cfg.native_sha {
        session.bridge = None;
        session.cached = None;
        return Err(error("Judged runtime produced a mismatched model or simulator."));
    }
    let (mut state, action, play) = CandleEngine::decode_successor(&root.input, out.action, &out.picks).map_err(error)?;
    state.last_tarot_planet = latest.state["last_tarot_planet"].as_str().map(barlo_core::inference::decoder::pretty_key);
    let rec = Recommendation {
        action_index: out.action, action, confidence: 0., value: None, state,
        model_id: MODEL_ID.into(), model_display_name: DISPLAY.into(),
        inference_ms: out.elapsed_ms, illegal: false, alternate_action: None,
        entity_action: Some(EntityActionInfo { play }),
    };
    // Preserve this exact action across repeated requests, even if a harmless heartbeat changed seq.
    session.cached = Some((latest.fingerprint.clone(), rec.clone()));
    if !current(inner, latest) {
        if !inner.judged.selected() {
            *session = Session::default();
        }
        return Err(("stale".into(), "Game state or selected model changed during judged inference.".into()));
    }
    super::mark_ai_used(inner);
    inner.log.log("info", &format!("local judged recommendation: seq={} action={} picks={:?} judge_swaps={} copy_swap={} elapsed_ms={:.1}",
        latest.seq, out.action, out.picks, out.judge_swaps, out.copy_swap, out.elapsed_ms));
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_id_stable_until_restart() {
        let mut session = Session::default();
        let a = session.run_id("a".into(), 0);
        assert_eq!(a, session.run_id("a".into(), 1));
        assert_eq!(a, session.run_id("a".into(), 1));
        let b = session.run_id("a".into(), 0);
        assert_ne!(a, b);
        assert_ne!(b, session.run_id("b".into(), 0));
    }
}
