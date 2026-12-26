"""Regenerate v5 byte digests with the pinned Python simulator and successor_actor."""

import hashlib
import json
from pathlib import Path

import numpy as np
import successor_actor as actor
import torch
from antezero_agent.env import BalatroVecEnv, StartPool
from barlo.eval import research_options
from barlo.models.contracts import validate_successor_receipt

DATA = Path(__file__).resolve().parents[1] / "crates/barlo-core/tests/data/successor"


def digest(a):
    return hashlib.sha256(
        a.astype(a.dtype.newbyteorder("<"), copy=False).tobytes()
    ).hexdigest()


def pointer_digest(packet, base):
    """Traverse each enabled selector, following the first legal slot to STOP."""
    h = hashlib.sha256()
    for v, action in enumerate(actor.SEL_ACTIONS):
        spec = base["specs"][:, v]
        if not base["mask"][0, action] or spec[0, 1] < 0:
            continue
        picks = np.full((1, 24), -1, np.int32)
        for step in range(25):
            facts = actor.pointer_facts(
                step,
                np.array([v], np.int32),
                spec,
                base["hctx"],
                packet.plays,
                packet.values,
                packet.order_picks,
                packet.order_features,
                packet.order_valid,
                packet.order_selector,
                picks,
                np.zeros(1, bool),
            )
            for array in facts:
                h.update(
                    array.astype(array.dtype.newbyteorder("<"), copy=False).tobytes()
                )
            slot = np.flatnonzero(facts[0][0])[0]
            if slot == 24:
                break
            picks[0, step] = slot
    return h.hexdigest()


def random_model(groups):
    from antezero_agent.models import _make

    config = {
        "arch": "policy",
        "d_model": 24,
        "heads": 4,
        "layers": 1,
        "deck_emb": True,
        "value_bins": 64,
        "value_range": [-2.0, 42.0],
    }
    model = actor.initialize_model(_make(config, groups)).eval()
    # Reproducible, nonzero initialization even for normally zero-init residuals.
    # Rust regenerates the same samples. No weights in the fixtures.
    with torch.no_grad():
        for name, tensor in model.state_dict().items():
            data = b"".join(
                hashlib.sha256(f"{name}/{i}".encode()).digest()
                for i in range((tensor.numel() + 31) // 32)
            )
            values = (
                np.frombuffer(data, np.int8, count=tensor.numel()).astype(np.float32)
                / 1024
            )
            if "norm" in name and name.endswith(".weight"):
                values += 1
            tensor.copy_(torch.from_numpy(values).reshape_as(tensor))
    return model, {
        "config": config,
        "shapes": {k: list(v.shape) for k, v in model.state_dict().items()},
        "cases": {},
    }


@torch.no_grad()
def network_case(model, base, packet):
    obs, sel, mask, spec, hctx = base.values()
    action, picks, *_ = actor.actor(model, "cpu", obs, sel, mask, spec, hctx, packet)
    c = packet.device("cpu", hctx)
    out = actor.successor_forward(
        model, torch.from_numpy(np.concatenate([obs, sel], 1)), obs, c
    )
    orders = {}
    for v, a in enumerate(actor.SEL_ACTIONS):
        if mask[0, a] and spec[0, v, 1] >= 0:
            row = torch.from_numpy(spec[:, v].copy()).long()
            p, *_ = actor.choose(
                model,
                out,
                c,
                torch.tensor([0]),
                torch.tensor([a]),
                torch.tensor([v]),
                *row.unbind(1),
                hctx,
                max_steps=max(5, int(row[0, 1])),
            )
            orders[str(a)] = p[0][p[0] >= 0].tolist()
    return {
        "logits": out[0][0].tolist(),
        "action": int(action[0]),
        "picks": picks[0].tolist(),
        "orders": orders,
    }


def generate():
    receipt = actor.native_receipt_fields(actor.native_binary_sha(actor.antezero_sim))
    actor.require_actor_contract(receipt)
    validate_successor_receipt(receipt)
    assert json.loads(
        (DATA.parents[2] / "src/inference/successor/schema.json").read_text()
    ) == actor.model_schema(receipt)
    env = BalatroVecEnv(1, threads=1, **actor.exact_options(research_options()))
    active = np.ones(1, np.uint8)
    base = {
        "obs": env._obs,
        "sel": env._sel,
        "mask": env._masks,
        "specs": env._specs,
        "hctx": env._hctx,
    }
    model, network = random_model(env.groups)
    out = {}
    for name, script in json.loads((DATA / "scripts.json").read_text()).items():
        pool = StartPool()
        (at,) = pool.add(script, [len(script.strip().splitlines()) - 1])
        env.set_start(0, pool, at, False)
        env._core.reset_active(np.zeros(1, np.uint64), active, *base.values())
        packet = actor.Buffers(env._core, 1).rows(active, [0]).validate()
        actor.validate_specs(env._masks, env._specs, packet.zone_counts)
        network["cases"][name] = network_case(model, base, packet)
        device = packet.device("cpu", env._hctx)
        arrays = {**base, **vars(packet)}
        for key in ("public_history", "glob", "fool", "forced"):
            arrays["input_" + key] = device[key].numpy()
        out[name] = {key: digest(a) for key, a in arrays.items()}
        out[name]["pointer"] = pointer_digest(packet, base)
        print(
            name,
            env._obs[0, :10].argmax(),
            packet.glob[0, 32],
            packet.order_selector[packet.order_valid],
            packet.zone_counts[0],
            packet.history[0, 402:658:8].sum(),
        )
    env.close()
    (DATA / "network.json").write_text(
        json.dumps(network, separators=(",", ":")) + "\n"
    )
    (DATA / "inputs.json").write_text(json.dumps(out, indent=2) + "\n")


if __name__ == "__main__":
    generate()
