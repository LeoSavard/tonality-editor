// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The glossary (docs/UX-PLAN.md, B5): every concept the editor names, with what it does to the photo and the formulas
// the code computes it by — transcribed from the code that runs, which each entry names, not from a textbook. Plain
// data with no imports: the glossary pages, the ⓘ buttons and the tests (glossary.test.mjs) read it alike. Formulas
// are TeX; `npm run glossary` turns them into MathML (`mathml.json`), which every browser draws without a script.
//
// Notation throughout: I is a pixel's linear light (R, G, B) in the working space, linear Rec.2020; Y its luminance,
// Y = 0.2627 R + 0.6780 G + 0.0593 B (`LUMA_2020`); u = log₂(Y / 0.18), its distance from middle grey in stops.
// Sliders are written by their names (E for Exposure, C for Contrast, …) at their −100…100 values unless said.

export type Formula = {
	/** The formula in TeX, as Temml reads it. */
	tex: string;
	/** What it says, in words, with every symbol named. */
	says: string;
};

export type Entry = {
	/** The address: `/help/glossary/<id>`. */
	id: string;
	/** The term as the interface writes it. */
	term: string;
	/** Its symbol, when it has one (γ). */
	symbol?: string;
	/** One line: what the ⓘ shows. */
	short: string;
	/** What it does to the photo, a paragraph per item. */
	body: string[];
	formulas?: Formula[];
	/** The units, and how the slider maps to them. */
	units?: string;
	/** Where it is computed: a file of the repository and a name in it. Checked to exist by the tests. */
	code: { file: string; symbol: string }[];
	/** Where the method comes from: a paper, a standard, a specification. */
	sources?: { title: string; url?: string }[];
	/** Other entries worth reading with it. */
	related?: string[];
};

