# Add-ons

An add-on is a model no Tonalité image ships: a server builds it for itself, from the publisher's own weights, when
someone asks for it. Tonalité publishes only the recipe in this folder, never the weights, the generated code or
the program, so a model whose licence lets a person use it but not let Tonalité redistribute it can come in this
way too. A server without add-ons works exactly as before.

    ./install --add-on depth-da3,matte-vitmatte     build these (with the image), and mount them into the server
    ./install --add-on none                         stop using add-ons (the built folder stays in <install>/addons)

The installer builds the add-ons listed in its answers again whenever it builds the image, so they always match the
server beside them. Settings → Models lists the add-ons, their licences and costs, and the command for one that
isn't built.

## How they are made

1. **Each recipe exports its model.** `addons/<id>/Dockerfile`, built from the repository's root, downloads the
   publisher's code and weights (pinned by commit and SHA-256) and exports the network to `<id>.onnx`, checked
   against what burn-onnx imports, with what ONNX Runtime answers for a fixed picture beside it
   (`<id>-synthetic.parity.json` and its `.f32` files): "Adding a model", below.
2. **One program holds them all.** `addons/Dockerfile`, given those files as the build context `onnx` and the
   chosen ids as `ADD_ONS`, compiles a single `tonality-ml` from this checkout with each add-on's feature: its graph's
   crate (the package `tonality-ml-<the id after its first dash>` in `crates/ml-models/`) generates the Rust from
   the ONNX file as it compiles.
   Out come `tonality-ml`, each add-on's weights as `<id>.bpk` beside it, and `add-on.json`: the add-ons in it, the
   Tonalité version and the burn-onnx converter it was built for.
3. **The server runs it in the stock one's place.** The installer mounts `<install>/addons` read-only at `/addons`
   (`TONALITY_ADD_ONS` elsewhere). The worker (`crates/worker/src/models.rs`, `add_on_program`) runs that program
   only when the stamp names its own version and converter, and otherwise keeps the stock one and lists the add-ons
   as needing a rebuild. It answers every task the stock program does.

The release check's `addons` stage exports every recipe and compiles the program with all of them, weekly and
nightly too (`dev/periodic-check`).

## The add-ons

