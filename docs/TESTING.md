# Testing

## Automated checks

```bash
cargo test -p barlo-core
cargo test -p barlo-client
cargo fmt --all -- --check
cargo clippy -p barlo-core -p barlo-client --all-targets -- -D warnings
node --check ui/app.js
python3 scripts/test_make_latest_json.py -v
```

The Lua module tests run when `luajit` is available. Inference parity tests use
the golden fixtures under `crates/barlo-core/tests/data/parity/` and can be run
against a pinned model with `BARLO_TEST_MODEL_DIR`.

## Manual checks before a release

- Fresh install on Windows and Linux.
- First launch detects Balatro and sets up Lovely + Client Bridge Mod.
- Download a model, start a run, and verify Ask advice on blind select, hand
  select, shop, and booster packs.
- If Play mode is enabled, verify manual move execution and Auto play, including
  shop, packs, win screen, and game over.
- Verify update banner/install from the previous release.
- Verify uninstall removes the mod/Lovely changes while preserving saves and
  unrelated mods.

## Unreleased successor inputs

Run `cargo test --offline -p barlo-core -j 4 --test successor_inputs`.
The tests replay decision scripts with the independent simulator under
`vendor/successor-sim`. Its `UPSTREAM_COMMIT` identifies the revision of
`barlo/engine/sim/src`. The client ports the single-lane computations from
that revision's `py/src/balatro/{vec_env,pointer}.rs`. Keep the older simulator
and its fixtures frozen.

The fixtures under `crates/barlo-core/tests/data/successor` contain simulator
action scripts, SHA-256 digests of little-endian arrays and Python logits and
picks. The frozen schema is in `src/inference/successor/schema.json` in the
core crate. The network test regenerates the same small random model in
memory from deterministic per-tensor streams. Run it with
`cargo test --offline -p barlo-core -j 4 --lib successor -- --nocapture`.
The pointer digest covers legality, play/discard features, order features and
hand type through STOP in selector order. The test follows the first legal
slot at each step. This exercises the rule engine independently of any weights.
The scripts start at run creation, without reseeding. A standalone state dump
lacks this evidence and must be rejected.

Regenerate from the client root with the matching research environment:

```bash
B="$(realpath ../barlo)"
export PYTHONPATH="$B/engine/target/site:$B/engine/agent/src:$B/artifacts/imitate:$B/scripts:$B/src"
CUDA_VISIBLE_DEVICES="" OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 \
  "$B/.venv-azm/bin/python" -B scripts/successor_inputs.py
```

The generator checks the native schema against both the actor and the v5
contract. Investigate any changed bytes before accepting a new fixture.

For local qualification, export outside both repositories. Use the same
Python environment as above and keep the CPU settings.

```bash
OUT="$(mktemp -d)"
CUDA_VISIBLE_DEVICES="" OMP_NUM_THREADS=1 MKL_NUM_THREADS=1 OPENBLAS_NUM_THREADS=1 \
  "$B/.venv-azm/bin/python" -B "$B/scripts/export_inference.py" \
  "$B/artifacts/imitate/own_successor.pt" --out "$OUT" \
  --env-schema barlo-env-successor-v1 --min-client-version 1.4.1+successor.1
```

Import the resulting folder locally. The marker is exclusive to this
unreleased tree. The signed registry rejects v5. Install the bundled bridge,
restart the game and start a fresh run. The bridge records a numbered journal
from run creation and includes it with every snapshot. Restarting the app
can recover the same decision while the game stays open. A resumed game save,
a missing callback, changed profile locks or conflicting replay evidence
requires a new witnessed run. Check the message in the game state panel.
