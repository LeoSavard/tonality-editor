# From a datasheet to a stock file

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

A film stock in Tonalité is a file: what its maker's datasheet says, read into numbers. Tonalité ships no stock and
carries no decoder for any maker's sheet. A stock file is made outside the app — by hand, by a script, or by an
agent — imported into an install (Black and white → Stock → *Import a stock file…*, `POST /api/stocks`, or
`tonality stock import FILE…` against the install's state directory, which `./install` runs on its stock folder), and
shared, or not, at its owner's discretion. Adding one never needs a rebuild. How the renderer uses it is in
[DESIGN.md](DESIGN.md) §7, "Stocks".

This page is the whole path: the format, field by field; how to read each graph of a sheet; how to check the
result. It is written so a person or an agent can follow it with whatever tools they have. The scripts in
[`tools/stocks/`](../tools/stocks/) are worked examples of it, not the path itself.

## The rule

A stock rests on its own sheet. **Every number in the file is read from the sheet it names**, and nothing the
sheet does not show is supplied: not by holding a curve's last value, not from another stock, not from a
generic shape. A file whose data does not cover what the model needs is refused on import, saying which quantity
and which range. A judgement made while reading (a trace through a crossing, a correction by eye) goes in
`notes`.

## The format

JSON, UTF-8. `crates/color/src/stock.rs` is the definition; this is its reading. Unknown fields are refused.

```json
{
  "format": "tonality-stock",
  "version": 1,
  "id": "tri-x-400",
  "name": "KODAK PROFESSIONAL TRI-X 400",
  "maker": "Kodak Alaris",
  "sheet": { "title": "KODAK PROFESSIONAL TRI-X 320 and 400 Films", "publication": "F-4017", "date": "2016-02", "url": "…" },
  "blackAndWhite": {
    "sensitivity": { "graph": "page 7, spectral sensitivity", "unit": "log10", "covers": [250, 750], "floor": 0, "values": [2.711, …, null] },
    "curve": { "graph": "page 8", "developer": "KODAK D-76", "development": "8 min, large tank, 20 °C", "exposure": "lux-seconds", "points": [[-3.4, 0.29], …] },
    "iso": 400
  },
  "notes": "How the sheet was read."
}
```

| Field | What it is |
|---|---|
| `format`, `version` | Always `"tonality-stock"` and `1`. A file of another version is refused, never guessed at. |
| `id` | What an edit names the stock by (`Monochrome.film`): lowercase letters, digits and dashes, at most 48. Importing a file with an id already there replaces it — a corrected reading of the same sheet. |
| `name`, `maker` | As the maker writes them. |
| `sheet` | `title` and `date` (as the sheet dates itself) are required; `publication` (the maker's number) and `url` when there are any. |
| `blackAndWhite` or `colour` | One of the two. |
| `notes` | How the sheet was read: tools, calibration, any judgement. |

**A spectrum** (`sensitivity`; a colour stock's dyes too):

| Field | What it is |
|---|---|
| `values` | 36 values, at 380, 390, … 730 nm. Read each at its wavelength (interpolate along your trace between the points you read; never past them). |
| `covers` | The wavelengths the graph shows — its axis, from its first gridline or frame edge to its last — not where the trace happens to stop. |
| `unit` | `relative` (a spectrogram drawn 0 to 1, or any linear scale: only the shape is used), `log10` (a log sensitivity, as Kodak plots it), or `density` (a dye). |
| `floor` | For a log scale: the graph's bottom. |

Within `covers`, a wavelength where the graph shows the film seeing nothing is `0` on a linear scale, and `null` on
a log scale (below its `floor`, which must then be given). Outside `covers` every value is `null`. **The model
needs 380–730 nm.** A graph that ends short of that is read one way only: *zero stays zero* — where the trace has
already reached nothing at the last sampled wavelength inside the graph (`0`, or `null` below a log floor), it is
nothing past the graph's end too. A graph whose trace is still above nothing where it ends is refused.

**A characteristic curve:**

| Field | What it is |
|---|---|
| `points` | `[log₁₀ exposure, density]` pairs read off the curve, log exposure increasing. Every 0.1 log E is plenty; at least 8. |
| `exposure` | `lux-seconds` when the axis is log lux·s (Kodak's), `relative` when it is relative log exposure (ILFORD's). |
| `developer`, `development` | As the sheet names them: `KODAK D-76`, `8 min, large tank, 20 °C`. |
| `iso` | The sheet's ISO speed (black and white): `stock check` compares the curve's speed point with it. |

The points must show the **toe down to fog** (to at least 0.1 log E below the speed point, where density is fog +
0.1) and run **up to white** (middle grey, 1.2 log E above the speed point, plus `DEFAULT_WHITE_EV` = 3.63 stops):
that is the range a print uses. A curve the fit misses by more than 0.05 density anywhere is refused too — the
points are then not a toe, a straight line and a shoulder, or were read wrongly.

**Colour** (`colour`; reversal stocks): `red`, `green` and `blue`, each a layer with its own `sensitivity` and
`curve`; `cyan`, `magenta` and `yellow`, each dye's spectral density; and `iso`, the sheet's speed. The three
sensitivities are read on one scale, as the sheet draws them against each other. A layer's curve is its Status A
density over log H **in lux·seconds** (`"exposure": "lux-seconds"`: the layers are placed by it), falling with
exposure, and **flat at both ends** — the sheet showing D-max and D-min over at least 0.2 log H — since the model
holds it past them. A curve that rises with exposure (a colour negative) is refused. The fitted toe, line and
shoulder above are black and white's; a colour curve is used as its points.

**Rendering a colour stock needs two standards the repository cannot carry** (DESIGN.md §7, "Colour film,
spectrally"): ISO 5-3's Status A spectral products and ISO 7589's sensitometric daylight. The operator points at
their own copies — `TONALITY_STATUS_A` and `TONALITY_ISO_DAYLIGHT`, each a CSV the worker reads at run time — and the
first render through a stock measures its profile (seconds), kept under `<cache>/stocks/`. Without them a colour
stock is imported, listed and exported as any other, and an edit naming it is not rendered: the editor says the
standards are missing and offers to go on without the stock.

`tonality-dev stock ends <file>` measures, for a colour file whose graphs end short of 380–730 nm, how much those
ends could weigh: each layer's share of its response from them, and how far the rendered slide moves when they
are filled with nothing, the graph's last value, or its last slope. It is a measurement; an import fills nothing.

## Reading a graph

1. **Get the graph out of the sheet.** A PDF's graph is either vector paths (`pdftocairo -svg -f N -l N sheet.pdf
   page.svg`; Kodak's are) or an embedded image (`pdfimages -f N -l N -png sheet.pdf p`; ILFORD's are). Vectors are
   exact; prefer them.
2. **Calibrate both axes** from what the graph itself draws: two gridlines or labelled ticks per axis, as far apart
   as possible, mapping page or pixel coordinates to values. A vector graph's frame path gives both axes at once
   (`tools/stocks/sheets/kodak.py`). In an image, gridlines are rows and columns with long runs of dark pixels
   (`tools/stocks/hp5-plus/probe.py`). Check the calibration on a third gridline. Write it in `notes`.
3. **Trace the curve.** For vectors: the path with the curve's dash pattern or colour, its points mapped through the
   calibration. For an image: per column, the curve's run of dark pixels, its darkness-weighted centre; skip
   gridline columns. Where two curves cross or a label sits on the curve, follow the one you want by continuity,
   and say so in `notes`.
4. **Record what the graph covers**: the axis span, in nm for a spectrum. Where the trace ends inside it because
   the curve meets the axis or the floor, that is the sheet showing no sensitivity there (0, or null below a log
   floor). Where the graph itself ends, the sheet shows nothing: leave `null`.
5. **Sample** a spectrum at 380–730 nm every 10 nm from your trace; keep a curve's points as read (or every 0.1
   log E).
6. **Never complete.** If the graph stops before 730 nm with its trace still above nothing, or a curve stops
   before white, the file will be refused. That is the answer: the sheet does not support the stock. Do not
   extend, hold, or borrow. (A trace that has reached nothing inside the graph needs no completing: the check
   reads it as nothing beyond the graph, from the `null`s you left there.)

The scripts in `tools/stocks/` do exactly this for two kinds of sheet; `tools/stocks/README.md` has their commands.

## Checking a file

```sh
./dev/run cargo run -q -p tonality-devtools --features film -- stock check my-stock.json
```

It checks the file as an import does — a refusal says which quantity and which range — then prints:

- the sensitivity's shape, at each wavelength;
- the fitted curve: fog, gradient, toe, shoulder, and the RMS and worst miss against your points (a few
  thousandths of density is a good reading);
- the speed point and middle grey, the toe and shoulder in stops from grey, and the print curve at whole stops;
- for a curve in lux·s with the sheet's ISO, how far the speed point falls from where that ISO puts it (`0.8 / ISO`
  lux·s, ISO 6). Within a few tenths of a stop is a sound reading of the right curve; far off means the wrong
  development time, a misread axis, or a sheet whose curve isn't the box speed's.

Then import it in the editor (Black and white → Stock → *Import a stock file…*) and choose it. *Export the file*
hands back exactly what was imported.