| Add-on | Model | Licence | What it changes |
|---|---|---|---|
| `depth-da3` | Depth Anything 3 Metric-Large (ByteDance Seed), code at `3d835ec`, weights at revision `4010e39` | Apache-2.0, code and weights | Depth from DA3 in place of V2 Small, its own sky mask taken as the far plane; docs/research/depth-anything-3.md |
| `matte-vitmatte` | ViTMatte-B, Composition-1k (Hust Vision Lab), weights at revision `bf486d0` | Code MIT; weights marked Apache-2.0, but trained on Adobe's Composition-1k, whose terms are understood to limit models trained on it to non-commercial use | The subject mask's edge refined: a trimap from BiRefNet's mask (10 px either side of its edge, at 1024²) and ViTMatte's alpha in the band, in full precision; docs/research/matting.md |
| `subject-hr` | BiRefNet HR-matting (Zheng Peng et al.), code and weights at revision `5d6b6f8` | MIT, code and weights (the model card; its training data isn't stated there) | The subject mask from this model at 2048², in f16, in place of BiRefNet lite at 1024²: hair, fur and whiskers followed to their tips. ViTMatte isn't run on top of it. About 2.6 s a photo and, while it runs, 12 GB of GPU memory, given back after; docs/research/matting.md |

## Adding a model

A model goes from its publisher's weights to a task in `tonality-ml` through the same steps whether it ships or is
an add-on. Each has a tool, and each stops the build when it fails, so what a model needs is found in minutes, by
the step that knows, not by the first photo that looks wrong. `addons/template/` is a recipe to copy;
`addons/subject-hr/` is one filled in.

| Step | With | It stops when |
|---|---|---|
| 1. Export at the size the model will run at | the recipe's `export.py`: `patterns.export` (the dynamo exporter, `optimize=False`, one fixed input), under `capped.py` | a pattern from `patterns.py` no longer computes what the original operation does; the export holds more than 45 GB, or leaves the machine under 10 GB |
| 2. Simplify | `simplify.py` (onnxsim's Python function) | the simplified graph doesn't match the exported one |
| 3. Record the reference | `reference.py`: ONNX Runtime's outputs for a fixed picture, prepared as `tonality-ml` prepares it for that model | — |
| 4. Fix and check for burn-onnx | `onnxfix.py`, with `--precision full` for a model kept in f32 | anything is left that burn-onnx can't import, would load without its weights, or would compute wrongly in f16 |
| 5. Generate and compile | the model's crate (`crates/ml-models/<model>/build.rs`); to try a graph first, `tonality-ml-import check <graph.onnx>` | burn-onnx refuses the graph |
| 6. Compare with the reference | `TONALITY_ML_PARITY=<references> cargo test -p tonality-ml parity` | an output is past the model's limits (`POLICIES` in `crates/ml/src/lib.rs`) |

**Trying a model before it has a crate.** Put its fixed graph and its references in two folders, then:

    TONALITY_PROBE_ONNX=<graphs> cargo build --release -p tonality-ml --features probe
    tonality-ml --models <weights> --cache <cache> probe <references> [--only f16|f32] [--save <outputs>]

runs it in f16, as models run here, and in f32, and prints for each output how far it is from ONNX Runtime's
(largest, mean and 99th-percentile difference, correlation). That measurement decides the model's precision: f16
(`Floats::Half`) when it stays close enough, f32 (`Floats::Full`) when it doesn't, at about twice the time and the
memory. `sidebyside.py` makes the picture the owner chooses from when a precision changes a mask
(`--band` for a matting model: only the unknown band is kept). When f16 is far off, `taps.py` makes some of the
graph's inner values outputs too: recorded and probed the same way, the first one whose `relative` difference jumps
is where to look.

**Then, in code:** the model's crate in `crates/ml-models/` (copy `vitmatte`'s three files; an add-on's package is
named `tonality-ml-<its id after the first dash>`), its feature and dependency in `crates/ml/Cargo.toml`, its entry
in `POLICIES` (its precision, and limits about twice what the probe measured), its task in `crates/ml/src/lib.rs`
(what `depth_da3` or `subject_hr` are), and its line in `Ml::models` and `Ml::graph` for the parity test. For an
add-on, the worker's side: an entry in `ADD_ONS` (`crates/worker/src/models.rs`) with its licence and cost, the
credit in `made_by` (`crates/worker/src/ml.rs`), and whatever size the worker asks for and sends
(`crates/worker/src/model_masks.rs`: `subject-hr` sees nothing more than BiRefNet lite unless the picture sent is
2048 pixels long, not 1024).

**What conversions have taught**, each checked by `onnxfix.py` or written into `patterns.py` so it isn't learnt
again:

- A model run in f16 must not make a float tensor at run time from anything else: a mask cast to float, a cast of
  an integer back to float, `ConstantOfShape`, a `Range` of floats. burn-onnx 0.22.0-pre.4 gives such a tensor the
  type f32 by name; it then meets f16 values and burn computes garbage, not an error. BiRefNet HR was thought
  inaccurate in f16 for this: with a mask cast and multiplied in, its alpha was 0.030 from ONNX Runtime's on
  average (correlation 0.97); with the same mask applied by `torch.where`, 0.00018 (0.999996).
- f16 has whole numbers up to 2048 only, and near 500 its steps are a quarter: a sampling position is kept as an
  integer plus a fraction, never as one float. For BiRefNet HR that took 99 % of the alpha's pixels from within
  0.0049 of ONNX Runtime's to within 0.0012.
- A weight must be an initializer. One computed by a subgraph of constants (a bias written as an expanded zero) is
  declared by burn-onnx and never written: the build passes and the model fails to load ("Missing tensors").
- `@torch.jit.script_if_tracing` leaves an `If` in the graph: use the plain function, traced at the fixed size.
- The TorchScript exporter runs the network while it traces it (60 GB for BiRefNet HR at 2048²); the dynamo
  exporter doesn't (2 GB), with `optimize=False`. ONNX Runtime with its arena on needed more than 44 GB to record
  that model's reference, and 20 GB with it off (`reference.py` turns it off).
- onnxsim folds constants with the `onnxruntime` package when the image has one: installing it before the
  simplification changed the last digits of ViTMatte's resized position tables (by 0.000002 at most). A recipe pins
  it; one whose graph must stay the same bytes installs it after simplifying, as `depth-da3` and `matte-vitmatte` do.
- burn keeps the GPU memory a model's worst moment asked for. After a model that asks for much
  (`subject_hr`: 11 GB), `device.memory_cleanup()` gives it back, at about 0.2 s for the next task.
- Two installs don't give the same masks to the last digit: what burn's autotune picks decides the order f16 sums
  are made in. A mask comparison between two programs is made on a copy of the same cache.