export const ENTRIES: Entry[] = [
	// ---------------------------------------------------------------- the files
	{
		id: 'xmp-sidecar',
		term: 'XMP sidecar',
		short: 'A small file beside the photo that holds its edit and the edit’s history; the photo itself is never written.',
		body: [
			'Tonalité keeps an edit in a file of its own next to the photo, in XMP (Adobe’s Extensible Metadata Platform, ISO 16684-1), so the original stays exactly as the camera wrote it and the edit travels with it when the folder is copied or backed up. The file is named after the photo: DSC_1234.NEF.xmp, or DSC_1234.xmp when one by that name is already there.',
			'It holds the edit as it stands, every version saved before it (History), the named snapshots and the virtual copies. Edits are saved there a few seconds after each change.'
		],
		code: [{ file: 'crates/xmp/src/lib.rs', symbol: 'pub fn sidecar_path_for' }],
		sources: [{ title: 'ISO 16684-1:2019, Extensible metadata platform (XMP) — Part 1: Data model, serialization and core properties' }],
		related: []
	},

	// ---------------------------------------------------------------- light
	{
		id: 'exposure',
		term: 'Exposure',
		symbol: 'EV',
		short: 'How much light the photo is developed with, in stops: +1 doubles it, −1 halves it.',
		body: [
			'Exposure scales every channel of every pixel by the same factor, as more or less light on the sensor would. It is applied in linear light before the tone map, and nothing is clipped there: values above white are real scene range, which the tone map brings back.',
			'A RAW from a camera that records a baseline exposure (DNG’s BaselineExposure) starts from it, so Exposure 0 is the brightness its maker intended.'
		],
		formulas: [{ tex: 'I\' = I \\cdot 2^{\\,E + E_b}', says: 'Each channel of the linear light I is multiplied by two to the power of the slider E (in stops, EV) plus the file’s baseline exposure E_b (0 when it has none).' }],
		units: 'EV (stops): one stop is a factor of two in light.',
		code: [
			{ file: 'shaders/develop/exposure.wgsl', symbol: 'fn exposure' },
			{ file: 'crates/color/src/params/pack.rs', symbol: '2f64.powf(edit.exposure.ev' }
		],
		related: ['whites-blacks', 'contrast', 'tone-curve']
	},
	{
		id: 'contrast',
		term: 'Contrast',
		short: 'How far tones move away from middle grey: the slope of the tone response, in stops per stop.',
		body: [
			'Contrast stretches or compresses each pixel’s luminance in stops around middle grey (18 %), which stays where it is. It changes luminance only and keeps each pixel’s colour ratios (R/Y, G/Y, B/Y), as brighter or dimmer light would.'
		],
		formulas: [
			{ tex: 'u = \\log_2\\frac{Y}{0.18}, \\qquad v = \\left(1 + 0.5\\,\\frac{C}{100}\\right) u', says: 'u is the pixel’s luminance in stops from middle grey; Contrast C sets the slope, from 0.5 at −100 to 1.5 at +100 (never below 0.1).' },
			{ tex: 'I\' = I \\cdot 2^{\\,v - u}', says: 'The pixel’s light is scaled so its luminance lands at v, keeping its colour ratios.' }
		],
		units: '−100…100; 0 is a slope of 1 (no change).',
		code: [
			{ file: 'shaders/develop/light.wgsl', symbol: 'fn light_apply' },
			{ file: 'crates/color/src/params.rs', symbol: 'LIGHT_CONTRAST_GAIN' }
		],
		related: ['highlights-shadows', 'tone-curve']
	},
	{
		id: 'highlights-shadows',
		term: 'Highlights and Shadows',
		short: 'The contrast of the bright tones (from 1½ stops over grey) and of the dark ones (from 1½ under), set apart.',
		body: [
			'Each changes the slope of the tones past a ramp: Highlights at −100 takes the slope to a quarter above about 1½ stops over grey, darkening the bright tones and bringing what lay past white into view; Shadows at +100 does the same below 1½ stops under grey, lifting the deep shadows while black stays black. The slope changes smoothly and never reaches zero, so tones never turn over.',
			'Highlights below zero reads its ramp less from the pixel itself and more from its surroundings — its luminance less its local detail — so a bright region brought down keeps the contrast of its texture, as less light falling on it would.'
		],
		formulas: [
			{ tex: '\\rho(t) = x^3\\left(1 - \\tfrac{x}{2}\\right) + \\max(t - 1,\\,0), \\qquad x = \\operatorname{clamp}(t, 0, 1)', says: 'The ramp ρ: the integral of a smoothstep from 0 to 1 over one stop, then a straight line — how many stops a slope change of 1 adds t stops past the ramp’s start.' },
			{ tex: 'v = k\\left(u + h\\,\\rho\\!\\left(u - w\\,d - \\tfrac12\\right) + s\\,\\rho\\!\\left(-u - \\tfrac12\\right)\\right)', says: 'h = 0.75·H/100 and s = 0.75·S/100 are the Highlights and Shadows slope changes; k the Contrast slope; d the pixel’s detail (log₂ luminance less its edge-preserving base), w = max(0, −H/100) how much of it Highlights skips. The pixel is then scaled by 2^(v − u).' }
		],
		units: '−100…100 each; 0 changes nothing.',
		code: [
			{ file: 'shaders/develop/light.wgsl', symbol: 'fn light_ramp' },
			{ file: 'crates/color/src/params.rs', symbol: 'LIGHT_SLOPE_RANGE' },
			{ file: 'crates/color/src/params/pack.rs', symbol: 'fn light_uniform' }
		],
		related: ['contrast', 'clarity', 'whites-blacks']
	},
	{
		id: 'whites-blacks',
		term: 'Whites and Blacks',
		short: 'Where the tone map puts white and black: how many stops above and below middle grey reach them.',
		body: [
			'The tone map takes scene light, which has no top, to the screen’s 0…1. Above middle grey it is straight up to a shoulder that rolls the remaining range into white at the white point; below grey a smooth S takes the shadows down to the black point. Whites moves the white point (positive brings white closer, so more clips), Blacks the black point.',
			'At 0, a RAW edit at process version 12 (every edit begun since December 2026) has the points the cameras draw their curve with: black 5.8 stops under middle grey, white 4.65 over it, where a blown highlight still reaches white. Chosen in a blind comparison on real photos, together with the tone rendering at X 50, Y 25 and Out-of-gamut colour at 100. An edit made before keeps its process version, and with it the points it had at 0, 8 under and 3.63 over: its look does not change.'
		],
		formulas: [
			{ tex: 'W = W_0 - 2\\,\\frac{\\text{Whites}}{100}, \\qquad B = B_0 - 3\\,\\frac{\\text{Blacks}}{100}', says: 'The white and black points, in stops from middle grey. W₀ = 4.65 and B₀ = −5.8 at process version 12 and later; 3.63 and −8 before.' },
			{ tex: 's(u) = \\begin{cases} u & u \\le k \\\\ k + (h - k)\\left(1 - (1 - t)^{n}\\right) & k < u < W, \\quad t = \\frac{u - k}{W - k} \\end{cases}', says: 'Above grey: straight to the knee k, then a shoulder of order n = 3 reaching h = 2.474 stops (log₂(1/0.18), white) at the white point W; k = (n·h − W)/(n − 1), held within 0…h. The display value is the sRGB encoding of 0.18·2^s(u).' },
			{ tex: 'f(u) = \\frac{\\sigma(x) - \\sigma(0)}{\\sigma(1) - \\sigma(0)}, \\qquad x = \\frac{u - B}{W - B}, \\quad \\sigma(x) = \\frac{1}{1 + e^{-q(x - p)}}', says: 'Below grey: a logistic curve of the tone’s place x between the black and white points, its steepness q and pivot p set by the tone settings, normalised to run from 0 at the black point.' }
		],
		units: '−100…100 each.',
		code: [
			{ file: 'shaders/develop/tone.wgsl', symbol: 'fn straight_stops' },
			{ file: 'shaders/develop/tone.wgsl', symbol: 'fn tone_curve_stops' },
			{ file: 'crates/color/src/params.rs', symbol: 'DEFAULT_WHITE_EV' },
			{ file: 'crates/color/src/params.rs', symbol: 'CAMERA_POINTS_VERSION' }
		],
		related: ['exposure', 'tone-curve', 'tone-rendering']
	},
	{
		id: 'clarity',
		term: 'Clarity',
		short: 'Local contrast at the scale of shapes, the midtones’ above all: small values a gentle lift, the top a strong, gritty one.',
		body: [
			'Clarity raises or lowers detail in the photo’s log luminance between a fine edge-preserving blur (about 0.3 % of the long edge) and a wider one. Raised, the wide blur reaches 3 % of the long edge and smooths anything gentler than about three quarters of a stop, so cloud structure and clumps of leaves are raised with the finer detail; lowered, the wider blur is a stricter one (2.5 %, half a stop), so inner textures flatten while edges stay. It is a gain on all three channels alike: hue and saturation stay, only contrast moves.',
			'The gain follows a curve: +10 to +25 is a subtle lift, +30 to +50 clearly punchier, +60 to +100 a gritty relief, with a glow along strong edges near the top. It is weighted to the midtones, fading out over the 2.5 stops above black and the 1.5 below white, so deep shadows and near-clipped highlights stay as they are.',
			'An edit saved before process version 14 keeps the Clarity it was made with: the stricter band both ways, in proportion to the slider.'
		],
		formulas: [
			{ tex: '\\Delta = T\\,(\\ell - B_f) + g(C)\\,w(e)\\,(B_f - B_w), \\qquad I\' = I \\cdot 2^{\\,1.5\\tanh(\\Delta / 1.5)}', says: 'ℓ is the pixel’s log₂ luminance, B_f and B_w its fine and wide guided-filter bases (B_w the stricter B_m when Clarity is below zero); T = Texture/100. The change is softly limited to ±1.5 stops.' },
			{ tex: 'g(C) = 2.5\\,C\\,(\\tfrac12 + \\tfrac12 C) \\;(C > 0), \\qquad g(C) = C\\,(\\tfrac12 + \\tfrac12 |C|) \\;(C < 0)', says: 'C = Clarity/100: gentle near 0, the band 3.5 times its contrast at +100, removed at −100. w(e) is the midtone weight at the surroundings’ level e, in stops from middle grey.' }
		],
		units: '−100…100.',
		code: [
			{ file: 'shaders/develop/local.wgsl', symbol: 'fn local_contrast' },
			{ file: 'crates/color/src/params.rs', symbol: 'pub fn clarity_gain' },
			{ file: 'crates/color/src/params.rs', symbol: 'CLARITY_WIDE_RADIUS' }
		],
		sources: [{ title: 'K. He, J. Sun, X. Tang, “Guided Image Filtering”, IEEE TPAMI 35(6), 2013' }],
		related: ['texture', 'highlights-shadows']
	},
	{
		id: 'texture',
		term: 'Texture',
		short: 'Local contrast at the finest scale: surfaces’ grain and detail, raised or smoothed.',
		body: ['Texture is Clarity’s finer band: the pixel’s log luminance less its fine edge-preserving base, the detail smaller than about 0.3 % of the long edge and gentler than √0.04 = 0.2 stops. See Clarity for the formula.'],
		units: '−100…100.',
		code: [
			{ file: 'shaders/develop/local.wgsl', symbol: 'fn local_contrast' },
			{ file: 'crates/color/src/params.rs', symbol: 'TEXTURE_RADIUS' }
		],
		related: ['clarity', 'sharpening']
	},
	{
		id: 'dehaze',
		term: 'Dehaze',
		short: 'Removes (or adds) the veil of air between the camera and the scene, estimated from the photo itself.',
		body: [
			'Haze is light scattered by the air on its way: the farther a thing, the more of its own light is replaced by the air’s colour. The amount of air at each pixel is estimated by the dark channel prior — in a clear scene, most patches have some channel near black — refined to the photo’s edges, and each pixel is taken back toward (or further from) its own light.'
		],
		formulas: [
			{ tex: 'I = J\\,t + A\\,(1 - t)', says: 'Koschmieder’s law: what the camera sees, I, is the scene’s light J dimmed by the transmission t plus the airlight A filling in.' },
			{ tex: 'I\' = A + (I - A)\\, t^{\\,e - 1}, \\qquad e = 1 - \\frac{D}{100}', says: 'Dehaze D changes the air’s optical depth by the factor e: +100 (e = 0) removes the haze found, −100 (e = 2) doubles it. t is held at least at 1 − min_c(I_c / A_c) and at 0.1, so dark detail isn’t inverted into a tint.' }
		],
		units: '−100…100.',
		code: [{ file: 'shaders/develop/haze.wgsl', symbol: 'fn haze_apply' }],
		sources: [
			{ title: 'K. He, J. Sun, X. Tang, “Single Image Haze Removal Using Dark Channel Prior”, CVPR 2009' },
			{ title: 'G. Meng et al., “Efficient Image Dehazing with Boundary Constraint and Contextual Regularization”, ICCV 2013' }
		],
		related: ['depth-effects']
	},
	{
		id: 'tone-curve',
		term: 'Tone curve',
		short: 'Your own curve from input tone to output tone, applied after the tone map; colour ratios are kept.',
		body: [
			'The points you place are joined by a monotone cubic — a curve that never overshoots between points, so rising points can never invert tones. It maps the tone value the tone map produced (0 black, 1 white, display-encoded) to a new one, and the pixel’s light is scaled to match, keeping its colour.'
		],
		formulas: [{ tex: 'e\' = f(e), \\qquad I\' = I \\cdot \\frac{\\operatorname{dec}(e\')}{Y}', says: 'f is the monotone cubic through your points (Fritsch and Carlson), tabulated; e the tone value; dec the sRGB decoding back to light.' }],
		code: [
			{ file: 'crates/color/src/spline.rs', symbol: 'Monotone' },
			{ file: 'shaders/develop/tone.wgsl', symbol: 'fn tone_apply' }
		],
		sources: [{ title: 'F. N. Fritsch, R. E. Carlson, “Monotone Piecewise Cubic Interpolation”, SIAM J. Numer. Anal. 17(2), 1980' }],
		related: ['whites-blacks', 'contrast']
	},

	// ---------------------------------------------------------------- colour
	{
		id: 'white-balance',
		term: 'White balance',
		short: 'Which light the photo was taken under, so that what was white comes out white: a temperature and a tint.',
		body: [
			'Temperature places the light on the Planckian locus, the colours of glowing bodies, in kelvin; Tint moves it off the locus, toward green or magenta. The camera’s colour matrix says how it would have recorded that light, and each channel is divided by that response, so the light becomes neutral (a diagonal scaling in the camera’s own space, after von Kries).',
			'The slider names what happens to the image: a higher temperature makes the photo warmer (it assumes bluer light, which it then takes out); positive tint makes it more magenta.'
		],
		formulas: [
			{ tex: '(x, y) = \\text{locus}(T) + \\frac{\\text{tint}}{3000}\\,\\hat n', says: 'The light’s chromaticity: Krystek’s approximation of the Planckian locus at temperature T, moved along the locus’s normal n̂ in CIE 1960 (u, v) by tint/3000.' },
			{ tex: 'n = M_{\\text{cam}}\\, \\text{XYZ}(x, y), \\qquad I\'_{\\text{cam}} = \\left(\\tfrac{n_G}{n_R},\\; 1,\\; \\tfrac{n_G}{n_B}\\right) \\odot I_{\\text{cam}}', says: 'n is the camera’s response to that light (its XYZ → camera matrix); the multipliers make n grey, green held at 1.' }
		],
		units: 'Temperature in kelvin (2,000–12,000); tint −150…150.',
		code: [
			{ file: 'crates/color/src/cct.rs', symbol: 'fn temp_tint_to_xy' },
			{ file: 'crates/color/src/camera.rs', symbol: 'pub fn resolve' },
			{ file: 'shaders/develop/wb.wgsl', symbol: 'fn white_balance' }
		],
		sources: [{ title: 'M. Krystek, “An algorithm to calculate correlated colour temperature”, Color Research & Application 10(1), 1985' }],
		related: ['colour-space']
	},
	{
		id: 'hue-chroma-luminance',
		term: 'Hue, chroma and luminance',
		short: 'Which colour (hue), how far from grey (chroma), how bright (luminance or lightness) — in OKLab.',
		body: [
			'The mixer and colour grading work in OKLab, a space built so equal distances look about equally different: L is perceived lightness, a and b the colour’s position. Chroma is the distance from grey and hue the angle around it. Luminance is the photometric Y of the light itself, which the light controls use.'
		],
		formulas: [
			{ tex: 'C = \\sqrt{a^2 + b^2}, \\qquad h = \\operatorname{atan2}(b, a)', says: 'Chroma and hue from OKLab’s a and b.' },
			{ tex: 'Y = 0.2627\\,R + 0.6780\\,G + 0.0593\\,B', says: 'Luminance of linear Rec.2020 light.' }
		],
		code: [
			{ file: 'shaders/common/color.wgsl', symbol: 'rec2020_to_oklab' },
			{ file: 'shaders/common/color.wgsl', symbol: 'LUMA_2020' }
		],
		sources: [{ title: 'B. Ottosson, “A perceptual color space for image processing”, 2020', url: 'https://bottosson.github.io/posts/oklab/' }],
		related: ['mixer', 'colour-grading']
	},
	{
		id: 'mixer',
		term: 'Mixer',
		short: 'Eight hue bands, each moved in hue, chroma and lightness on its own; greys left alone.',
		body: [
			'Each of the eight bands is centred on a hue of OKLCh’s circle. A colour between two centres takes both bands’ changes, weighted by a raised cosine, so there are no seams; colours near grey are spared by a guard that fades in with chroma.',
			'Where the bands act depends on when the photo’s mixer was first used. A photo whose mixer is first moved now has its bands act on the scene’s light, before the tone curve, in J, M and h of CAM16 (the bands’ centres taken to the same colours there): a change holds through exposure and contrast, as part of the look. An edit that already had mixer values keeps the mixer it was made with: in OKLab, after the tone curve, as above. A developed file’s mixer is always the second.'
		],
		formulas: [
			{ tex: 'w = \\tfrac12 + \\tfrac12\\cos(\\pi t)', says: 'The weight of the band below a hue that lies a fraction t of the way to the next band’s centre; the next gets 1 − w.' },
			{ tex: 'h\' = h + g\\,\\Delta h, \\quad C\' = C\\,(1 + g\\,\\Delta s), \\quad L\' = L + g\\,\\Delta L', says: 'Δh = 30°·Hue/100, Δs = Saturation/100, ΔL = 0.15·Luminance/100, blended between bands; g = smoothstep(0.02, 0.08, C) spares the greys.' }
		],
		units: '−100…100 per band and slider.',
		code: [
			{ file: 'shaders/develop/mixer.wgsl', symbol: 'fn color_mixer' },
			{ file: 'shaders/develop/look.wgsl', symbol: 'fn scene_look' },
			{ file: 'crates/color/src/params/pack.rs', symbol: 'fn mixer_params' }
		],
		related: ['hue-chroma-luminance', 'vibrance', 'primaries']
	},
	{
		id: 'vibrance',
		term: 'Vibrance',
		short: 'Saturation that favours muted colours: it lifts the least colourful the most and leaves the strongest alone.',
		body: [
			'Saturation scales every colour’s colourfulness by the same factor, so already strong colours can go garish first. Vibrance scales each colour by a factor that shrinks as the colour gets more colourful: muted colours gain the most, strong ones next to nothing. Negative values take colour out of muted colours first.',
			'It acts on the scene’s light before the tone curve (on a RAW; after the tones on a developed file), in J, M and h of CAM16, keeping lightness and hue.'
		],
		formulas: [
			{ tex: "M' = M\\,\\big(1 + 0.6\\, v\\, (1 - \\operatorname{smoothstep}(0, 40, M))\\big)", says: 'M the colour’s colourfulness, v = Vibrance/100; J and h unchanged.' }
		],
		units: '−100…100.',
		code: [
			{ file: 'shaders/develop/look.wgsl', symbol: 'fn scene_look' },
			{ file: 'crates/color/src/jmh.rs', symbol: 'pub fn scene_look' }
		],
		related: ['hue-chroma-luminance', 'mixer']
	},
	{
		id: 'primaries',
		term: 'Primaries',
		short: 'The red, green and blue every colour is mixed from, each turned in hue and made stronger or weaker.',
		body: [
			'Every colour in the working space is a mix of three primaries. Turning a primary’s hue or changing its strength moves every colour that contains it, smoothly and all at once: the broad strokes of a look, under what the mixer does band by band. White and greys stay where they were, because the three are rebalanced so that equal parts still make white.',
			'Each primary is turned in hue (up to 20° either way) and scaled in colourfulness (×0.5 to ×1.5) in J, M and h of CAM16; the result is one 3×3 matrix folded into the camera’s own, so it costs nothing to apply.'
		],
		formulas: [
			{ tex: "P = \\big[\\,p'_r\\; p'_g\\; p'_b\\,\\big]\\operatorname{diag}(k), \\quad k = \\big[\\,p'_r\\; p'_g\\; p'_b\\,\\big]^{-1}\\mathbf{1}", says: 'p′ each primary after its turn and scale; k rebalances them so P maps white (1, 1, 1) to white.' }
		],
		units: '−100…100 per slider.',
		code: [{ file: 'crates/color/src/jmh.rs', symbol: 'pub fn primaries_matrix' }],
		related: ['mixer', 'hue-chroma-luminance']
	},
	{
		id: 'gamut-mapping',
		term: 'Out-of-gamut colour (gamut mapping)',
		short: 'How colours beyond what the display can show meet its edge: clipped, or compressed at constant lightness and hue.',
		body: [
			"A saturated light or flower can be more colourful than the display can show. A new photo starts at 0 (Clip), as edits made before December 2026 render: each of red, green and blue is cut at the display's ceiling on its own; as one channel stops and the others go on, the colour's hue turns (a deep blue toward purple, an orange toward yellow).",
			"Above 0, the colour keeps its lightness and hue, and only its colourfulness is brought in toward the display's edge, gently: nothing moves below a knee, and above it colourfulness is compressed so the most saturated colours land just inside the edge. At 100 the knee sits at three quarters of the way to the edge; lower values start it later. Lightness, colourfulness and hue are J, M and h of CAM16. A colour lighter than the display's white goes to white. A RAW only."
		],
		formulas: [
			{ tex: "M' = E\\, f\\!\\left(\\frac{M}{E}\\right), \\quad f(r) = \\begin{cases} r & r \\le k \\\\ k + (1-k)\\tanh\\!\\frac{r-k}{1-k} & r > k \\end{cases}", says: 'M the colour’s colourfulness, E the most it can have at its lightness and hue inside the display, k = 1 − 0.25 × amount/100; J and h unchanged.' }
		],
		code: [
			{ file: 'shaders/develop/output.wgsl', symbol: 'fn gamut_map_jmh' },
			{ file: 'crates/color/src/jmh.rs', symbol: 'pub fn gamut_map' },
			{ file: 'crates/color/src/params.rs', symbol: 'pub gamut_map' }
		],
		related: ['tone-rendering', 'hue-chroma-luminance']
	},
	{
		id: 'camera-tone-map',
		term: 'ProRAW tone map',
		short: 'The tone map the iPhone made for this photo and stored in it, applied before Tonalité’s rendering, or left off.',
		body: [
			"Apple's ProRAW carries a grid of gain tables the iPhone made for the shot (ProfileGainTableMap, DNG 1.6): the local tone map Photos applies, which lifts a backlit frame's shadows and holds its sky. On, each pixel of the RAW is multiplied by the gain its table gives for its brightness, at full resolution, before anything else, as the DNG specification places it. Off, Tonalité's rendering alone, which is far darker on a backlit frame.",
			"Saved with each photo. A new photo starts On; an edit made before December 2026, when Tonalité did not apply the map, stays Off and keeps its picture. Only a file that carries a map shows the switch. Turning it over decodes the photo again (once; both are then kept)."
		],
		formulas: [
			{ tex: "c' = g(u, v, t)\\, c, \\quad t = \\operatorname{clamp}\\big(w \\cdot (R, G, B, \\min, \\max),\\; 0,\\; 1\\big)", says: 'c the pixel’s camera RGB; (R, G, B) the same pixel in linear ProPhoto RGB (RIMM, D50) after the file’s BaselineExposure; w the map’s five input weights; g the gain, interpolated bilinearly between the tables around the pixel’s position (u, v) and linearly along the table at t times its length.' }
		],
		code: [
			{ file: 'crates/raw/src/gain_table_map.rs', symbol: 'pub fn gain' },
			{ file: 'crates/raw/src/linear_dng.rs', symbol: 'fn camera_tone_map' },
			{ file: 'crates/color/src/params.rs', symbol: 'pub fn camera_tone_map' }
		],
		sources: [{ title: 'Digital Negative (DNG) Specification 1.6.0.0, ProfileGainTableMap (pages 69–71)' }],
		related: ['exposure', 'tone-rendering']
	},
	{
		id: 'tone-rendering',
		term: 'Tone rendering (the pad)',
		short: 'The math of the tone stage, chosen on a square: X where the curves act, Y where bright colours go.',
		body: [
			"A new photo starts at X 50, Y 25, the cameras' average, chosen in a blind comparison on real photos; an edit made before December 2026 stays where it was, most at the corner. X = 0: the tone map and your curve act on each pixel's luminance, and red, green and blue are scaled by the same ratio, so a pixel keeps its colour exactly; contrast never adds colour and a bright colour never turns white. X = 100 runs the same curves on red, green and blue apart, the hue held: the largest and smallest channel go through the curves and the middle one is placed between them where it was (the method the DNG specification gives for its RGB tone curve). Contrast then adds colour, and a bright colour runs to white as its channels reach the top, as a camera's or most raw developers' curves do. Between, a blend of the two.",
			"Y takes the bright tones toward white: their colourfulness falls as their lightness nears white, while lightness and hue stay as they were. Lightness, colourfulness and hue are J, M and h of CAM16, a colour appearance model, chosen over OKLab in a blind comparison on real photos because bright colours keep their hue better as they fade. Both act on a RAW only: a developed file keeps the tones it was given."
		],
		formulas: [
			{ tex: 'c_{\\text{out}} = (1 - x)\\, c\\, \\frac{T(Y)}{Y} \;+\; x\\, H\\big(c,\\, T(c)\\big)', says: 'c the pixel (linear Rec.2020), Y its luminance, T the tone map with your curve, x = X/100; T(c) is T on each channel, H holds the hue.' },
			{ tex: 'H(c, o)_i = o_{\\min} + (o_{\\max} - o_{\\min})\\, \\frac{c_i - c_{\\min}}{c_{\\max} - c_{\\min}}', says: 'The outer channels as the curve put them, each channel placed between them where it was.' },
			{ tex: "M' = M\\,\\big(1 - y\\, \\operatorname{smoothstep}(0.62,\\, 0.98,\\, J/100)\\big), \\quad J' = J,\\; h' = h", says: 'y = Y/100 on the pad; J, M, h the pixel’s lightness, colourfulness and hue in CAM16 under a display’s viewing conditions.' }
		],
		code: [
			{ file: 'shaders/develop/tone.wgsl', symbol: 'fn hue_hold' },
			{ file: 'shaders/develop/tone.wgsl', symbol: 'fn tone_to_white' },
			{ file: 'shaders/common/jmh.wgsl', symbol: 'fn rec2020_to_jmh' },
			{ file: 'crates/color/src/jmh.rs', symbol: 'pub fn to_white' },
			{ file: 'crates/color/src/params.rs', symbol: 'pub per_channel' }
		],
		related: ['tone-curve', 'contrast', 'match-camera']
	},
	{
		id: 'match-camera',
		term: 'Match the camera',
		short: "The photo's look set to the camera's own rendering — the JPEG inside the RAW — with the editor's own controls.",
		body: [
			"The camera develops every RAW into a JPEG of its own and keeps it in the file. Match the camera renders the photo on the server with its look at the defaults, compares it pixel for pixel with that JPEG (both made small, so noise and a pixel of misregistration don't count; the JPEG read in the colour space it was written in), and sets three controls so the two agree. White balance stays as shot: that is the camera's own.",
			"First where the curves act: spots of the tone pad are tried (X along the bottom, then Y above the best X), and each is judged only after its tone curve and colour are fitted on it. The tone curve: for each level of the render's luminance, the camera's median at the same pixels, made non-decreasing; the curve's points go where the photo has tones. The colour, in OKLab: the camera's a and b as Tonalité's scaled, which is Saturation, plus a shift that depends on lightness, which is the three colour grading wheels. That is linear in its seven unknowns and solved directly.",
			"Then colour by colour: for each of the mixer's eight bands, the hue the camera turned its colours by, the factor their chroma took and the lightness it added, measured and set on the mixer's bands on the scene (twice, as the bands act before the tones). Then Vibrance and Out-of-gamut colour, each kept only where it brings the two closer, and the curve again on the colour as fitted. Primaries are left to you: the bands already carry what the camera did colour by colour.",
			"What it can't reach: the camera's local processing (Active D-Lighting, DRO) and its own sharpening and noise reduction, which are Detail's to set."
		],
		formulas: [
			{ tex: '\\begin{pmatrix} a_c \\\\ b_c \\end{pmatrix} \\approx k \\begin{pmatrix} a_r \\\\ b_r \\end{pmatrix} + \\sum_{i \\in \\{s,m,h\\}} w_i(L_r)\\, \\mathbf{g}_i', says: 'c the camera, r the render, in OKLab; k = 1 + Saturation/100; gᵢ the shadows, midtones and highlights wheels, wᵢ their weights (Colour grading). Least squares over the pixels not clipped.' },
			{ tex: 'T(x) = \\operatorname{median}\\{\\, Y_c \\mid Y_r \\approx x \\,\\}', says: 'The tone curve: the camera’s luminance Y_c where the render’s is x (both sRGB-encoded), made non-decreasing by pooling adjacent violators.' }
		],
		code: [
			{ file: 'web/src/lib/editor/match-camera.ts', symbol: 'matchCamera' },
			{ file: 'crates/worker/src/camera.rs', symbol: 'camera_jpeg' }
		],
		related: ['colour-grading', 'tone-curve', 'hue-chroma-luminance', 'tone-rendering', 'mixer', 'vibrance', 'gamut-mapping']
	},
	{
		id: 'colour-grading',
		term: 'Colour grading',
		short: 'A colour pushed into the shadows, midtones and highlights, each with its own wheel.',
		body: [
			'Each wheel adds a fixed shift in OKLab — toward its hue, by its strength — and a lightness change, weighted by how much a pixel belongs to its range. The three ranges always add up to one; Balance moves where shadows end and highlights begin, Blending how much they overlap. The global wheel weighs the same everywhere.'
		],
		formulas: [
			{ tex: 'w_s = \\operatorname{clamp}\\!\\left(1 - \\tfrac{L}{m}\\right)^{q}, \\quad w_h = \\operatorname{clamp}\\!\\left(\\tfrac{L - m}{1 - m}\\right)^{q}, \\quad w_m = 1 - w_s - w_h', says: 'L is OKLab lightness; m = 0.5 − 0.25·Balance/100 the crossover; q = 2·0.25^(Blending/100) the exponent, narrow at 0, wide at 100.' },
			{ tex: '(\\Delta a, \\Delta b) = c\\,(\\cos\\theta, \\sin\\theta), \\quad c = 0.06\\,\\frac{\\text{Saturation}}{100}, \\quad \\Delta L = 0.15\\,\\frac{\\text{Luminance}}{100}', says: 'One wheel’s shift at its hue θ; lightness is applied first, so a darkened shadow is tinted as the tone it has become.' }
		],
		code: [
			{ file: 'shaders/develop/grading.wgsl', symbol: 'fn color_grade' },
			{ file: 'crates/color/src/params.rs', symbol: 'GRADE_CHROMA' }
		],
		related: ['hue-chroma-luminance', 'mixer']
	},
	{
		id: 'channel-swap',
		term: 'Channels',
		short: 'Each channel of the photo (red, green, blue, alpha) fed by another one, or by nothing.',
		body: [
			'A picture is three layers of light, red, green and blue, and a fourth, alpha, for how opaque it is. Here each column is a channel and its block says where its values come from: red and blue in each other’s place turn a blue sky orange, and a block turned off leaves its channel empty. A photo is opaque, so alpha’s own block is full everywhere: in a colour’s column it fills that colour, and a colour in alpha’s column makes the photo as opaque as that colour is bright.',
			'On a RAW the swap can be made on the photosites: on what the camera’s own red, green and blue filters let through, white-balanced and exposed, before the light and colour tools. Those filters overlap, so the colours come out unlike a swap of the finished picture, and every later tool works on the result. A JPEG, HEIC or TIFF has only its finished picture left.',
			'Where alpha lets the photo through, the background shows: a colour, or with no fill nothing. An exported PNG or TIFF keeps that transparency; a JPEG can’t hold any and is black there.'
		],
		formulas: [
			{ tex: 'c_{\\text{out}} = S\\, c_{\\text{in}}', says: 'On the finished picture: S has one 1 in each row, at the channel feeding it, or none when that block is off; c is the pixel in linear sRGB.' },
			{ tex: 'I\' = M\\, S\\, M^{-1} I', says: 'On the photosites: M is the matrix from the camera’s colour to the working space under the photo’s white balance, so S acts on the camera’s own red, green and blue.' },
			{ tex: 'e = (1 - \\alpha)\\, b + \\alpha\\, \\operatorname{enc}(c)', says: 'Over the background b: α is the encoded value of the channel feeding alpha, and the mix is made of encoded values, as viewers of transparent files do.' }
		],
		code: [
			{ file: 'crates/color/src/channels.rs', symbol: 'fn site_uniform' },
			{ file: 'shaders/client/channels.wgsl', symbol: 'fn main' },
			{ file: 'shaders/develop/channels.wgsl', symbol: 'fn site_channels' }
		],
		related: ['primaries', 'mixer', 'colour-space']
	},
	{
		id: 'lut',
		term: 'LUT',
		short: 'A look from a 3D lookup table (.cube): every colour mapped to another by a table built in a grading tool.',
		body: [
			'A 3D LUT samples a colour transformation on a cube of colours (often 33 or 65 per side) in one particular space and encoding — the one it was built in, which the file doesn’t say, so the edit does. The photo is taken into that space, colours outside its gamut held to its edge as the grading tool would, through the table, and back. Between the table’s points the colour is interpolated tetrahedrally, which keeps greys grey.'
		],
		formulas: [
			{ tex: 'v = (1 - f_x)\\,c_{000} + (f_x - f_y)\\,c_{100} + (f_y - f_z)\\,c_{110} + f_z\\,c_{111}', says: 'Tetrahedral interpolation in a cube cell, for the case f_x ≥ f_y ≥ f_z of the fractional position (the other five orderings are the same with the axes permuted); c are the table’s entries at the cell’s corners.' },
			{ tex: 'out = (1 - a)\\, in + a\\, \\text{LUT}(in)', says: 'The amount a mixes in the LUT’s own encoding, as a grading tool’s opacity does.' }
		],
		code: [
			{ file: 'crates/color/src/lut.rs', symbol: 'tetrahedral' },
			{ file: 'shaders/client/look.wgsl', symbol: 'LUT' }
		],
		sources: [
			{ title: 'Adobe, “Cube LUT Specification”, version 1.0, 2013' },
			{ title: 'J. M. Kasson, S. I. Nin, W. Plouffe, J. L. Hafner, “Performing color space conversions with three-dimensional linear interpolation”, J. Electronic Imaging 4(3), 1995' }
		],
		related: ['colour-space']
	},
	{
		id: 'colour-space',
		term: 'Colour space (sRGB and Display P3)',
		short: 'The set of colours the photo is shown and exported in: sRGB, the web’s, or Display P3, a wider one.',
		body: [
			'The editor works in linear Rec.2020, a space wider than any screen, so nothing is lost between the stages. At the end the photo is taken into the output space’s primaries; colours outside them are first compressed toward the gamut’s edge (the ACES reference gamut compression) rather than clipped channel by channel, then each channel meets the display’s ceiling. sRGB is what the web and most screens assume; Display P3 reaches further into reds and greens, as recent phones and Macs show. The choice decides the export as well as the screen.'
		],
		formulas: [
			{ tex: 'I_{\\text{out}} = \\operatorname{enc}\\!\\left(M_{2020 \\to \\text{out}}\\, I\\right)', says: 'M is the fixed matrix from Rec.2020 to sRGB or Display P3 primaries (both with a D65 white), enc the sRGB transfer curve, which both spaces use; the gamut compression has already acted, before the tone map.' }
		],
		code: [
			{ file: 'crates/color/src/mat.rs', symbol: 'REC2020_TO_SRGB' },
			{ file: 'crates/color/src/mat.rs', symbol: 'REC2020_TO_P3' },
			{ file: 'shaders/develop/gamut.wgsl', symbol: 'fn gamut_compress' }
		],
		sources: [
			{ title: 'IEC 61966-2-1 (sRGB)' },
			{ title: 'Academy Software Foundation, ACES Reference Gamut Compression (aces-core)' }
		],
		related: ['white-balance', 'lut']
	},

	// ---------------------------------------------------------------- black and white, film
	{
		id: 'black-and-white',
		term: 'Black and white',
		short: 'Each colour turned to the grey a black-and-white film would record from it, through a filter.',
		body: [
			'Three numbers can’t say which light spectrum a colour came from, so the editor picks the smoothest reflectance that gives exactly that colour under daylight (Jakob and Hanika’s family of spectra). The film then sees that spectrum lit by the scene’s light, through the chosen filter and its own spectral sensitivity: one exposure per colour, tabulated over the colour cube.'
		],
		formulas: [
			{ tex: 'E = \\frac{\\sum_{\\lambda} R(\\lambda)\\, L(\\lambda)\\, F(\\lambda)\\, S(\\lambda)}{\\sum_{\\lambda} L(\\lambda)\\, F(\\lambda)\\, S(\\lambda)}', says: 'The film’s exposure E from a colour: its reflectance R, the light L, the filter’s transmission F and the film’s spectral sensitivity S, summed every 10 nm from 380 to 730 nm; a white surface gives 1.' },
			{ tex: 'R(\\lambda) = \\tfrac12 + \\frac{x}{2\\sqrt{1 + x^2}}, \\qquad x = c_0 t^2 + c_1 t + c_2', says: 'The reflectance chosen for a colour: a sigmoid of a quadratic in normalised wavelength t, its coefficients solved so its colour under D65 is the target’s.' }
		],
		code: [
			{ file: 'crates/color/src/spectral.rs', symbol: 'pub fn mono_lut' },
			{ file: 'shaders/develop/mono.wgsl', symbol: 'mono' }
		],
		sources: [{ title: 'W. Jakob, J. Hanika, “A Low-Dimensional Function Space for Efficient Spectral Upsampling”, Computer Graphics Forum 38(2), 2019' }],
		related: ['spectral-sensitivity', 'characteristic-curve']
	},
	{
		id: 'spectral-sensitivity',
		term: 'Spectral sensitivity (orthochromatic, panchromatic)',
		short: 'How strongly a film responds to each wavelength; orthochromatic film is blind to red, panchromatic sees all.',
		body: [
			'A panchromatic film responds across the visible spectrum, so a red and a green of equal brightness come out about equally grey. An orthochromatic film does not respond to red light: reds come out dark, skies light. The film type chooses S(λ) in the Black and white formula; a coloured filter in front multiplies it by the filter’s transmission.'
		],
		code: [{ file: 'crates/color/src/spectral.rs', symbol: 'pub fn mono_lut' }],
		related: ['black-and-white']
	},
	{
		id: 'grain',
		term: 'Grain',
		short: 'The flicker of a film’s silver grains: each place’s exposure varied by a noise of the grain’s size.',
		body: [
			'Two octaves of value noise, clumps at the grain’s size and grains at half of it, drawn from an integer hash so the browser and the server draw the same grain. Where the grain is finer than a pixel, its strength falls as the pixel averages it (Selwyn’s law: granularity times the square root of the area seen is constant). On a RAW it grows with the tone toward the highlights, held back at the dense end by Stain; on a developed file it is strongest in the midtones. It varies the exposure without changing its average.'
		],
		formulas: [
			{ tex: 'I\' = I \\cdot 2^{\\,\\sigma n - \\frac12 \\sigma^2 \\ln 2}', says: 'n is the noise (mean 0, variance 1), σ the strength in stops; the second term keeps the mean light unchanged.' },
			{ tex: '\\sigma = a \\sqrt{\\frac{0.2 + t}{1.2}}\\,(1 - k\\,t)', says: 'For a RAW: a the amount, t the tone’s place between the black and white points (0…1), k how much the dense end is held back (stain).' }
		],
		code: [{ file: 'shaders/develop/grain.wgsl', symbol: 'fn grain_apply' }],
		sources: [{ title: 'M. Jarzynski, M. Olano, “Hash Functions for GPU Rendering”, JCGT 9(3), 2020' }],
		related: ['black-and-white', 'characteristic-curve']
	},
	{
		id: 'characteristic-curve',
		term: 'Characteristic curve',
		symbol: 'γ',
		short: 'A film’s response: its density against the log of the exposure, with a toe, a straight part and a shoulder.',
		body: [
			'A film turns exposure into density along an S: the toe, where the faintest light barely registers; the straight part, whose slope is the film’s contrast, γ; and the shoulder, where more light adds little. A stock’s curve is fitted to its data sheet’s points and applied to the film’s exposure, through middle grey with slope 1, before the tone map.'
		],
		formulas: [
			{ tex: 'x = \\log_2\\frac{E}{0.18}, \\qquad E\' = 0.18 \\cdot 2^{\\,(g(x) - g(0)) / g\'(0)}', says: 'x is the exposure in stops from grey; g the curve’s shape — a softplus toe less a softplus shoulder — normalised to pass through grey with slope 1.' },
			{ tex: 'g(x) = w_t \\operatorname{sp}\\!\\left(\\frac{x - x_t}{w_t}\\right) - a\\, w_s \\operatorname{sp}\\!\\left(\\frac{x - x_s}{w_s}\\right), \\qquad \\operatorname{sp}(z) = \\ln(1 + e^{z})', says: 'x_t, w_t: where the toe bends and how gently; x_s, w_s: the shoulder’s; a how much the shoulder flattens.' }
		],
		code: [
			{ file: 'shaders/develop/stock.wgsl', symbol: 'fn stock_print' },
			{ file: 'shaders/develop/film.wgsl', symbol: 'fn film_curve_in' }
		],
		related: ['negative', 'developer', 'interlayer-effects']
	},
	{
		id: 'negative',
		term: 'Negative inversion',
		short: 'A scanned negative turned into the scene’s light: its density above the film base, through the film’s γ.',
		body: [
			'A negative’s transmission, divided by the clear film base’s (orange mask and all), is how much light each layer held back. Undoing the film’s contrast γ gives back the scene’s exposure; white balance on something grey afterwards removes what is left of the mask’s colour.'
		],
		formulas: [{ tex: 'I = 0.0018 \\cdot \\left( \\left(\\frac{b}{t}\\right)^{1/\\gamma} - 1 \\right)', says: 't is the scan’s camera RGB, b the film base’s (picked from the rebate), γ the film’s contrast (about 0.6 for colour negative); the scale puts the inverted grey near 0.18.' }],
		units: 'γ: the film’s contrast, 0.3…1.5.',
		code: [{ file: 'shaders/develop/negative.wgsl', symbol: 'fn negative_invert' }],
		related: ['characteristic-curve', 'white-balance']
	},
	{
		id: 'interlayer-effects',
		term: 'Interlayer effects',
		short: 'How a colour film’s layers hold each other back as they develop, which makes its colours stronger.',
		body: [
			'In a colour film, each layer’s development releases inhibitors that slow its neighbours. The editor models it as a spread in log exposure away from the pixel’s mean across the three channels: more separation, more colour; a neutral, which has no spread, is untouched. Each channel then goes through the characteristic curve on its own, as each layer has its own.'
		],
		formulas: [{ tex: 'x_c\' = x_c + k\\,(x_c - \\bar x), \\qquad \\bar x = \\tfrac13 (x_R + x_G + x_B)', says: 'x_c is each channel’s exposure in stops from grey, k the interlayer amount.' }],
		code: [{ file: 'shaders/develop/film.wgsl', symbol: 'fn film_curve_in' }],
		related: ['characteristic-curve', 'halation']
	},
	{
		id: 'halation',
		term: 'Halation',
		short: 'The red glow around bright lights on colour film: light reflected back through the film’s base.',
		body: [
			'Light that passes through the emulsion reflects off the back of the film base and exposes the red-sensitive bottom layer again (and the green a little), around the bright thing. The red layer’s exposure is blurred over the base’s reflection and added back; a flat field is left as it was, so what remains is the glow beside bright things.'
		],
		formulas: [{ tex: 'I\' = \\frac{I + s\\,(1,\\;0.15,\\;0)\\,H}{1 + s\\,(1,\\;0.15,\\;0)}', says: 'H is the red exposure blurred around the pixel, s the halation amount; red takes it in full, green 15 %, blue none; the division keeps a uniform field unchanged.' }],
		units: '0 to 100: 100 is a film with no anti-halation backing.',
		code: [{ file: 'shaders/develop/film.wgsl', symbol: 'fn film_halation' }],
		related: ['interlayer-effects']
	},
	{
		id: 'developer',
		term: 'Developer (adjacency, acutance)',
		short: 'What the developer does to a black-and-white film: edges sharpened, shadows pushed, highlights held back.',
		body: [
			'Adjacency: developer exhausted by a dense area develops its edge less, and fresh developer beside a thin one develops more, so edges gain contrast — a high-acutance developer’s crisp look. Development past normal raises the shadows’ density (a push); a compensating developer holds back the bright midtones.'
		],
		formulas: [
			{ tex: 'x \\leftarrow x + a\\,(x - x_{\\text{local}})', says: 'Adjacency: x is the exposure in stops from grey, x_local the exposure around it, a the developer’s adjacency.' },
			{ tex: 'x \\leftarrow x + (d - 1)\\operatorname{sp}(x + 2.5) - c \\operatorname{sp}(x - 1.5), \\qquad \\operatorname{sp}(z) = \\ln(1 + e^z)', says: 'd is the development (1 normal), c the compensation; they tell from 2½ stops under grey and from 1½ over.' }
		],
		code: [{ file: 'shaders/develop/developer.wgsl', symbol: 'fn developer_apply' }],
		related: ['characteristic-curve', 'grain']
	},
	{
		id: 'alternative-processes',
		term: 'Alternative processes (cyanotype, tintype)',
		short: 'Black and white printed as a cyanotype’s Prussian blue, or made as a tintype’s silver on black.',
		body: [
			'A cyanotype’s tones are Prussian blue by density on its paper: each tone is the density that gives its luminance, and that density absorbs each channel by the pigment’s own spectrum. A tintype’s are silver over its black japanned plate, mixed by tone.'
		],
		formulas: [
			{ tex: 'D = -\\frac{\\log_{10}(Y_t / Y_p)}{\\alpha}, \\qquad I\' = P \\odot 10^{-D\\,\\kappa}', says: 'Cyanotype: Y_t the tone wanted (between the darkest and the paper’s luminance), Y_p the paper’s, α the luminance absorbance per unit density, κ the pigment’s absorbance per channel, P the paper’s colour.' },
			{ tex: 'I\' = (1 - Y)\\,K + Y\\,S', says: 'Tintype: K the black japan, S the silver, Y the tone.' }
		],
		code: [{ file: 'shaders/develop/process.wgsl', symbol: 'fn process_tones' }],
		related: ['black-and-white']
	},

	// ---------------------------------------------------------------- detail, lens, geometry
	{
		id: 'sharpening',
		term: 'Sharpening',
		short: 'Detail the lens and sensor blurred, restored by deconvolution — judged in the loupe at full size.',
		body: [
			'Sharpening estimates the photo before a small Gaussian blur (its radius set by the slider) and moves toward it by Richardson–Lucy deconvolution: each step compares the estimate, blurred, with the photo, and corrects by the ratio. It runs at full resolution on the server, on luminance, which is why the screen-sized photo can’t show it and the loupe does.'
		],
		formulas: [{ tex: '\\hat u_{k+1} = \\hat u_k \\cdot \\left( \\frac{d}{\\hat u_k \\otimes P} \\otimes P \\right)', says: 'û_k is the estimate after k steps, d the photo, P the Gaussian blur (symmetric, so it is its own mirror), ⊗ convolution.' }],
		units: 'Amount 0…100; radius in pixels, 0.5…2.',
		code: [{ file: 'shaders/detail/rl_update.wgsl', symbol: 'estimate' }],
		sources: [
			{ title: 'W. H. Richardson, “Bayesian-Based Iterative Method of Image Restoration”, JOSA 62(1), 1972' },
			{ title: 'L. B. Lucy, “An iterative technique for the rectification of observed distributions”, AJ 79, 1974' }
		],
		related: ['noise-reduction', 'texture']
	},
	{
		id: 'noise-reduction',
		term: 'Noise reduction',
		short: 'Sensor noise smoothed band by band, luminance and colour apart, more where the photo is noisier.',
		body: [
			'The photo is taken into opponent channels — luminance and two colour differences — through a variance-stabilising transform, so photon noise is the same size in the shadows as in the highlights. It is split into detail bands by an à-trous wavelet; in each band, differences smaller than the noise’s level are taken out (soft thresholding), larger ones kept. Noise reduction sets the luminance threshold, colour noise reduction the colour one.'
		],
		formulas: [
			{ tex: 'y = 2\\sqrt{\\frac{Y}{a} + \\frac38 + \\frac{b}{a^2}}', says: 'The generalised Anscombe transform for this photo’s measured noise, variance σ² = a·Y + b, Y here the mean of R, G and B: unit-variance noise at every level. The colour differences (R − G, B − G) are scaled by the same derivative.' },
			{ tex: 'd\' = \\operatorname{sign}(d)\\,\\max(|d| - \\tau,\\,0)', says: 'Soft thresholding of a band’s detail d at τ, the slider’s threshold times that band’s noise level.' }
		],
		code: [
			{ file: 'shaders/detail/shrink.wgsl', symbol: 'soft-thresholded' },
			{ file: 'shaders/detail/to_opponent.wgsl', symbol: 'Anscombe' }
		],
		sources: [{ title: 'F. Murtagh, J.-L. Starck, A. Bijaoui, “Image restoration with noise suppression using a multiresolution support”, A&AS 112, 1995' }],
		related: ['sharpening']
	},
	{
		id: 'lens-distortion',
		term: 'Distortion',
		short: 'Straight lines the lens bowed (barrel or pincushion), made straight again from the lens’s profile.',
		body: [
			'Every source of a lens correction — DNG opcodes, a camera maker’s tables, the lensfun database — becomes one radial model: for each radius from the optical centre in the corrected photo, the radius in the recorded one it reads from. Below 1 pulls the corners in, correcting barrel distortion.'
		],
		formulas: [{ tex: 'r_{\\text{src}} = r \\cdot D(r)', says: 'r is the radius in the corrected photo, 1 at the half-diagonal; D the lens’s distortion ratio, a monotone cubic through its table.' }],
		units: '0…100 % of the profile’s correction.',
		code: [
			{ file: 'crates/color/src/lens.rs', symbol: 'pub fn effective' },
			{ file: 'shaders/client/lens.wgsl', symbol: 'distortion' }
		],
		related: ['chromatic-aberration', 'vignetting']
	},
	{
		id: 'chromatic-aberration',
		term: 'Chromatic aberration',
		short: 'Coloured fringes toward the corners, where red and blue land at a slightly different size than green.',
		body: ['Lateral chromatic aberration: the lens magnifies each colour a little differently. Red and blue are read from the radius that matches green’s, from the lens’s profile.'],
		formulas: [{ tex: 'r_{R} = r_{G} \\cdot A_R(r), \\qquad r_{B} = r_{G} \\cdot A_B(r)', says: 'A_R, A_B: the red and blue channels’ radius ratios to green’s at the same corrected radius.' }],
		code: [{ file: 'crates/color/src/lens.rs', symbol: 'lateral CA' }],
		related: ['lens-distortion']
	},
	{
		id: 'vignetting',
		term: 'Vignetting',
		short: 'The darkening toward the corners that the lens causes, evened out by the lens’s profile.',
		body: ['Vignetting happens on the sensor, so its correction is a gain at the radius a pixel is read from: 1 at the centre, above 1 toward the corners.'],
		formulas: [{ tex: 'I\' = I \\cdot V(r_{\\text{src}})', says: 'V is the gain that flattens the falloff, from the lens’s profile.' }],
		code: [{ file: 'crates/color/src/lens.rs', symbol: 'vignetting' }],
		related: ['lens-distortion']
	},
	{
		id: 'crop',
		term: 'Crop and straighten',
		short: 'What part of the photo is kept, and at what angle; one projective map with keystone and turns.',
		body: [
			'Crop, straighten, keystone and quarter turns are one projective map from the output back to the photo, shared by every renderer. Straighten turns the picture up to ±45°; the crop is then a rectangle inside what the turned picture covers.'
		],
		units: 'Angle ±45°.',
		code: [{ file: 'crates/color/src/geometry.rs', symbol: 'MAX_ANGLE_DEG' }],
		related: ['keystone']
	},
	{
		id: 'keystone',
		term: 'Keystone (Vertical, Horizontal)',
		short: 'Converging verticals or horizontals made parallel, as a tilted camera would have seen them level.',
		body: [
			'Pointing the camera up makes a building’s sides converge. Keystone renders the photo as a camera tilted the other way would have seen it: a virtual tilt of up to 30° about each axis, with a virtual lens about 35 mm on full frame; Aspect corrects the stretch a different lens would have given.'
		],
		formulas: [{ tex: '\\theta = 30^\\circ \\cdot \\frac{\\text{Vertical}}{100}, \\qquad f = 0.8 \\text{ picture diagonals}, \\qquad \\text{aspect} = 2^{\\pm 0.5}', says: 'The tilt θ at the slider’s value, the virtual focal length f, and the output’s height scaled by up to 2^0.5 by Aspect at ±100.' }],
		code: [
			{ file: 'crates/color/src/geometry.rs', symbol: 'MAX_TILT_DEG' },
			{ file: 'crates/color/src/geometry.rs', symbol: 'FOCAL_DIAGONALS' }
		],
		related: ['crop']
	},
	{
		id: 'retouch',
		term: 'Retouch (heal, clone, red eye)',
		short: 'A spot replaced: by a patch from nearby blended into its surroundings (heal), copied as it is (clone), or red eye removed.',
		body: [
			'Heal is gradient-domain cloning: it keeps the source’s texture and meets the target’s surroundings at the edge. On a disc the correction is the Poisson integral of the edge mismatch, exact in one pass, taken in log light so a differently lit source is corrected by a ratio. The source is chosen automatically among places two to four radii away, by how alike their surroundings are.'
		],
		formulas: [{ tex: 'u(p) = s(p) + \\frac{1}{2\\pi}\\oint \\frac{1 - |p|^2}{|p - q|^2}\\,\\big(t(q) - s(q)\\big)\\,d\\theta_q', says: 'On the unit disc: u the healed patch, s the source, t the target, the integral the harmonic function that takes the edge mismatch inside (in log light).' }],
		code: [
			{ file: 'shaders/client/retouch.wgsl', symbol: 'Poisson' },
			{ file: 'web/src/lib/editor/retouch.ts', symbol: 'chooseSource' }
		],
		sources: [{ title: 'P. Pérez, M. Gangnet, A. Blake, “Poisson Image Editing”, SIGGRAPH 2003' }],
		related: ['masks']
	},
	{
		id: 'masks',
		term: 'Masks',
		short: 'Adjustments for part of the photo: a brush, a gradient, a colour range or a mask the models made.',
		body: [
			'Each mask weights its layer at every pixel, 0 to 1, and the layers add up on top of the global edit: white balance and exposure, the tone map’s settings, colour, the layer’s own curve, contrast and saturation, each blended toward the layer’s by its weight. No masks is exactly the global edit.',
			'Where the server has the add-on segment-sam21, each person in the photo has a mask of their own: Person 1, Person 2…, the largest first. Each is found by their face, or as part of the subject where the face isn’t in view, and where two people overlap each pixel goes to the one the model is surer of.'
		],
		formulas: [{ tex: 'p_{\\text{pixel}} = p_{\\text{global}} + \\sum_i m_i(x)\\,\\Delta p_i', says: 'For each setting p, the layers’ changes Δp_i weighted by their masks m_i at the pixel x.' }],
		code: [{ file: 'shaders/develop/masks.wgsl', symbol: 'Mask layers' }],
		related: ['retouch', 'depth-effects', 'mask-models']
	},
	{
		id: 'mask-models',
		term: 'Which model made a mask',
		short: 'Each ML-assisted mask names the model that made it; which one runs depends on the room on the server’s GPU.',
		body: [
			'The subject: BiRefNet HR-matting at 2048 × 2048 where it is installed and the GPU has about 7 GB free; otherwise BiRefNet lite at 1024 × 1024, in full precision. When the GPU hasn’t room even for that, the server’s processor makes the same mask at the same size, more slowly: never a smaller model. Refine edges then redraws BiRefNet lite’s edge with ViTMatte, which reads the photo in a band around it (hair, fur, soft outlines); BiRefNet HR-matting draws that edge itself, so its masks aren’t refined.',
			'Depth: Depth Anything 3 Metric-Large where it is installed and fits, else Depth Anything V2 Small. Skin, hair and clothes: MediaPipe multi-class segmentation. Faces: YuNet. Each person (Person 1, Person 2…): SAM 2.1, prompted with a point on the face and a box around the person in the subject mask. The models leave the GPU two minutes after the last request, and give most of its memory back three seconds after each.'
		],
		code: [
			{ file: 'crates/ml/src/lib.rs', symbol: 'pub fn subject' },
			{ file: 'crates/worker/src/ml.rs', symbol: 'fn credit' }
		],
		related: ['masks', 'depth-effects']
	},
	{
		id: 'depth-effects',
		term: 'Depth effects (lens blur, haze)',
		short: 'Blur and haze that grow with distance, from a depth map the model makes of the photo.',
		body: [
			'A depth model estimates each pixel’s distance; the map is refined to the photo’s own edges so a blur follows hair. Lens blur gathers a disc whose size grows with distance from the focus, up to 2.5 % of the long edge; haze adds air by distance, the farthest point keeping 5 % of its own light at full strength.'
		],
		formulas: [{ tex: 'I = J\\,e^{-\\beta d} + A\\,(1 - e^{-\\beta d}), \\qquad \\beta d_{\\max} = 3 \\cdot \\frac{\\text{Haze}}{100}', says: 'Haze: J the scene, A the air, d the depth; at +100 the optical depth reaches 3 at the farthest point (e^−3 ≈ 5 %).' }],
		code: [
			{ file: 'crates/color/src/depth.rs', symbol: 'MAX_BLUR' },
			{ file: 'crates/color/src/depth.rs', symbol: 'MAX_HAZE' }
		],
		related: ['dehaze', 'masks']
	},

	// ---------------------------------------------------------------- video
	{
		id: 'take',
		term: 'Take',
		short: 'What the phone’s camera recorded and sent here: the sensor’s own mosaic, with its sound and motion.',
		body: [
			'A take is a folder the phone sends to the server’s videos folder, filed by day. It holds the mosaic: every frame as the sensor recorded it, before any colour is made, as a RAW photo holds a single frame. Beside it are the sound, each frame’s time and, where the phone recorded them, its motion and depth.',
			'A take can’t be watched as it is: Develop makes it into a film, which is then a clip like any other. The mosaic’s file ends in .mosaic, so a photo library that scans the folder leaves it alone, and a develop never changes it.'
		],
		code: [{ file: 'crates/capture/src/take.rs', symbol: 'pub struct Take' }],
		related: ['develop-take', 'footage-in-immich', 'steadying']
	},
	{
		id: 'develop-take',
		term: 'Develop (a take)',
		short: 'A take’s mosaic made into an HDR film, as a RAW photo is developed: at full size or at half.',
		body: [
			'Developing makes the colours from the sensor’s mosaic, frame by frame, on the server’s GPU, the way the photo editor develops a RAW. The result is a 10-bit HDR film (HLG) written beside the take, with its sound.',
			'Full size works out every point of the sensor, as a photo’s RAW is. Half size takes each square of four points as one pixel: quicker, and half as wide. Develop again makes the film anew; the mosaic stays as it was.',
			'The film is then a clip like any other, to grade, cut and render. Where phone videos go to Immich, the film is filed there instead.'
		],
		code: [{ file: 'crates/capture/src/develop.rs', symbol: 'pub struct Developer' }],
		related: ['take', 'hlg', 'footage-in-immich']
	},
	{
		id: 'hlg',
		term: 'HDR (HLG)',
		short: 'A film for HDR screens: highlights up to about five times as bright as white, in 10 bits.',
		body: [
			'Hybrid log-gamma (HLG) is how the films Tonalité develops and renders carry their light. White, a sheet of paper in the scene, is shown at 203 cd/m²; highlights above it reach 1000 cd/m², about five times as bright. The colours are Rec.2020’s, wider than a photo’s sRGB.',
			'An HDR screen shows the highlights as bright as they were graded. An ordinary screen still shows the film, with the highlights brought down to fit. Ten bits a channel keep a sky smooth where eight would show steps.'
		],
		code: [
			{ file: 'crates/video/src/transfer.rs', symbol: 'pub fn hlg_oetf' },
			{ file: 'crates/video/src/transfer.rs', symbol: 'HLG_HEADROOM' }
		],
		sources: [{ title: 'ITU-R BT.2100, Image parameter values for high dynamic range television' }],
		related: ['develop-take', 'colour-space']
	},
	{
		id: 'storyline',
		term: 'Storyline',
		short: 'A timeline’s main row: its clips one after another, each cut by its own in and out.',
		body: [
			'The storyline is the movie itself: clips and pictures in order, each playing from its in to its out. Each clip keeps its own edit (its angle, sound and grade), and an item may carry a grade of its own.',
			'Overlays lie on lanes above it, and separated sounds play beside it. The movie lasts as long as the storyline, or as whatever goes on past its end.'
		],
		code: [
			{ file: 'crates/video/src/timeline.rs', symbol: 'pub struct Timeline' },
			{ file: 'crates/video/src/timeline.rs', symbol: 'pub items: Vec<Item>' }
		],
		related: ['lanes', 'separated-sound']
	},
	{
		id: 'lanes',
		term: 'Lanes (overlays)',
		short: 'Rows above the storyline where videos, pictures and titles lie over it; a higher lane is drawn on top.',
		body: [
			'An overlay is a video, a picture or a title laid over the storyline at a time of its own, which it keeps when the storyline’s clips move. Each sits on a lane: lane 0 just above the storyline, a higher lane drawn over a lower one. A lane below 0 lies under the storyline.',
			'Two overlays never overlap on one lane. Each has its place, size and opacity, and a video keeps its clip’s own edit. They are laid on the phone; the server draws them in the export.'
		],
		code: [
			{ file: 'crates/video/src/overlay.rs', symbol: 'pub struct Overlay' },
			{ file: 'crates/video/src/overlay.rs', symbol: 'pub lane: i32' }
		],
		related: ['storyline', 'separated-sound']
	},
	{
		id: 'separated-sound',
		term: 'Separated sound',
		short: 'A clip’s sound taken off its picture and laid on the timeline by itself, on a second track.',
		body: [
			'On the phone, a clip’s sound can be separated from its picture. The picture then plays silent in the storyline, and the sound lies on its own track, starting where it was laid. Sounds may overlap, and any clip’s sound can be laid this way, not only one the storyline holds.',
			'Each sound plays at its clip’s own level and mute, to its end, even past the storyline’s. The export mixes every sound in; the preview on the timeline page plays only the pictures and their own sound.'
		],
		code: [
			{ file: 'crates/video/src/timeline.rs', symbol: 'pub fn sound_args' },
			{ file: 'crates/video/src/timeline.rs', symbol: 'pub sound_apart: bool' }
		],
		related: ['storyline', 'lanes']
	},
	{
		id: 'steadying',
		term: 'Steadying',
		short: 'Shake taken out of a film: each frame moved onto a smooth path, the picture enlarged to hide the edges.',
		body: [
			'Steady measures how the camera moved. A take from the phone carries the phone’s motion, so each frame is turned back from where the camera looked to where a smooth path looks, roll and tilt included. Any other film is measured from the picture: how far each frame moved from the one before.',
			'Each frame is then moved onto the smooth path. That leaves empty edges, so the picture is enlarged to cover them. Most enlargement is the most it may be: less keeps more of the picture and follows the camera more closely; more holds it stiller. A hand held still but jittery is held still either way.'
		],
		units: 'Most enlargement: 2 to 20 % of the picture, 10 % to start.',
		code: [
			{ file: 'crates/video/src/steady.rs', symbol: 'pub fn fit' },
			{ file: 'crates/video/src/steady.rs', symbol: 'pub fn from_shifts' }
		],
		related: ['take']
	},
	{
		id: 'footage-in-immich',
		term: 'Footage in Immich',
		short: 'Phone videos, and the films developed from takes, filed in your own Immich library; the takes stay here.',
		body: [
			'Where the server’s administrator turns it on, a video brought in from a phone’s Photos or Files, and each film developed from a take, go into the person’s own Immich library, filed as Immich files everything sent to it. Tonalité still opens, steadies and cuts them there.',
			'A take’s mosaic and its other files stay in the server’s videos folder. Off, the films are filed in the videos folder too.'
		],
		code: [{ file: 'crates/api/src/immich_footage.rs', symbol: 'pub async fn send(' }],
		related: ['take', 'develop-take']
	},
	{
		id: 'storage-scheme',
		term: 'Where files go',
		short: 'For each kind sent here, its folder on this server and the folders made in it from the day.',
		body: [
			'Photos, a camera’s clips, the phone’s takes and the phone’s films and pictures each have a folder, one of this server’s that takes that kind, and a scheme: the folders made under it from the day the file was taken, such as 2026/12.December/2026-12-26, then the file under its own name. A take keeps its own folder under the day’s.',
			'A scheme is written as a storage template, as Immich writes its own: {{y}} the year, {{MM}} the month’s number, {{MMMM}} its name in the language chosen, {{dd}} the day, then {{filename}}. All in one folder is {{filename}} alone.',
			'A change applies to what arrives next. Nothing already filed moves, and a take begun before goes on filling its folder. A folder Immich files itself, and what is sent to Immich, keep Immich’s own scheme.',
			'The server’s administrator sets these; everyone else, and every paired phone, can see them. The phone shows where each kind will land before it sends.'
		],
		code: [
			{ file: 'crates/api/src/storage.rs', symbol: 'pub(crate) fn scheme(' },
			{ file: 'crates/template/src/lib.rs', symbol: 'pub fn render_dir(' }
		],
		related: ['take', 'footage-in-immich']
	}
];

export const entry = (id: string): Entry | undefined => ENTRIES.find((e) => e.id === id);
