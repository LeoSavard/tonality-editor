# Add-ons

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

An add-on is a model that no Tonalité image includes. When you ask for one, your server downloads the model from its
publisher and builds it for itself. Tonalité publishes only the recipe in this folder, never the weights, the
generated code or the program. So a model whose licence lets you use it, but doesn't let Tonalité distribute it, can
come in this way too. A server without add-ons works exactly as before.

    ./install --add-on depth-da3,matte-vitmatte     build these with the image, and mount them into the server
    ./install --add-on none                         stop using add-ons (the built folder stays in <install>/addons)

The installer rebuilds your add-ons whenever it rebuilds the image, so they always match the server beside them. In
the editor, **Settings → Models** lists the add-ons with their licences and costs, and gives the command for one
that isn't built.

## How they are made

1. **Each recipe exports its model.** `addons/<id>/Dockerfile`, built from the repository's root, downloads the
   publisher's code and weights, pinned by commit and SHA-256. It exports the network to `<id>.onnx` and checks it
   against what burn-onnx imports. Beside it, it records what ONNX Runtime answers for a fixed picture
   (`<id>-synthetic.parity.json` and its `.f32` files). "Adding a model", below, describes each step.
2. **One program holds them all.** `addons/Dockerfile` takes those files as its build context `onnx`, and the
   chosen ids as `ADD_ONS`. It compiles a single `tonality-ml` from this checkout, with each add-on's feature. Each
   add-on's graph has a crate in `crates/ml-models/` (the package `tonality-ml-<the id after its first dash>`),
   which generates the Rust from the ONNX file as it compiles. Out come `tonality-ml`, each add-on's weights beside
   it as `<id>.bpk`, and `add-on.json`, which names the add-ons inside and the Tonalité version and burn-onnx
   converter it was built for.
3. **The server runs it in place of the built-in one.** The installer mounts `<install>/addons` read-only at
   `/addons`; elsewhere, `TONALITY_ADD_ONS` names the folder. The worker (`crates/worker/src/models.rs`,
   `add_on_program`) runs that program only when its `add-on.json` names the worker's own version and converter.
   Otherwise it keeps the built-in program and lists the add-ons as needing a rebuild. The add-on program answers
   every task the built-in one does.

The release check's `addons` stage exports every recipe and compiles the program with all of them.
`dev/periodic-check` does the same, nightly and weekly.

## The add-ons

| Add-on | Model | Licence | What it changes |
|---|---|---|---|
| `depth-da3` | Depth Anything 3 Metric-Large (ByteDance Seed); code at `3d835ec`, weights at revision `4010e39` | Apache-2.0, code and weights | Depth comes from DA3 instead of V2 Small, and DA3's own sky mask is taken as the far plane. See docs/research/depth-anything-3.md. |
| `matte-vitmatte` | ViTMatte-B, trained on Composition-1k (Hust Vision Lab); weights at revision `bf486d0` | Code MIT. The weights are marked Apache-2.0, but were trained on Adobe's Composition-1k, whose terms are understood to limit models trained on it to non-commercial use. | Refines the subject mask's edge as a second step: "Refine edges" in Masks, or with the first mask where the person chose that in Settings. A trimap is made from BiRefNet lite's mask (10 px either side of its edge, at 1024²), and ViTMatte computes the alpha in that band, in full precision. See docs/research/matting.md. |
| `subject-hr` | BiRefNet HR-matting (Zheng Peng et al.); code and weights at revision `5d6b6f8` | MIT, code and weights, by its model card, which doesn't state the training data | Makes the subject mask with this model at 2048², in f16, instead of BiRefNet lite at 1024²: hair, fur and whiskers are followed to their tips. Refine edges isn't offered on its masks. It takes about 2.6 s a photo and needs 7.1 GB of free GPU memory; with less, the built-in model answers ("Which model answers", below). See docs/research/matting.md. |
| `segment-sam21` | SAM 2.1 (Meta), Base+ by default (`hiera-base-plus` at revision `b732075`; Tiny, Small and Large pinned beside it, chosen with `./install --set segment_size=…`) | Apache-2.0, code and weights | A mask for each person: `person-1`, `person-2`… after `clothes` in the mask set, each face naming its person. Each face is prompted with a point on it and a box grown to the person's extent in the subject mask; what is left of the subject where the parts model sees hair, skin or clothes is prompted as people without a face in view; where two overlap, each pixel goes to the surer one. Two graphs: the encoder once a photo, in f16 (0.22 s, 0.8 s with its loading; 1.7 GB), the decoder once a person, in f32 (0.04 s; 0.35 GB). Never on the CPU. See docs/research/people-masks.md. |
| `subject-small` | BiRefNet lite (Zheng Peng et al.), the built-in model's own network; code and weights at revision `aa62cd8` | MIT, code and weights | **No longer used.** Where the GPU has no room for the built-in model, the CPU now runs it at its full 1024², so no task turns to this one. The recipe stays for a machine with a small GPU and a slow CPU. It made the subject at 768² in 1.2 GB, within 1 % of the 1024² mask on three pictures (IoU 0.989 to 0.995), with a less fine edge. |

