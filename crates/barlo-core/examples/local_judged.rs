//! Read-only private integration qualification. No game command is written.
#[cfg(feature = "local-judged")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use barlo_core::inference::successor::research_bridge::{LocalJudgedBridge, ResearchRoot};
    use serde_json::{Value,json};
    use std::{env,fs,path::Path};
    let args:Vec<_>=env::args().skip(1).collect();
    if args.len()!=3 && args.len()!=9 {
        return Err("usage: local_judged (--script|--dump) FILE --packet-only | PYTHON SIDECAR CHECKPOINT MODEL_SHA NATIVE_SHA BANK_LO BANK_HI".into());
    }
    let source=fs::read_to_string(&args[1])?;
    let root=match args[0].as_str(){
        "--script"=>ResearchRoot::from_script(&source)?,
        "--dump"=>{
            let value:Value=serde_json::from_str(&source)?;
            ResearchRoot::from_dump(value.get("state").unwrap_or(&value))?
        }
        _=>return Err("unknown input mode".into()),
    };
    if args.len()==3 && args[2]=="--packet-only" {
        println!("{}",root.public_packet());
        return Ok(());
    }
    if args.len()!=9{return Err("missing local model configuration".into());}
    let mut bridge=LocalJudgedBridge::spawn(Path::new(&args[2]),Path::new(&args[3]),Path::new(&args[4]),&args[5],&args[6],[args[7].parse()?,args[8].parse()?])?;
    let out=bridge.recommend(&root,"qualification",1)?;
    println!("{}",json!({"action":out.action,"picks":out.picks,"judge_swaps":out.judge_swaps,"copy_swap":out.copy_swap,"model_sha":out.model_sha,"native_sha":out.native_sha,"elapsed_ms":out.elapsed_ms}));
    Ok(())
}
#[cfg(not(feature="local-judged"))]
fn main() {
    eprintln!("Private qualification example requires --features local-judged");
}
