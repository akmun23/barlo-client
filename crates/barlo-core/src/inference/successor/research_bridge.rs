//! Private opt-in combined research actor. No game command writes.
use super::{Inputs, config, run::public_run_v2, unsupported};
use crate::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use successor_sim::balatro::{self, BalEnv, BalStepInfo, StartPoint};

const PROTOCOL: &str = "barlo-local-judged-bridge-v1";
const MAX_FRAME: u64 = 2_000_000;
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);
type Macro = (usize, Vec<i32>);
type Effects = Vec<Vec<Option<[f64; 10]>>>;

fn packet(x: &Inputs) -> Value {
    json!({
        "obs":[x.obs.as_slice()],"sel":[x.sel.as_slice()],
        "mask":[x.mask.as_slice()],"specs":[x.specs.as_slice()],
        "hctx":[x.hctx.as_slice()],"glob":[x.glob.as_slice()],
        "items":[x.items.as_slice()],"plays":[x.plays.as_slice()],
        "values":[x.values.as_slice()],"history":[x.history.as_slice()],
        "order_picks":[x.order_picks.as_slice()],"order_features":[x.order_features.as_slice()],
        "order_valid":[x.order_valid.as_slice()],"order_selector":[x.order_selector.as_slice()],
        "order_masks":[x.order_masks.as_slice()],"zone_counts":[x.zone_counts.as_slice()],
    })
}

fn same_f32(a: &[f32], b: &[f32]) -> bool {
    a.len()==b.len() && a.iter().zip(b).all(|(a,b)|a.to_bits()==b.to_bits())
}

fn key_eq(a: &Inputs,b: &Inputs)->bool {
    same_f32(&a.obs,&b.obs) && same_f32(&a.sel,&b.sel) &&
        a.mask==b.mask && a.specs==b.specs && a.hctx==b.hctx &&
        a.zone_counts==b.zone_counts && same_f32(&a.history,&b.history) &&
        same_f32(&a.glob[14..33],&b.glob[14..33])
}

fn validate_macro(x:&Inputs,m:&Macro)->Result<()> {
    let (a,p)=m;
    if x.mask.get(*a)!=Some(&1) {return Err(unsupported("illegal proposed action"));}
    let spec=balatro::sel_verb_index(*a).map(|v|x.specs[v]).filter(|s|s[1]>=0);
    if spec.is_some() {
        if !x.pointer_facts(*a,p)?.allow[24] {return Err(unsupported("incomplete proposed picks"));}
    } else if !p.is_empty() {return Err(unsupported("unexpected proposed picks"));}
    Ok(())
}

fn bad(i:&BalStepInfo)->bool {
    i.illegal || i.truncated || i.unsupported_public_evidence || i.capacity_overflow || i.dead_end
}

fn crc32(bytes:&[u8])->u32 {
    let mut x=!0u32;
    for &b in bytes {
        x^=u32::from(b);
        for _ in 0..8 { x=(x>>1) ^ (0xedb88320 & 0u32.wrapping_sub(x&1)); }
    }
    !x
}

pub struct ResearchRoot {
    point: Arc<StartPoint>,
    pub input: Inputs,
    preview_seed:u64,
}

impl ResearchRoot {
    pub fn from_dump(dump:&Value)->Result<Self> {
        let (game,joker,hand)=public_run_v2::replay(dump).map_err(|e|unsupported(&e))?;
        let journal=&dump["az"]["public_run"];
        let at=journal["events"].as_array().ok_or_else(||unsupported("missing witnessed events"))?
            .iter().filter_map(|e|e["code"].as_str()).filter(|s|!s.starts_with("ui_alloc ")).count();
        let seed=ordinary_preview_seed(game.rng.seed(),game.setup.back.key(),at);
        let point=Arc::new(StartPoint {game,script:String::new(),id:None,reorder_locked:joker,hand_reorder_locked:hand});
        let mut env=BalEnv::from_game(point.game.clone(),config(),joker,hand)
            .map_err(|e|unsupported(&e.to_string()))?;
        let input=Inputs::read(&mut env)?;
        Ok(Self{point,input,preview_seed:seed})
    }

    fn from_point(point:StartPoint,seed:u64)->Result<Self>{
        let point=Arc::new(point);
        let mut env=BalEnv::from_game(point.game.clone(),config(),point.reorder_locked,point.hand_reorder_locked)
            .map_err(|e|unsupported(&e.to_string()))?;
        let input=Inputs::read(&mut env)?;
        Ok(Self{point,input,preview_seed:seed})
    }