## Which model answers

Each task is answered by the best of its models that the GPU has room for at that moment
(`crates/ml/src/memory.rs`). Where the GPU has no room even for the built-in model, the CPU runs that model in full,
with burn's Flex backend. The owner chose this because "a fast CPU is increasingly commonplace and GPUs with lots of
RAM are hard to come by".

To know what is free, the program asks the driver, through Vulkan's `VK_EXT_memory_budget`, which counts other
programs too. Where the driver can't say, it assumes three quarters of the GPU's memory. `--gpu-share` keeps a share
of that: the worker sets it to 0.8, so the renderer keeps room for its next export. `--gpu-memory GB` sets a ceiling
on top. Each reply names the models that made it (`madeBy`), and the log says when a model was passed over:

    tonality-ml: memory: subject-hr needs 6.9 GB, 5.8 GB is free and 0.2 GB held: it doesn't fit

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
| People | `segment-sam21`: its encoder once a photo, then its decoder once a person; never on the CPU | Base+: 1.7 GB, then 0.35 GB |

The program itself takes up to 0.26 GB beside the models. Before a model runs, the program compares what it needs
with what is free. If it doesn't fit, the program:

1. gives back the memory that earlier tasks left;
2. then unloads the other models, which load again when asked for;
3. then lets the next model in the task's list answer, and after the last one, the CPU.

`subject-hr` never runs on the CPU: with four times the pixels, it would take minutes a photo there. Nor does
`segment-sam21`: where the GPU has no room for it, the photo has no masks per person, the log says why, and the other
masks are made as ever.

What each model took under memory ceilings on one GPU, as the lab measured it, is in
[docs/research/ml-cold-start.md](../docs/research/ml-cold-start.md), §23. A ceiling on a large GPU is not a small
GPU, though, and none was at hand. A small GPU adds an allocation that fails, which burn doesn't recover from; the
plan exists so that none is asked for.

## Adding a model

A model goes through the same steps from its publisher's weights to a task in `tonality-ml`, whether it ships or is
an add-on. Each step has a tool, and each tool stops the build when the step fails. So what a model needs is found
in minutes, by the step that knows, not by the first photo that looks wrong. `addons/template/` is a recipe to
copy, and `addons/subject-hr/` is one filled in.

