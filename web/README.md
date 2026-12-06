# The web app

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

This is Tonalité's editor: a SvelteKit app, built as static files that `tonality serve` hands to the browser. It
renders with WebGPU, using the same WGSL shaders as the server, and talks to the server through `src/lib/api.ts`.

## Working on it

Everything runs in the development container, from the repository's root:

```sh
./dev/bootstrap        # once: installs the packages and generates the files below
./dev/serve --web      # the server, plus Vite's dev server: Svelte and TypeScript changes apply on save
./dev/run sh -c 'cd web && npm test'
```

`./dev/serve` prints the address to open. [docs/STYLE.md](../docs/STYLE.md) is the style guide every screen follows.

## Scripts

| Command | What it does |
|---|---|
| `npm run generate` | Writes the files generated from Rust: the uniform declarations, the composed shaders, the colour maths as WebAssembly, and the edit types as TypeScript. Run it after changing any of them on the Rust side. |
| `npm run build` | Builds the app into `build/`. |
| `npm run check` | Generates, then type-checks the app with svelte-check. |
| `npm test` | Runs the tests in `scripts/*.test.mjs`: the style guide, the modules list, the glossary, and the line saying who wrote each file. |
| `npm run glossary` | Turns the glossary's formulas into MathML. |

The browser tests (`scripts/*-smoke.mjs`) run against a live server; `dev/release-check` runs them all
(`dev/release/smoke.tsv` lists them).

## Where things are

| Folder | What it holds |
|---|---|
| `src/routes/` | The pages: the folders and recent photos (`+page.svelte`), the editor (`edit/`), settings, help and sign-in |
| `src/lib/editor/` | The editor's tools and panels |
| `src/lib/gpu/` | The WebGPU passes: ingest, develop, detail, lens, local adjustments |
| `src/lib/local/` | Developing a photo in the browser alone (SERVERLESS.md) |
| `src/lib/modules/` | Each module's screens: copies, depth, film, immich, intake, luts, masks, proof |
| `src/lib/ui/kit/` | The design kit: buttons, chips, sheets, tabs |
| `src/lib/generated/` | TypeScript generated from the Rust edit types; don't edit by hand |