    fn world(&self, seed:u64)->Option<(BalEnv,Inputs)> {
        let mut env=BalEnv::try_new(config()).ok()?;
        env.set_start(Some(self.point.clone()),true);
        env.reset_index(seed).ok()?;
        let input=Inputs::read(&mut env).ok()?;
        key_eq(&self.input,&input).then_some((env,input))
    }

    fn preview(&self,moves:&[Macro])->Vec<Option<[f32;2]>> {
        moves.iter().map(|m|{
            let (mut env,x)=self.world(self.preview_seed)?;
            validate_macro(&x,m).ok()?;
            let info=env.step_select(m.0 as i32,&m.1);
            if bad(&info) || info.terminated {return None;}
            let after=Inputs::read(&mut env).ok()?;
            if after.obs[1]==0. {return None;}
            let best=after.plays.iter().zip(after.values).filter(|(p,_)|**p>0)
                .fold([0f32;2],|acc,(_,v)|[acc[0].max(v[0]),acc[1].max(v[1])]);
            Some(best.map(|v|((v as f64*1e4).round_ties_even()/1e4) as f32))
        }).collect()
    }

    fn reference(&self, plan:&[Macro],seed:u64)->Option<Vec<Inputs>>{
        let (mut env,mut x)=self.world(seed)?;
        let mut prefixes=Vec::new();
        for (i,m) in plan.iter().enumerate(){
            if i>0 && concealed(&env){return None;}
            validate_macro(&x,m).ok()?;
            prefixes.push(x);
            let info=env.step_select(m.0 as i32,&m.1);
            if bad(&info) || (info.terminated && i+1<plan.len()){return None;}
            if i+1==plan.len(){break;}
            x=Inputs::read(&mut env).ok()?;
        }
        Some(prefixes)
    }

    fn effects(&self,plans:&[Vec<Macro>],worlds:&[u64],reference:u64)->Effects{
        plans.iter().map(|plan|{
            let Some(prefixes)=self.reference(plan,reference) else{return vec![None;worlds.len()];};
            let mut rows:Vec<_>=worlds.iter().map(|&seed|{
                let (mut env,mut x)=self.world(seed)?;
                let need=(x.obs[16]-x.obs[15]).max(1.) as f64;
                for (i,m) in plan.iter().enumerate(){
                    if !key_eq(&x,&prefixes[i]) || (i>0 && concealed(&env)){return None;}
                    validate_macro(&x,m).ok()?;
                    let info=env.step_select(m.0 as i32,&m.1);
                    if bad(&info){return None;}
                    if i+1==plan.len(){
                       return Some(effect_row(&mut env,&info,need));
                    }
                    if info.terminated{return None;}
                    x=Inputs::read(&mut env).ok()?;
                }
                None
            }).collect();
            if rows.iter().any(Option::is_none){rows.fill(None);}
            rows
        }).collect()
    }

    pub fn public_packet(&self)->Value {packet(&self.input)}

    pub fn run_identity(&self) -> String {
        let game = &self.point.game;
        format!("{}|{}|{}", game.rng.seed(), game.setup.back.key(), u8::from(game.setup.stake))
    }

    pub fn from_script(script:&str)->Result<Self>{
        let at=script.lines().count().saturating_sub(1);
        let point=balatro::load_starts(script,&[at]).map_err(|e|unsupported(&e.to_string()))?
            .pop().ok_or_else(||unsupported("script root absent"))?;
        let seed=ordinary_preview_seed(point.game.rng.seed(),point.game.setup.back.key(),at);
        Self::from_point(point,seed)
    }
}

fn ordinary_preview_seed(seed:&str,deck:&str,at:usize)->u64 {
    354_000_000_000 + u64::from(crc32(format!("{seed}|{deck}|{at}").as_bytes()))%50_000
}

fn concealed(env:&BalEnv)->bool {
    let a=&env.game().areas;
    a.hand.cards.iter().any(|c|c.core.face_down) || a.jokers.iter().any(|c|c.core.face_down)
}

fn effect_row(env:&mut BalEnv,info:&BalStepInfo,need:f64)->[f64;10] {
    let mut obs=[0.;8282];
    let (mut sel,mut mask,mut specs,mut hctx)=([0.;44],[0;153],[0;99],[0;32]);
    env.write_all_obs(&mut obs,&mut sel,&mut mask,&mut specs,&mut hctx);
    let levels: f32=obs[48..108].iter().step_by(5).sum();
    let cons=balatro::actor_zone_counts(env.game())[2];
    [f64::from(info.blinds>0), (info.hand_score/need).min(1.0),
     f64::from(!info.terminated || info.won), obs[12] as f64,obs[13] as f64,
     obs[14] as f64,levels as f64,cons as f64,obs[29] as f64,
     f64::from(info.approximate_rng_order)]
}

