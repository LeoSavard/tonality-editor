# Add-ons

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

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
| `matte-vitmatte` | ViTMatte-B, Composition-1k (Hust Vision Lab), weights at revision `bf486d0` | Code MIT; weights marked Apache-2.0, but trained on Adobe's Composition-1k, whose terms are understood to limit models trained on it to non-commercial use | The subject mask's edge refined, as a second step ("Refine edges" in Masks, or with the first where the person chose that in Settings): a trimap from BiRefNet lite's mask (10 px either side of its edge, at 1024²) and ViTMatte's alpha in the band, in full precision; docs/research/matting.md |
| `subject-hr` | BiRefNet HR-matting (Zheng Peng et al.), code and weights at revision `5d6b6f8` | MIT, code and weights (the model card; its training data isn't stated there) | The subject mask from this model at 2048², in f16, in place of BiRefNet lite at 1024²: hair, fur and whiskers followed to their tips. Refine edges isn't offered on its masks. About 2.6 s a photo. It needs 7.1 GB of GPU memory free; where there is less, the built-in model answers ("Which model answers", below); docs/research/matting.md |
| `subject-small` | BiRefNet lite (Zheng Peng et al.), the built-in model's own network, code and weights at revision `aa62cd8` | MIT, code and weights | **Not used since 2026-12-04**: where the GPU hasn't room for the built-in model, the CPU runs it at its full 1024² (the owner's choice), so no task turns to this one. The recipe stays, for a machine with a small GPU and a slow CPU. It was the subject at 768² in 1.2 GB, within 1 % of the 1024² mask on three pictures (IoU 0.989 to 0.995), its edge less fine |

## Which model answers

A task is answered by the best of its models that the GPU has room for when it is asked
(`crates/ml/src/memory.rs`), and where the GPU hasn't room for its built-in model, the CPU runs that one in full
(burn's Flex backend; the owner, 2026-12-04: "a fast CPU is increasingly commonplace and GPUs with lots of RAM are
hard to come by"). The program asks the driver what is free (Vulkan's `VK_EXT_memory_budget`, which counts other
programs) and, where the driver can't say, takes three quarters of the GPU's memory. `--gpu-share` takes a share
of that, which the worker sets to 0.8 so the renderer keeps room for its next export; `--gpu-memory GB` puts a
ceiling on top. Each reply names the models that made it (`madeBy`), and the
log says when one was passed over: `tonality-ml: memory: subject-hr needs 6.9 GB, 5.8 GB is free and 0.2 GB held:
it doesn't fit`.

| Task | Its models, best first | Needs, alone on the GPU |
|---|---|---|
| Subject | `subject-hr`, 2048² | 6.9 GB |
| | BiRefNet lite, 1024², in f32 | 7.1 GB |
| | BiRefNet lite on the CPU | none |
| Refine edges | BiRefNet lite, then `matte-vitmatte` | 7.1 GB, then 3.2 GB; on the CPU where they don't fit |
| Depth | `depth-da3` | 1.3 GB |
| | Depth Anything V2 Small, then on the CPU | 0.2 GB |
| Parts | MediaPipe multi-class, then on the CPU | 0.2 GB |
| Faces | YuNet, then on the CPU | 0.04 GB |

The process takes up to 0.26 GB beside them. Before a model runs, what it needs is compared with what is free.
When it doesn't fit beside what earlier tasks left, that is given back; when it still doesn't, the other models
are unloaded, and load again when asked for; when it doesn't fit alone, the next model answers, and after the last
one the CPU. Never `subject-hr` on the CPU: four times the pixels, minutes a photo there.

The lab's measurement of the plan as it was on 2026-12-02 (BiRefNet lite in f16 at 3.1 GB, ViTMatte run with it,
`subject-small` the last resort), kept as the record of what each model takes: a full mask set with the four
add-ons, under ceilings on one GPU (RTX 4000 Ada, 20 GB of which 12.8 GB free). "Most taken" is the most the
process had of the GPU, on a new cache and then on that cache tuned:

| Ceiling | Subject by | Depth by | Most taken, new cache | Tuned | Warm set |
|---|---|---|---|---|---|
| none | `subject-hr` | `depth-da3` | 7.4 GB | 7.2 GB | 3.4 s |
| 8 GB | `subject-hr` | `depth-da3` | 7.3 GB | 7.2 GB | 3.4 s |
| 6 GB | BiRefNet lite and `matte-vitmatte` | `depth-da3` | 4.3 GB | 4.3 GB | 4.3 s |
| 4 GB | BiRefNet lite and `matte-vitmatte` | `depth-da3` | 3.5 GB | 3.4 GB | 5.0 s |
| 3 GB | `subject-small` | `depth-da3` | 1.7 GB | 1.7 GB | 0.85 s |
| 2 GB | `subject-small` | `depth-da3` | 1.7 GB | 1.7 GB | 0.98 s |
| 1.5 GB | `subject-small` | Depth Anything V2 Small | 1.2 GB | 1.1 GB | 0.32 s |
| 1 GB | refused: `subject-small` needs 0.9 GB and the process 0.26 GB | | | | |

At 4 GB the models took turns (BiRefNet lite and ViTMatte didn't fit together), which was the 0.7 s more a set.

A ceiling on a large GPU is not a small GPU: none was at hand. What a small one adds is an allocation that
fails, which burn doesn't recover from, and the plan is there so that none is asked for.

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
| 7. On the server, any time | `tonality-ml --models <weights> --cache <cache> check [<references>]` | a model computes something else with the kernels kept in that cache than with kernels compiled anew; with the references, an output is past its limits of ONNX Runtime's |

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
in `POLICIES` (its precision, limits about twice what the probe measured, and what it needs on the GPU: put a
guess, and `cargo test -p tonality-ml needs -- --test-threads=1 --nocapture` prints what it holds and fails until
the figure is near it), its task in `crates/ml/src/lib.rs` (what `depth_da3` or `subject_hr` are, after `room`
has said it fits), and its line in `Ml::models`, `Ml::graph`, `Ml::loaded`, `Ml::unload` and `Ml::fixed_input`
(its input's shape, for `check`). For an add-on, the worker's side: an entry in `ADD_ONS`
(`crates/worker/src/models.rs`) with its licence and cost, the words it is credited with
(`crates/worker/src/ml.rs`), and whatever size the worker asks for and sends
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
- burn keeps the GPU memory a model's worst moment asked for, and its own pools give each allocation over 256 MB
  a page of exactly its size: BiRefNet HR held 11.1 GB. With those allocations sharing 2 GB pages
  (`memory::pools`) it holds 6.4 GB, at the same speed and with the same masks to the byte.
- What a graph holds takes a step where one of its tensors passes 256 MB, since it then needs a 2 GB page:
  BiRefNet lite takes 1.1 GB at 768² and 3.2 GB at 896². A smaller size for a small GPU is chosen under the step,
  not by its pixels.
- A download called dynamic may not be: onnx-community's BiRefNet lite declares 1024² and has that size folded
  into its constants. Another size is an export from PyTorch (`addons/subject-small/`).
- When CubeCL first tunes, it measures the device, with 2 GB reserved outside burn's pools at moments nobody
  chooses. A cache made by this program tunes at the level that doesn't (`tunes_every_candidate` in
  `crates/ml/src/lib.rs`). A cache keeps one tuning level for life: the two mixed gave a wrong parts mask here.
- A kernel kept in the cache can be served where it doesn't fit, with no error (that wrong mask). Whether a cache
  is sound: `tonality-ml --models <weights> --cache <cache> check` runs each model with the kept kernels and with
  kernels compiled anew, and the two outputs are to be the same to the bit. It takes half a minute on a cache in
  use, and it is the thing to run after an update of burn, of the GPU's driver, or of a model.
- Two installs don't give the same masks to the last digit: what burn's autotune picks decides the order f16 sums
  are made in. A mask comparison between two programs is made on a copy of the same cache.
