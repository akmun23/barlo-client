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
`az.public_run` version 1 to snapshots. It witnesses run creation and records
numbered actions and permutations, independent of how often the app polls.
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
identity permutations. Public-run v1 enables command and acknowledgement
protocol 2 for these decisions. Older models and control screens keep
protocol 1. The bridge records each gate even when no card moves.

An unreleased public-evidence mode can gather both vanilla hand sorts in Play
mode. It is not a model action: the bridge sorts by the other mode, sorts back,
restores physical order and highlights, and witnesses the two sorts and any
restoration drags in the existing journal. No score, action count, or model
reorder gate changes. Only settled, witnessed runs with a newly observed
face-down hand qualify. Advisor mode never sorts. The versioned save config
`"auto_sort_evidence": 1` explicitly enables this experimental path;
absent, false, and unknown versions disable it. The current model registry and
released client do not enable it. A future parity-qualified release must bind
the acquisition mode to its model evaluation/manifest contract and enable it
only for compatible models (and clear it when switching to an incompatible
model). The existing action/observation widths and public journal event schema
do not change, but this acquisition policy changes the information distribution
seen by the model. Do not silently enable it for existing deployed v5 models.

### Future face-down Joker popup evidence

The installed vanilla game's `functions/common_events.lua` lines 779–926
produce scoring status text. They resolve a possibly redirected popup target
(`extra.focus`), localize the message, skip zero-valued effects, and queue
non-instant popups. For extra/Joker effects the internal amount is replaced
with 1 and only the message is displayed; it may be empty. Neither the
function invocation nor `attention_text` is proof that any text was drawn.

The safe capture point is the two scoring calls into `attention_text`, marked
only for provenance, then its actual `DynaText` creation
(`functions/UI_definitions.lua` 883–981), then the completed glyph draw
(`engine/text.lua` 257–315) and final frame compositing in `game.lua`.
Only record fully visible nonempty rendered text, with the popup's
left-to-right Joker slot when the card's rendered sprite is face down.
Withhold partially animated or occluded text, lost targets, and ambiguous
visual ordering. Classify a numeric amount/type from the displayed text
and visible styling only when unambiguous. Never copy raw effect structures,
calculating Joker identity, hidden face, internal amount, or hidden ID;
Blueprint/Brainstorm and redirected focus can move the popup to another
slot. Absence of a popup is not proof of no effect.

This remains an audit, not a feature. A later opt-in diagnostic should
validate against real rendered frames (instant/delayed, empty/zero,
canceled/occluded, flipped, copied, repositioned, localized and
multiple concurrent popups) before enabling capture. Keep it separate from
the current v5 model inputs/actions and require independent parity
qualification before training on it.

By default, asking the AI protects the current run's profile progress,
unlocks, achievements, and stats. The user can opt into counting AI-supported
runs.

## Updates

Releases are built by GitHub Actions for Windows (NSIS) and Linux (AppImage,
`.deb`). Builds are signed for the Tauri updater and `latest.json` is published
with each release. OS-level code signing is not currently used.
