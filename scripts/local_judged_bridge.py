"""Private offline combined actor. Transport is public packet + native preview callbacks only."""
import argparse
import hashlib
import json
import sys
import time
from pathlib import Path
import antezero_sim
import judged
import numpy as np
import seed_ledger
import successor_actor as exact
import torch
from copy_order_review import METRICS, best_immediate
from successor_mechanic_candidates import _key, copy_orders, group

PROTOCOL = "barlo-local-judged-bridge-v1"
SCHEMA = (
    ((1, 8282), np.float32), ((1, 44), np.float32),
    ((1, 153), np.uint8), ((1, 33, 3), np.int32),
    ((1, 32), np.int32), ((1, 34), np.float32),
    ((1, 78, 4), np.float32), ((1, 64), np.int32),
    ((1, 64, 2), np.float32), ((1, 673), np.float32),
    ((1, 12, 24), np.int32), ((1, 12, 6), np.float32),
    ((1, 12), np.bool_), ((1, 12), np.int32),
    ((1, 12), np.int32), ((1, 9), np.int32),
)
PACKET_FIELDS = (
    "obs", "sel", "mask", "specs", "hctx", "glob", "items", "plays",
    "values", "history", "order_picks", "order_features", "order_valid",
    "order_selector", "order_masks", "zone_counts",
)
MAX_LINE = 2_000_000

def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def packet_digest(b, packet):
    h = hashlib.sha256()
    for x in (*b, *packet.arrays()):
        h.update(np.ascontiguousarray(x).tobytes())
    return h.digest()

def unpack(fields):
    if set(fields) != set(PACKET_FIELDS):
        raise ValueError("unexpected or incomplete public packet fields")
    out = []
    for key, (shape, dtype) in zip(PACKET_FIELDS, SCHEMA, strict=True):
        a = np.asarray(fields[key])
        if a.shape != shape or a.dtype.kind not in "biuf" or not np.isfinite(a).all():
            raise ValueError(f"invalid shape or values in {key}")
        if dtype == np.bool_:
            if a.dtype.kind != "b":
                raise ValueError("order validity must be boolean")
        elif np.issubdtype(dtype, np.integer):
            bounds = np.iinfo(dtype)
            if (a != np.floor(a)).any() or (a<bounds.min).any() or (a>bounds.max).any():
                raise ValueError(f"invalid integer in {key}")
        a = np.ascontiguousarray(a, dtype=dtype)
        if not np.isfinite(a).all():
            raise ValueError(f"nonfinite cast in {key}")
        out.append(a)
    b, packet = out[:5], exact.Packet(*out[5:]).validate()
    if not np.isin(b[2], [0, 1]).all() or not b[2].any():
        raise ValueError("invalid action mask")
    exact.validate_specs(b[2], b[3], packet.zone_counts)
    return b, packet

def pack(b, packet):
    return {k:x.tolist() for k,x in zip(PACKET_FIELDS, (*b,*packet.arrays()), strict=True)}

def copy_plans(b, a, p):
    name = exact.CANONICAL_ACTIONS[int(a[0])]
    if not (
        name.startswith(("PLAY", "OPEN_")) or name in ("DISCARD", "SELECT_BLIND", "END_SHOP")
    ) or not b[2][0,exact.JOKER_ACTION]:
        return ()
    hand = group(b[0][0], "hand")
    if (hand[:,0].astype(bool) & hand[:,7].astype(bool)).any():
        return ()
    jokers = group(b[0][0], "jokers")
    jokers = jokers[jokers[:,0]>0]
    orders = copy_orders(tuple(_key(x) for x in jokers), tuple(bool(x[6]) for x in jokers))
    if not orders:
        return ()
    current = ((int(a[0]),tuple(int(x) for x in p[0] if x>=0)),)
    return (current,*[((exact.JOKER_ACTION,o),*current) for o in orders])