#[derive(Debug,Deserialize)]
pub struct CombinedMove {
    pub action:usize,
    pub picks:Vec<i32>,
    pub judge_swaps:usize,
    pub copy_swap:bool,
    pub model_sha:String,
    pub native_sha:String,
    pub elapsed_ms:f64,
}

pub struct LocalJudgedBridge {
    child:Child,
    input: mpsc::SyncSender<Value>,
    output: mpsc::Receiver<Result<Value>>,
    healthy: bool,
    model_sha:String,
    native_sha:String,
    copy_bank:[u64;2],
}

impl LocalJudgedBridge {
    pub fn spawn(python:&Path,script:&Path,model:&Path,model_sha:&str,native_sha:&str,copy_bank:[u64;2])->Result<Self>{
        let mut child=Command::new(python).arg(script).arg(model)
            .args(["--model-sha",model_sha,"--native-sha",native_sha,"--copy-bank",
              &copy_bank[0].to_string(),&copy_bank[1].to_string()])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Inference("missing local model pipe".into()));
        };
        let (input, requests) = mpsc::sync_channel(1);
        let (responses, output) = mpsc::sync_channel(1);
        thread::spawn(move || transport(stdin, stdout, requests, responses));
        let mut this=Self{child,input,output,healthy:true,model_sha:model_sha.into(),native_sha:native_sha.into(),copy_bank};
        let ready=this.read(Instant::now() + REPLY_TIMEOUT)?;
        let schema:Value=serde_json::from_str(include_str!("schema.json"))?;
        if ready["kind"]!="ready" || ready["protocol"]!=PROTOCOL ||
           ready["model_sha"]!=model_sha || ready["native_sha"]!=native_sha ||
           ready["head"]["format"]!="barlo-judged-v1" ||
           ready["head"]["requires"]!=json!(["engine-preview-v1"]) ||
           ready["successor_schema"]!=schema || ready["copy_bank"]!=json!(copy_bank){
            return Err(unsupported("local combined runtime contract differs"));
        }
        Ok(this)
    }

    fn read(&mut self, deadline: Instant)->Result<Value>{
        self.output.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| Error::Inference(format!("local combined runtime response failed: {e}")))?
    }

    fn write(&mut self,value:&Value)->Result<()>{
        self.input.try_send(value.clone())
            .map_err(|e| Error::Inference(format!("local combined runtime request failed: {e}")))
    }

    fn stop(&mut self) {
        self.healthy = false;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn recommend(&mut self,root:&ResearchRoot,run_id:&str,id:u64)->Result<CombinedMove>{
        if !self.healthy {
            return Err(unsupported("local combined runtime stopped; restart required"));
        }
        let result = self.recommend_inner(root, run_id, id);
        if result.is_err() { self.stop(); }
        result
    }

    fn recommend_inner(&mut self,root:&ResearchRoot,run_id:&str,id:u64)->Result<CombinedMove>{
        let deadline = Instant::now() + REPLY_TIMEOUT;
        self.write(&json!({"kind":"decision","protocol":PROTOCOL,"id":id,"run_id":run_id,"public":root.public_packet()}))?;
        let mut serial=0;
        for _ in 0..4{
            let reply=self.read(deadline)?;
            if reply["id"].as_u64()!=Some(id){return Err(unsupported("stale local actor response"));}
            match reply["kind"].as_str(){
                Some("preview") | Some("copy_effect") =>{
                    serial+=1;
                    if reply["serial"].as_u64()!=Some(serial){return Err(unsupported("bad preview sequence"));}
                    let (kind,values)=if reply["kind"]=="preview"{
                        let moves:Vec<Macro>=serde_json::from_value(reply["moves"].clone())?;
                        if moves.len()>1024{return Err(unsupported("preview budget exceeded"));}
                        ("preview_result",json!(root.preview(&moves)))
                    }else{
                        let plans:Vec<Vec<Macro>>=serde_json::from_value(reply["plans"].clone())?;
                        let worlds:Vec<u64>=serde_json::from_value(reply["worlds"].clone())?;
                        let reference=reply["reference_world"].as_u64().ok_or_else(||unsupported("missing reference world"))?;
                        if plans.is_empty() || plans.len()>1024 || plans[0].len()!=1 ||
                           worlds.len()!=4 || reference < self.copy_bank[0] || reference.checked_add(4).is_none_or(|v|v>=self.copy_bank[1]) ||
                           worlds.iter().copied().ne(reference+1..reference+5) ||
                           plans[1..].iter().any(|p|p.len()!=2 || p[0].0!=balatro::ACT_REORDER_JOKERS || p[1]!=plans[0][0]){
                            return Err(unsupported("invalid fixed-action copy preview"));
                        }
                        ("copy_effect_result",json!(root.effects(&plans,&worlds,reference)))
                    };
                    if Instant::now() >= deadline {
                        return Err(unsupported("local combined runtime preview timeout"));
                    }
                    self.write(&json!({"kind":kind,"id":id,"serial":serial,"values":values}))?;
                }
                Some("recommendation")=>{
                    let out:CombinedMove=serde_json::from_value(reply)?;
                    if out.model_sha!=self.model_sha || out.native_sha!=self.native_sha || !out.elapsed_ms.is_finite(){
                        return Err(unsupported("combined actor provenance differs"));
                    }
                    validate_macro(&root.input,&(out.action,out.picks.clone()))?;
                    return Ok(out);
                }
                Some("unsupported")=>return Err(unsupported(reply["reason"].as_str().unwrap_or("local actor refused"))),
                _=>return Err(unsupported("unexpected local actor response")),
            }
        }
        Err(unsupported("local actor callback budget exceeded"))
    }
}
fn read_frame(output: &mut BufReader<ChildStdout>) -> Result<Value> {
    let mut buf = Vec::new();
    let n=(&mut *output).take(MAX_FRAME+1).read_until(b'\n',&mut buf)?;
    if n==0 || n as u64>MAX_FRAME || !buf.ends_with(b"\n") {
        return Err(unsupported("invalid or absent local actor frame"));
    }
    Ok(serde_json::from_slice(&buf)?)
}

