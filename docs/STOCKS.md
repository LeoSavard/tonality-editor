# From a datasheet to a stock file

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

In Tonalité, a film stock is a file: what its maker's datasheet says, read into numbers. Tonalité ships no stock and
has no decoder for any maker's sheet. You make a stock file outside the app, by hand, with a script or with an agent,
and then import it into an install:

- in the editor: Black and white → Stock → *Import a stock file…* (`POST /api/stocks`);
- or with `tonality stock import FILE…` against the install's state directory, which `./install` runs on the stock
  folder you give it.

Whether you share the file is up to you. Adding a stock never needs a rebuild. How the renderer uses it is in
[DESIGN.md](DESIGN.md) §7, "Stocks".

This page is the whole path: the format, field by field; how to read each graph of a sheet; and how to check the
result. A person or an agent can follow it with whatever tools they have. The scripts in
[`tools/stocks/`](../tools/stocks/) are worked examples of it, not the path itself.

## The rule

A stock rests on its own sheet. **Every number in the file is read from the sheet it names**, and nothing the sheet
doesn't show is filled in: not by holding a curve's last value, not from another stock, and not from a generic
shape. When a file's data doesn't cover what the model needs, the import refuses it and says which quantity and
which range. Any judgement made while reading, such as a trace through a crossing or a correction by eye, goes in
`notes`.

## The format

