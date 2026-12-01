# Add-ons

An add-on is a model no Tonalité image ships: a server builds it for itself, from the publisher's own weights, when
someone asks for it. Tonalité publishes only the recipe in this folder, never the weights, the generated code or
the program, so a model whose licence lets a person use it but not let Tonalité redistribute it can come in this
way too. A server without an add-on works exactly as before.

    ./install --add-on depth-da3          build it (with the image), and mount it into the server
    ./install --add-on none               stop using add-ons (the built folders stay in <install>/addons)

The installer builds every add-on listed in its answers again whenever it builds the image, so an add-on always
matches the server beside it. Settings → Models lists the add-ons, their licences and costs, and the command for
one that isn't built.

## How one is made

Each folder here is a recipe: a `Dockerfile` built from the repository's root with
`--output type=local,dest=<install>/addons/<id>`, producing three files:

- `tonality-ml`: the models program, compiled from this checkout with the add-on's model in it. It answers every
  task the stock one does, so the worker runs it in the stock one's place.
- the add-on's weights, which that program loads from beside itself;
- `add-on.json`: which add-on, built for which Tonalité version and burn-onnx converter. The worker
  (`crates/worker/src/models.rs`, `add_on`) runs the program only when the stamp names its own version and
  converter, and otherwise keeps the stock program and lists the add-on as needing a rebuild.

The installer mounts `<install>/addons` read-only at `/addons` (`TONALITY_ADD_ONS` elsewhere).

## The add-ons

| Add-on | Model | Licence | What it changes |
|---|---|---|---|
| `depth-da3` | Depth Anything 3 Metric-Large (ByteDance Seed), code at `3d835ec`, weights at revision `4010e39` | Apache-2.0, code and weights | Depth from DA3 in place of V2 Small, its own sky mask taken as the far plane; docs/research/depth-anything-3.md |