// A dedicated worker owns both blocking pipes. Neither waiting for output nor
// writing to a non-reading child can block the caller beyond its deadline.
fn transport(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    requests: mpsc::Receiver<Value>,
    responses: mpsc::SyncSender<Result<Value>>,
) {
    let mut output = BufReader::new(stdout);
    let mut reply = read_frame(&mut output);
    loop {
        let failed = reply.is_err();
        if responses.send(reply).is_err() || failed { return; }
        let Ok(value) = requests.recv() else { return; };
        reply = (|| {
            serde_json::to_writer(&mut stdin, &value)?;
            stdin.write_all(b"\n")?;
            stdin.flush()?;
            read_frame(&mut output)
        })();
    }
}

impl Drop for LocalJudgedBridge{
    fn drop(&mut self){if self.healthy { self.stop(); }}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(unix)]
    #[test]
    fn stalled_sidecar_times_out_and_is_reaped() {
        let mut child = Command::new("sh")
            .args(["-c", r#"printf '{}\n'; read ignored; exec sleep 60"#])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (input, requests) = mpsc::sync_channel(1);
        let (responses, output) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || transport(stdin, stdout, requests, responses));
        let mut bridge = LocalJudgedBridge {
            child, input, output, healthy: true,
            model_sha: String::new(), native_sha: String::new(), copy_bank: [0, 0],
        };
        assert_eq!(bridge.read(Instant::now() + Duration::from_secs(2)).unwrap(), json!({}));
        bridge.write(&json!({"test":true})).unwrap();
        let start = Instant::now();
        assert!(bridge.read(start + Duration::from_millis(100)).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        bridge.stop();
        assert!(!bridge.healthy);
        assert!(bridge.child.try_wait().unwrap().is_some());
        // The worker observes EOF and releases both child pipes. Drop its
        // response receiver before joining, even if a failure frame is queued.
        drop(bridge);
        worker.join().unwrap();
    }
    #[test]
    fn exact_world_seed(){
        assert_eq!(ordinary_preview_seed("TEST","b_red",0),354000000000+u64::from(crc32(b"TEST|b_red|0"))%50000);
        assert_eq!(crc32(b"123456789"),0xcbf43926);
    }
    #[test]
    fn missing_live_history_is_rejected(){
        assert!(ResearchRoot::from_dump(&json!({})).is_err());
    }
    #[test]
    fn starting_root_packet(){
        let root=ResearchRoot::from_script("seed TEST deck b_red stake 8").unwrap();
        assert_eq!(root.run_identity(), "TEST|b_red|8");
        assert_eq!(root.public_packet()["obs"][0].as_array().unwrap().len(),8282);
        assert_eq!(root.public_packet()["history"][0].as_array().unwrap().len(),673);
        assert!(validate_macro(&root.input,&(153,vec![])).is_err());
    }
}