A stock file is JSON, in UTF-8. `crates/color/src/stock.rs` defines it; this section explains it. Unknown fields
are refused.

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
| `id` | The name an edit uses for the stock (`Monochrome.film`): lowercase letters, digits and dashes, 48 at most. Importing a file whose id is already there replaces that stock, as a corrected reading of the same sheet. |
| `name`, `maker` | As the maker writes them. |
| `sheet` | `title` and `date` (as the sheet dates itself) are required; `publication` (the maker's number) and `url` when there are any. |
| `blackAndWhite` or `colour` | One of the two. |
| `notes` | How the sheet was read: the tools, the calibration, and any judgement made. |

### A spectrum

A spectrum is a `sensitivity`, or a colour stock's dye.

| Field | What it is |
|---|---|
| `values` | 36 values, at 380, 390, … 730 nm. Read each at its wavelength, interpolating along your trace between the points you read, but never past them. |
| `covers` | The wavelengths the graph shows: its axis, from its first gridline or frame edge to its last. Not where the trace happens to stop. |
| `unit` | `relative` for a spectrogram drawn from 0 to 1, or any linear scale (only the shape is used); `log10` for a log sensitivity, as Kodak plots it; `density` for a dye. |
| `floor` | For a log scale: the graph's bottom. |

Within `covers`, a wavelength where the graph shows the film seeing nothing is `0` on a linear scale, and `null` on
a log scale (below its `floor`, which must then be given). Outside `covers`, every value is `null`.

**The model needs 380–730 nm.** A graph that ends short of that range is read in one way only: *zero stays zero*.
If the trace has already reached nothing at the last sampled wavelength inside the graph (`0`, or `null` below a log
floor), it is nothing past the graph's end too. A graph whose trace is still above nothing where it ends is refused.

### A characteristic curve

| Field | What it is |
|---|---|
| `points` | `[log₁₀ exposure, density]` pairs read off the curve, with log exposure increasing. One every 0.1 log E is plenty; at least 8. |
| `exposure` | `lux-seconds` when the axis is log lux·s (as Kodak's are), `relative` when it is relative log exposure (as ILFORD's are). |
| `developer`, `development` | As the sheet names them: `KODAK D-76`, `8 min, large tank, 20 °C`. |
| `iso` | The sheet's ISO speed, for black and white. `stock check` compares the curve's speed point with it. |

The points must cover the range a print uses:

- **down to fog**: the toe, to at least 0.1 log E below the speed point, where the density is fog + 0.1;
- **up to white**: middle grey, 1.2 log E above the speed point, plus `DEFAULT_WHITE_EV` (3.63 stops).

A curve that the fit misses by more than 0.05 density anywhere is refused too. Its points are then not a toe, a
straight line and a shoulder, or they were read wrongly.

### Colour

Colour is for reversal stocks. A `colour` stock has:

- `red`, `green` and `blue`: each a layer with its own `sensitivity` and `curve`. The three sensitivities are read on
  one scale, as the sheet draws them against each other.
- `cyan`, `magenta` and `yellow`: each dye's spectral density.
- `iso`: the sheet's speed.

A layer's curve is its Status A density over log H **in lux·seconds** (`"exposure": "lux-seconds"`), because the
layers are placed by it. It falls with exposure and is **flat at both ends**: the sheet must show D-max and D-min
over at least 0.2 log H, since the model holds the curve past them. A curve that rises with exposure, as a colour
negative's does, is refused. The fitted toe, straight line and shoulder described above are for black and white;
a colour curve is used as its points.

**Rendering a colour stock needs two standards that the repository can't carry** (DESIGN.md §7, "Colour film,
spectrally"): ISO 5-3's Status A spectral products, and ISO 7589's sensitometric daylight. You point Tonalité at
your own copies with `TONALITY_STATUS_A` and `TONALITY_ISO_DAYLIGHT`, each a CSV file that the worker reads at run
time. The first render through a stock measures its profile, which takes seconds, and keeps it under
`<cache>/stocks/`. Without the standards, a colour stock is still imported, listed and exported like any other, but
an edit that names it isn't rendered: the editor says the standards are missing and offers to go on without the
stock.

For a colour file whose graphs end short of 380–730 nm, `tonality-dev stock ends <file>` measures how much those
ends could matter. It reports each layer's share of its response from them, and how far the rendered slide moves
when the ends are filled with nothing, with the graph's last value, or with its last slope. It only measures: an
import fills nothing in.

## Reading a graph

1. **Get the graph out of the sheet.** In a PDF, a graph is either vector paths (`pdftocairo -svg -f N -l N
   sheet.pdf page.svg`; Kodak's are) or an embedded image (`pdfimages -f N -l N -png sheet.pdf p`; ILFORD's are).
   Vectors are exact, so prefer them.
2. **Calibrate both axes** from what the graph itself draws. Take two gridlines or labelled ticks per axis, as far
   apart as possible, and map page or pixel coordinates to values. In a vector graph, the frame's path gives both
   axes at once (`tools/stocks/sheets/kodak.py`). In an image, gridlines are rows and columns with long runs of dark
   pixels (`tools/stocks/hp5-plus/probe.py`). Check the calibration on a third gridline, and write it in `notes`.
3. **Trace the curve.** For vectors, take the path with the curve's dash pattern or colour, and map its points
   through the calibration. For an image, take in each column the curve's run of dark pixels and its
   darkness-weighted centre, and skip the gridline columns. Where two curves cross, or a label sits on the curve,
   follow the one you want by continuity, and say so in `notes`.
4. **Record what the graph covers**: the axis span, in nm for a spectrum. Where the trace ends inside it because the
   curve meets the axis or the floor, the sheet shows no sensitivity there: write 0, or `null` below a log floor.
   Where the graph itself ends, the sheet shows nothing: leave `null`.
5. **Sample** a spectrum from your trace every 10 nm, from 380 to 730 nm. Keep a curve's points as read, or one every
   0.1 log E.
6. **Never complete.** If the graph stops before 730 nm with its trace still above nothing, or a curve stops before
   white, the file will be refused. That is the answer: the sheet doesn't support the stock. Don't extend, hold or
   borrow. A trace that has reached nothing inside the graph needs no completing: the check reads it as nothing
   beyond the graph, from the `null`s you left there.

The scripts in `tools/stocks/` do exactly this for two kinds of sheet; `tools/stocks/README.md` has their commands.

## Checking a file

```sh
./dev/run cargo run -q -p tonality-devtools --features film -- stock check my-stock.json
```

It checks the file as an import does, so a refusal says which quantity and which range. Then it prints:

- the sensitivity's shape, at each wavelength;
- the fitted curve: fog, gradient, toe and shoulder, with the RMS and the worst miss against your points. A few
  thousandths of density is a good reading;
- the speed point and middle grey, the toe and shoulder in stops from grey, and the print curve at whole stops;
- for a curve in lux·s with the sheet's ISO, how far the speed point falls from where that ISO puts it (`0.8 / ISO`
  lux·s, by ISO 6). Within a few tenths of a stop is a sound reading of the right curve. Far off means the wrong
  development time, a misread axis, or a sheet whose curve isn't the box speed's.

Then import the file in the editor (Black and white → Stock → *Import a stock file…*) and choose it. *Export the
file* gives back exactly what was imported.