class LocalActor:
    def __init__(self, path, model_sha, native_sha, copy_bank):
        if digest(path) != model_sha:
            raise ValueError("combined model hash mismatch")
        if exact.native_binary_sha(antezero_sim) != native_sha:
            raise ValueError("native actor compatibility hash mismatch")
        self.rec = exact.native_receipt_fields(native_sha)
        self.player = judged.Judged(path,antezero_sim.balatro_obs_layout()[0],antezero_sim,self.rec,"cpu").eval()
        self.player.encoder_type = None
        self.model_sha = model_sha
        self.copy_bank = copy_bank
        if copy_bank is not None:
            lo,hi = copy_bank
            saved=seed_ledger.load()["runs"].get(str(lo))
            if hi-lo<10 or saved is None or saved["seed_range"] != [lo,hi] or not saved["owner"].startswith("copy-effect-preview"):
                raise ValueError("unqualified copy-effect world bank")

    @torch.inference_mode()
    def choose(self, fields, what, copy_effect):
        b,packet=unpack(fields)
        start=time.monotonic()
        a,p,n=self.player.act(b,packet,what)
        plans=copy_plans(b,a,p) if self.copy_bank is not None else ()
        applied=False
        if plans:
            lo,hi=self.copy_bank
            first=lo+int.from_bytes(packet_digest(b,packet)[:8],"little")%(hi-lo-5)
            worlds=list(range(first+1,first+5))
            outcomes=copy_effect(plans,worlds,first)
            if len(outcomes)!=len(plans) or any(len(v)!=4 for v in outcomes):
                raise ValueError("incomplete copy-effect response")
            for arm in outcomes:
                if any(v is not None and (len(v)!=len(METRICS) or not np.isfinite(v).all()) for v in arm):
                    raise ValueError("invalid copy-effect response")
            best=best_immediate(plans,outcomes)
            if best is not None:
                move=best[0][0]
                a[0],p[0]=move[0],exact.pad_macro(*move)
                applied=True
        exact.decision_disposition(b[2],b[3],b[4],packet.zone_counts,a.astype(np.int32),p.astype(np.int32))
        return {"action":int(a[0]),"picks":[int(v) for v in p[0] if v>=0],
                "judge_swaps":int(n),"copy_swap":applied,
                "model_sha":self.model_sha,"native_sha":self.rec["native"],
                "elapsed_ms":(time.monotonic()-start)*1000}

    def provenance(self):
        return {"protocol":PROTOCOL,"model_sha":self.model_sha,
                "native_sha":self.rec["native"],"head":self.player.head,
                "successor_schema":exact.model_schema(self.rec),
                "copy_bank":self.copy_bank}

def read_message():
    line=sys.stdin.readline(MAX_LINE+1)
    if not line:
        raise EOFError
    if len(line)>MAX_LINE or not line.endswith("\n"):
        raise ValueError("protocol frame too long or incomplete")
    v=json.loads(line)
    if not isinstance(v,dict):
        raise TypeError("protocol object required")
    return v

def emit(v):
    print(json.dumps(v,allow_nan=False,separators=(",",":")),flush=True)

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("checkpoint",type=Path)
    p.add_argument("--model-sha",required=True)
    p.add_argument("--native-sha",required=True)
    p.add_argument("--copy-bank",nargs=2,type=int)
    args=p.parse_args()
    torch.set_num_threads(2)
    actor=LocalActor(args.checkpoint,args.model_sha,args.native_sha,args.copy_bank)
    emit({"kind":"ready",**actor.provenance()})
    previous=None
    while True:
        try:
            req=read_message()
        except EOFError:
            return
        if set(req)!={"kind","protocol","id","run_id","public"} or req["kind"]!="decision" or req["protocol"]!=PROTOCOL:
            raise ValueError("unexpected decision frame")
        if not isinstance(req["id"],int) or not isinstance(req["run_id"],str):
            raise TypeError("invalid decision identity")
        if previous is not None and req["run_id"]==previous[0] and req["id"]<=previous[1]:
            raise ValueError("stale or duplicate decision")
        if previous is None or previous[0]!=req["run_id"]:
            actor.player.judge.rng=np.random.default_rng(0)
        previous=(req["run_id"],req["id"])
        serial=0
        def callback(kind, *, request_id=req["id"], **fields):
            nonlocal serial
            serial+=1
            emit({"kind":kind,"id":request_id,"serial":serial,**fields})
            reply=read_message()
            if set(reply)!={"kind","id","serial","values"} or reply["kind"]!=kind+"_result" or reply["id"]!=request_id or reply["serial"]!=serial:
                raise ValueError("stale or malformed preview response")
            return reply["values"]
        def what(rows,moves):
            if len(rows)!=len(moves) or any(r!=0 for r in rows):
                raise ValueError("unexpected preview lane")
            result=callback("preview",moves=moves)
            if len(result)!=len(moves) or any(v is not None and (len(v)!=2 or not np.isfinite(v).all()) for v in result):
                raise ValueError("invalid preview response")
            return result
        def copy_effect(plans,worlds,reference_world):
            return callback("copy_effect",plans=plans,worlds=worlds,reference_world=reference_world)
        try:
            out=actor.choose(req["public"],what,copy_effect)
            emit({"kind":"recommendation","id":req["id"],**out})
        except (ValueError,RuntimeError,exact.UnsupportedPublicEvidence,exact.CapacityOverflow) as e:
            emit({"kind":"unsupported","id":req["id"],"reason":str(e)[:250]})

if __name__=="__main__":
    main()
