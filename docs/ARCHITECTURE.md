# Architecture

## Components

- **Barlo Client** (`src-tauri/`, `crates/barlo-core/`, `ui/`): Tauri desktop
  app, model registry/downloads, state watcher, inference, autoplay planning,
  and UI.
- **Client Bridge Mod** (`mod/barlo-client/`): Lovely-only Lua mod. Writes a
  settled game-state snapshot to `barlo_state.json` in the Balatro save folder
  and, in opt-in Play mode, executes bounded one-shot commands from
  `barlo_cmd.json`.
- **Vendored simulator** (`vendor/antezero-sim/`): upstream AnteZero simulator
  at commit `4475dadc…` with the client's minimal additions. It converts the
  live state dump into the exact model observation and supplies legal actions.

No network connection is involved in reading game state or running inference.

## Models

The app downloads models from the signed registry (`models/registry.json` in
`nickzltk/barlo`) and stores them per revision under the app data folder.
`model.json` describes the contract and every tensor; `model.safetensors` holds
the weights.

Released model families include

- `policy` (`barlo-safetensors-v1`, `v2`, `v3`): flat 8,282-float observation,
  fixed action table plus card picker.
- `entity-policy` (`barlo-safetensors-v4`): token/global/op observation with
  factored op, card, and destination selection.

The unreleased local `successor` format v5 uses `vendor/successor-sim`.
Its only client extensions are starting with the observed profile locks and
attaching an already settled game without taking automatic steps. The simulator
uses the same license as `vendor/antezero-sim/LICENSE`. The bridge adds
`az.public_run` version 2 to private tester snapshots. It witnesses the fresh run origin, initial profile locks and card-ID allocation origin, ordered profile changes, first cosmetic Buffoon art, numbered actions and permutations, and bounded observed checkpoint candidates. Version 1 remains parseable in the core for legacy developer fixtures; the private action bridge requires current version 2.
The client replays these through observed transitions, compares the resulting
physical state against the imported snapshot, and reads public beliefs from
the replay. No private card face is used to infer a missing action.

The successor shares the flat policy backbone and the validated executable
action path used for entity models. Its separate input builder and learned
pointer cover full orders up to 24 positions. The watcher rebuilds the
observation on a format switch, even when the file is unchanged.

### Compatibility rules

- Old clients reject new incompatible formats via `format` and
  `min_client_version`.
- The client validates the complete manifest, contract, tensor shapes/dtypes,
  observation lengths, action schema, and decoder before inference.
- Unknown schemas, architectures, actions, or features fail closed. Inputs are
  never padded, truncated, or reinterpreted.
- New client versions keep support for older model formats where implemented,
  or reject them explicitly.

See [`barlo/CONTRACTS.md`](https://github.com/nickzltk/barlo/blob/main/CONTRACTS.md)
for the cross-repo contract.

## State flow

1. The mod writes the current state at settled decision points.
2. The watcher parses the dump with the vendored simulator and builds the
   model-specific observation.
3. `CandleEngine` loads the selected model and returns the chosen action,
   confidence, and optional value estimate.
4. The UI displays the recommendation. With Play enabled, the planner validates
   the action and sends a one-shot command to the mod.
5. The mod executes it, waits for the game to settle, and writes the next state.

## Autoplay and safety

Play mode is opt-in and requires a compatible mod version. Actions are
validated against the current simulator state and checked by the mod before
execution. Legacy models suppress reorder loops and no-op orders. In v5 the
simulator permits one hand order and one Joker order per decision, including
identity permutations. Public-run v2 enables command and acknowledgement protocol 2 for these decisions. The bridge records explicit `ui_alloc` events from named vanilla display-only constructors (deck view, used vouchers, hand examples and collection pages): before/after allocator counters and observed count, with unchanged owned physical identities and areas. The native replay preserves the original origin, validates each ordered event and checks the full final canonical state. Unknown allocation sources are not normalized. The private 0.5.5 bridge requires the exact current sequence and signature; an intermediate execution acknowledgement is not settlement. The app advances only on a final settled acknowledgement matching the exact command and the independently parsed current sequence and signature. It stops at win/loss; it does not automatically start a new run or Endless. Older models and control screens keep
protocol 1. The bridge records each gate even when no card moves.

By default, asking the AI protects the current run's profile progress,
unlocks, achievements, and stats. The user can opt into counting AI-supported
runs.

## Updates

Releases are built by GitHub Actions for Windows (NSIS) and Linux (AppImage,
`.deb`). Builds are signed for the Tauri updater and `latest.json` is published
with each release. OS-level code signing is not currently used.
