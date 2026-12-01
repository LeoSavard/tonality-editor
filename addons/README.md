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
   publisher's code and weights (pinned by commit and SHA-256) and exports the network to `<id>.onnx`.
2. **One program holds them all.** `addons/Dockerfile`, given those files as the build context `onnx` and the
   chosen ids as `ADD_ONS`, compiles a single `tonality-ml` from this checkout with each add-on's feature: its graph's
   crate (`crates/ml-models/<the id after its first dash>`) generates the Rust from the ONNX file as it compiles.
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