| Step | With | It stops when |
|---|---|---|
| 1. Export at the size the model will run at | The recipe's `export.py`: `patterns.export` (the dynamo exporter, `optimize=False`, one fixed input), under `capped.py` | A pattern from `patterns.py` no longer computes what the original operation does; the export holds more than 45 GB, or leaves the machine under 10 GB |
| 2. Simplify | `simplify.py` (onnxsim's Python function) | The simplified graph doesn't match the exported one |
| 3. Record the reference | `reference.py`: ONNX Runtime's outputs for a fixed picture, prepared as `tonality-ml` prepares it for that model | — |
| 4. Fix and check for burn-onnx | `onnxfix.py`, with `--precision full` for a model kept in f32 | Something is left that burn-onnx can't import, would load without its weights, or would compute wrongly in f16 |
| 5. Generate and compile | The model's crate (`crates/ml-models/<model>/build.rs`); to try a graph first, `tonality-ml-import check <graph.onnx>` | burn-onnx refuses the graph |
| 6. Compare with the reference | `TONALITY_ML_PARITY=<references> cargo test -p tonality-ml parity` | An output is past the model's limits (`POLICIES` in `crates/ml/src/lib.rs`) |
| 7. On the server, at any time | `tonality-ml --models <weights> --cache <cache> check [<references>]` | A model computes something different with the kernels kept in that cache than with kernels compiled anew; or, with the references, an output is past its limits from ONNX Runtime's |

**Trying a model before it has a crate.** Put its fixed graph in one folder and its references in another, then:

    TONALITY_PROBE_ONNX=<graphs> cargo build --release -p tonality-ml --features probe
    tonality-ml --models <weights> --cache <cache> probe <references> [--only f16|f32] [--save <outputs>]

This runs the model in f16, as models run here, and in f32. For each output, it prints how far it is from ONNX
Runtime's: the largest, mean and 99th-percentile difference, and the correlation. That measurement decides the
model's precision: f16 (`Floats::Half`) when it stays close enough, and f32 (`Floats::Full`) when it doesn't, at
about twice the time and memory.

When a change of precision alters a mask, `sidebyside.py` makes the picture the owner chooses from; for a matting
model, `--band` keeps only the unknown band. When f16 is far off, `taps.py` turns some of the graph's inner values
into outputs too. They are recorded and probed the same way, and the first one whose `relative` difference jumps is
where to look.

**Then, in the code:**

1. The model's crate in `crates/ml-models/`: copy `vitmatte`'s three files. An add-on's package is named
   `tonality-ml-<its id after the first dash>`.
2. Its feature and dependency in `crates/ml/Cargo.toml`.
3. Its entry in `POLICIES`: its precision, limits about twice what the probe measured, and what it needs on the GPU.
   Put a guess for the last one: `cargo test -p tonality-ml needs -- --test-threads=1 --nocapture` prints what the
   model holds, and fails until the figure is close.
4. Its task in `crates/ml/src/lib.rs`, as `depth_da3` and `subject_hr` are, after `room` has said it fits.
5. Its line in `Ml::models`, `Ml::graph`, `Ml::loaded`, `Ml::unload` and `Ml::fixed_inputs` (its inputs' shapes, for
   `check`).
6. For an add-on, the worker's side: an entry in `ADD_ONS` (`crates/worker/src/models.rs`) with its licence and
   cost; the words it is credited with (`crates/worker/src/ml.rs`); and the size the worker asks for and sends
   (`crates/worker/src/model_masks.rs`). `subject-hr`, for example, sees nothing more than BiRefNet lite unless the
   picture sent is 2048 pixels long, not 1024.

**A model of several graphs**, as SAM 2.1 is (an encoder once a picture, a decoder once a prompt): one add-on id, and
one crate (`crates/ml-models/sam21`) whose `build.rs` generates each graph as a module of its own from
`<id>-<graph>.onnx`. Each graph is a model of its own in `POLICIES` (`<id>-<graph>`, with its own precision) and has
its own references; `addons/Dockerfile` copies each graph's weights beside the program as `<id>-<graph>.bpk`. A graph
with an integer input (the decoder's `labels`) has it recorded as whole numbers in f32 by `reference.py`;
`parity::Values::integers` gives them back as integers, and `Ml::graph` feeds them so.

## What conversions have taught

Each of these is checked by `onnxfix.py` or written into `patterns.py`, so it isn't learnt again.

- **No float tensor made at run time in f16.** A model run in f16 must not make a float tensor at run time from
  anything else: a mask cast to float, an integer cast back to float, `ConstantOfShape`, or a `Range` of floats.
  burn-onnx 0.22.0-pre.4 types such a tensor as f32 by name. It then meets f16 values, and burn computes garbage
  without an error. BiRefNet HR was thought inaccurate in f16 because of this. With a mask cast and multiplied in,
  its alpha was 0.030 from ONNX Runtime's on average (correlation 0.97); with the same mask applied by
  `torch.where`, 0.00018 (correlation 0.999996).
- **A position as an integer plus a fraction.** f16 holds whole numbers only up to 2048, and near 500 its steps are a
  quarter. So a sampling position is kept as an integer plus a fraction, never as one float. For BiRefNet HR, that
  brought 99 % of the alpha's pixels from within 0.0049 of ONNX Runtime's to within 0.0012.
- **A weight must be an initializer.** A weight computed by a subgraph of constants, such as a bias written as an
  expanded zero, is declared by burn-onnx and never written. The build passes, and the model fails to load
  ("Missing tensors").
- **No `@torch.jit.script_if_tracing`.** It leaves an `If` in the graph. Use the plain function, traced at the fixed
  size.
- **The dynamo exporter, with `optimize=False`.** The TorchScript exporter runs the network while it traces it, which
  took 60 GB for BiRefNet HR at 2048²; the dynamo exporter took 2 GB. To record that model's reference, ONNX Runtime
  needed more than 44 GB with its arena on, and 20 GB with it off; `reference.py` turns it off.
- **`onnxruntime` installed after simplifying.** onnxsim folds constants with the `onnxruntime` package when the image
  has one. Installing it before the simplification changed the last digits of ViTMatte's resized position tables, by
  0.000002 at most. A recipe pins it, and a recipe whose graph must stay the same to the byte installs it after
  simplifying, as `depth-da3` and `matte-vitmatte` do.
- **Large allocations share 2 GB pages.** burn keeps the GPU memory that a model's worst moment asked for, and its own
  pools give each allocation over 256 MB a page of exactly its size: BiRefNet HR held 11.1 GB. With those
  allocations sharing 2 GB pages (`memory::pools`), it holds 6.4 GB, at the same speed and with the same masks to
  the byte.
- **A smaller size is chosen below the step.** What a graph holds jumps where one of its tensors passes 256 MB,
  because that tensor then needs a 2 GB page: BiRefNet lite takes 1.1 GB at 768² and 3.2 GB at 896². So a smaller
  size for a small GPU is chosen below the jump, not by its pixel count.
- **A download called dynamic may not be.** onnx-community's BiRefNet lite declares 1024² and has that size folded
  into its constants. Another size needs an export from PyTorch (`addons/subject-small/`).
- **One tuning level per cache.** When CubeCL first tunes, it measures the device, with 2 GB reserved outside burn's
  pools at moments nobody chooses. A cache made by this program tunes at the level that doesn't
  (`tunes_every_candidate` in `crates/ml/src/lib.rs`). A cache keeps one tuning level for life: mixing the two gave
  a wrong parts mask here.
- **Check a cache after an update.** A kernel kept in the cache can be served where it doesn't fit, with no error;
  that was the wrong mask above. `tonality-ml --models <weights> --cache <cache> check` runs each model with the kept
  kernels and with kernels compiled anew, and the two outputs must match to the bit. It takes half a minute on a
  cache in use. Run it after an update of burn, of the GPU's driver, or of a model.
- **Two installs differ in the last digit.** What burn's autotune picks decides the order in which f16 sums are made,
  so two installs don't give the same masks to the last digit. Compare masks from two programs on copies of the same
  cache.
