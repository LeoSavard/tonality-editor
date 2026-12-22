// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The credits (the page /credits, `GET /api/credits`): every project Tonalité relies on, written to
// src/lib/credits/credits.json. Two tiers: the main projects, each with a sentence on what it does here (below,
// checked against NOTICE, the models the worker lists and the add-ons' recipes), then every library, generated:
// the Rust crates from `cargo metadata` (the crates `tonality`, `tonality-color-wasm` and `tonality-ml` compile in,
// each marked with the modules or add-ons that bring it), and the npm packages from package-lock.json. Committed,
// like the glossary's MathML; `npm run check` writes it again, and `npm test` and the api's tests fail when it
// misses a dependency.
//
//   npm run credits                     (re)write it (needs cargo and node_modules: run it in ./dev/run)
//   node scripts/credits.mjs --check    exit 1 if it is stale
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const repo = join(web, '..');
export const OUT = join(web, 'src', 'lib', 'credits', 'credits.json');
/** The list's hash alone, for the start-up check, which shouldn't load the whole list. */
export const HASH_OUT = join(web, 'src', 'lib', 'credits', 'hash.ts');

/** The groups the main projects are shown in, in this order. */
export const GROUPS = ['Imaging', 'Video', 'Machine learning', 'Colour', 'Web', 'Fonts', 'Tools'];

/**
 * The main projects. `what` says what each does in Tonalité, in a sentence. `modules` names the modules (deploy/
 * options.toml) a project comes with, `addOn` the add-on (addons/) that fetches it, `tool` one used only to build or
 * test Tonalité, never shipped. `crates` and `npm` name its packages, whose version is taken from the build and which
 * must be in it; `notice` is how its line in NOTICE starts, which the tests hold to.
 */
const PROJECTS = [
	// Imaging
	{ id: 'libraw', name: 'LibRaw', group: 'Imaging', by: 'LibRaw LLC, building on dcraw by Dave Coffin', licence: 'CDDL-1.0', url: 'https://www.libraw.org/', notice: 'LibRaw',
		what: 'Reads every RAW format: the sensor data, the camera’s colour and its metadata. On the server, and compiled to WebAssembly for developing in the browser alone.' },
	{ id: 'emscripten', name: 'Emscripten', group: 'Imaging', by: 'The Emscripten authors, with musl libc and LLVM’s runtime', licence: 'MIT OR NCSA', url: 'https://emscripten.org/', notice: 'Emscripten', modules: ['browser-raw'],
		what: 'Compiles LibRaw to WebAssembly, so a browser can decode a RAW file without the server.' },
	{ id: 'vkdt', name: 'vkdt', group: 'Imaging', by: 'Johannes Hanika (hanatos)', licence: 'BSD-2-Clause', url: 'https://github.com/hanatos/vkdt', notice: 'vkdt',
		what: 'The RCD demosaic and the highlight reconstruction, seven shaders ported to WGSL.' },
	{ id: 'wgpu', name: 'wgpu and naga', group: 'Imaging', by: 'The wgpu contributors', licence: 'MIT OR Apache-2.0', url: 'https://wgpu.rs/', crates: ['wgpu', 'naga'], notice: 'wgpu and naga',
		what: 'Run the develop on the server’s GPU, on Vulkan, Metal or Direct3D 12; naga checks and translates the WGSL shaders the browser runs too.' },
	{ id: 'dng', name: 'The DNG specification', group: 'Imaging', by: 'Adobe', licence: 'Published specification', url: 'https://helpx.adobe.com/camera-raw/digital-negative.html', notice: 'The Digital Negative (DNG) Specification',
		what: 'DNG’s colour, opcodes and lens corrections, and the gain table map an iPhone’s ProRAW carries as its own tone map, implemented from the specification’s text.' },
	{ id: 'xmp-toolkit', name: 'Adobe XMP Toolkit', group: 'Imaging', by: 'Adobe, through xmp_toolkit', licence: 'BSD-3-Clause; xmp_toolkit MIT OR Apache-2.0', url: 'https://github.com/adobe/xmp-toolkit-rs', crates: ['xmp_toolkit'], notice: 'Adobe XMP Toolkit',
		what: 'Reads and writes the .xmp sidecars that hold every edit beside its photo.' },
	{ id: 'exiftool', name: 'ExifTool', group: 'Imaging', by: 'Phil Harvey', licence: 'Artistic-1.0-Perl OR GPL-1.0-or-later', url: 'https://exiftool.org/', notice: 'ExifTool', program: true,
		what: 'Reads the lens and maker notes LibRaw leaves out; run as a separate program.' },
	{ id: 'lensfun', name: 'lensfun database', group: 'Imaging', by: 'The lensfun contributors', licence: 'CC-BY-SA-3.0', url: 'https://lensfun.github.io/', notice: 'lensfun database', fetched: true,
		what: 'Lens calibrations for distortion, colour fringes and vignetting, downloaded while running for lenses whose files carry none.' },
	{ id: 'libjpeg-turbo', name: 'libjpeg-turbo', group: 'Imaging', by: 'The libjpeg-turbo Project and the Independent JPEG Group', licence: 'IJG AND BSD-3-Clause AND Zlib', url: 'https://libjpeg-turbo.org/', notice: 'libjpeg-turbo',
		what: 'Decodes the lossy DNGs LibRaw reads. This software is based in part on the work of the Independent JPEG Group.' },
	{ id: 'jpeg-encoder', name: 'jpeg-encoder', group: 'Imaging', by: 'Volker Ströbel and contributors', licence: '(MIT OR Apache-2.0) AND IJG', url: 'https://github.com/vstroebel/jpeg-encoder', crates: ['jpeg-encoder'], notice: 'jpeg-encoder',
		what: 'Writes exported JPEGs, with their colour profile.' },
	{ id: 'image-codecs', name: 'zune-jpeg, png, tiff and jxl-oxide', group: 'Imaging', by: 'Their authors and contributors', licence: 'MIT OR Apache-2.0', url: 'https://github.com/etemesi254/zune-image', crates: ['zune-jpeg', 'png', 'tiff', 'jxl-oxide'],
		what: 'Read the JPEG, PNG, TIFF and JPEG XL pictures opened beside RAW files, and write exported PNGs and TIFFs.' },
	{ id: 'exr', name: 'exrs', group: 'Imaging', by: 'Johannes Vollmer and contributors', licence: 'BSD-3-Clause', url: 'https://github.com/johannesvollmer/exrs', notice: 'exrs', tool: true,
		what: 'Writes the OpenEXR files of the HDRIs the developer tools merge; not in the server.' },
	{ id: 'libheif', name: 'libheif', group: 'Imaging', by: 'Dirk Farin', licence: 'LGPL-3.0-or-later', url: 'https://github.com/strukturag/libheif', notice: 'libheif', modules: ['heif'], program: true,
		what: 'Decodes HEIC pictures, as a separate program, only in images built with HEIC.' },
	{ id: 'qrcodegen', name: 'QR Code generator library', group: 'Imaging', by: 'Project Nayuki', licence: 'MIT', url: 'https://www.nayuki.io/page/qr-code-generator-library', crates: ['qrcodegen'], notice: 'QR Code generator library', modules: ['devices'],
		what: 'Draws the code a phone scans to pair with the server.' },
	// Video
	{ id: 'ffmpeg', name: 'FFmpeg', group: 'Video', by: 'The FFmpeg developers', licence: 'LGPL-2.1-or-later', url: 'https://ffmpeg.org/', notice: 'FFmpeg', modules: ['video'], program: true,
		what: 'Reads films’ streams, decodes their frames and encodes renders and timelines; run as separate programs, ffmpeg and ffprobe, never linked.' },
	{ id: 'av1', name: 'SVT-AV1 and dav1d', group: 'Video', by: 'The Alliance for Open Media and the SVT-AV1 contributors; VideoLAN and the dav1d authors', licence: 'BSD-3-Clause-Clear; BSD-2-Clause', url: 'https://gitlab.com/AOMediaCodec/SVT-AV1', notice: 'SVT-AV1', modules: ['video'], program: true,
		what: 'The AV1 encoder and decoder FFmpeg is built with.' },
	{ id: 'gpu-codecs', name: 'NVIDIA’s codec headers, libva and the VA-API drivers', group: 'Video', by: 'NVIDIA; Intel and the Mesa developers', licence: 'MIT', url: 'https://github.com/intel/libva', notice: 'NVIDIA', modules: ['video-formats'], program: true,
		what: 'Let FFmpeg encode HEVC on the GPU.' },
	{ id: 'rustybuzz', name: 'rustybuzz', group: 'Video', by: 'Yevhenii Reizner and the HarfBuzz authors', licence: 'MIT', url: 'https://github.com/harfbuzz/rustybuzz', crates: ['rustybuzz', 'ab_glyph_rasterizer'], modules: ['video-editor'],
		what: 'Shapes and draws the titles a timeline’s export puts on the picture.' },
	// Machine learning
	{ id: 'burn', name: 'burn and CubeCL', group: 'Machine learning', by: 'Tracel AI and the burn contributors', licence: 'MIT OR Apache-2.0', url: 'https://burn.dev/', crates: ['burn', 'cubecl'], notice: 'burn and CubeCL', modules: ['masks'],
		what: 'Run the mask models on the GPU, or on the CPU where the GPU has no room; burn-onnx turns each model into Rust.' },
	{ id: 'ash', name: 'ash', group: 'Machine learning', by: 'The ash contributors', licence: 'MIT OR Apache-2.0', url: 'https://github.com/ash-rs/ash', crates: ['ash'], notice: 'ash', modules: ['masks'],
		what: 'Asks Vulkan how much GPU memory is free before a model runs.' },
	{ id: 'birefnet', name: 'BiRefNet', group: 'Machine learning', by: 'Peng Zheng and contributors; ONNX export by onnx-community', licence: 'MIT', url: 'https://github.com/ZhengPeng7/BiRefNet', notice: 'BiRefNet —', modules: ['masks'], model: 'BiRefNet lite',
		what: 'The subject mask: the person or thing in front, apart from its background.' },
	{ id: 'multiclass', name: 'MediaPipe multi-class selfie segmentation', group: 'Machine learning', by: 'Google', licence: 'Apache-2.0', url: 'https://ai.google.dev/edge/mediapipe/solutions/vision/image_segmenter', notice: 'MediaPipe multi-class', modules: ['masks'], model: 'MediaPipe multi-class selfie segmentation',
		what: 'The hair, skin and clothes masks.' },
	{ id: 'yunet', name: 'YuNet', group: 'Machine learning', by: 'Shiqi Yu, through OpenCV Zoo', licence: 'MIT', url: 'https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet', notice: 'YuNet', modules: ['masks'], model: 'YuNet',
		what: 'Finds faces, for face masks and eye-first focus peaking.' },
	{ id: 'depth-v2', name: 'Depth Anything V2 Small', group: 'Machine learning', by: 'The Depth Anything V2 authors (Lihe Yang et al.); ONNX export by onnx-community', licence: 'Apache-2.0', url: 'https://github.com/DepthAnything/Depth-Anything-V2', notice: 'Depth Anything V2', modules: ['masks'], model: 'Depth Anything V2 Small',
		what: 'The depth mask, lens blur and haze by distance.' },
	{ id: 'depth-da3', name: 'Depth Anything 3 Metric-Large', group: 'Machine learning', by: 'The Depth Anything 3 Team, ByteDance Seed', licence: 'Apache-2.0', url: 'https://github.com/ByteDance-Seed/Depth-Anything-3', notice: 'Depth Anything 3', addOn: 'depth-da3', model: 'Depth Anything 3 Metric-Large',
		what: 'Finer depth, in metres, with its own sky mask, in place of the built-in depth.' },
	{ id: 'vitmatte', name: 'ViTMatte', group: 'Machine learning', by: 'Hust Vision Lab', licence: 'MIT (code); weights marked Apache-2.0', url: 'https://github.com/hustvl/ViTMatte', notice: 'ViTMatte', addOn: 'matte-vitmatte', model: 'ViTMatte',
		what: 'Refines the subject mask’s edge, keeping hair and soft edges.' },
	{ id: 'birefnet-hr', name: 'BiRefNet HR-matting', group: 'Machine learning', by: 'Peng Zheng and contributors', licence: 'MIT', url: 'https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting', notice: 'BiRefNet HR-matting', addOn: 'subject-hr',
		what: 'The subject mask at 2048², following hair and fur to their tips.' },
	{ id: 'birefnet-small', name: 'BiRefNet lite, from its publisher', group: 'Machine learning', by: 'Peng Zheng and contributors', licence: 'MIT', url: 'https://huggingface.co/ZhengPeng7/BiRefNet_lite', addOn: 'subject-small',
		what: 'The built-in subject model’s network at 768², for a GPU with little memory.' },
	{ id: 'sam21', name: 'SAM 2.1', group: 'Machine learning', by: 'Meta Platforms, Inc. and affiliates', licence: 'Apache-2.0', url: 'https://github.com/facebookresearch/sam2', notice: 'SAM 2.1', addOn: 'segment-sam21', model: 'SAM 2.1',
		what: 'A mask for each person, found by their face or as part of the subject.' },
	{ id: 'recipe-tools', name: 'PyTorch, ONNX Runtime, onnxscript, transformers, timm, kornia and einops', group: 'Machine learning', by: 'Their authors and contributors', licence: 'BSD-3-Clause; MIT; Apache-2.0', url: 'https://pytorch.org/', tool: true,
		what: 'Export the add-ons’ models to ONNX in their recipes; none of them is shipped.' },
	// Colour
	{ id: 'lcms', name: 'LittleCMS', group: 'Colour', by: 'Marti Maria Saguer; lcms2 by Kornel Lesiński', licence: 'MIT', url: 'https://www.littlecms.com/', crates: ['lcms2', 'lcms2-sys'], notice: 'LittleCMS', modules: ['proof'],
		what: 'Soft proofing: composes the transforms through a printer’s profile.' },
	{ id: 'icc', name: 'Compact-ICC-Profiles', group: 'Colour', by: 'Clinton Ingram', licence: 'CC0-1.0', url: 'https://github.com/saucecontrol/Compact-ICC-Profiles', notice: 'Compact-ICC-Profiles',
		what: 'The sRGB, Display P3 and Adobe RGB profiles embedded in exports.' },
	{ id: 'aces', name: 'ACES Reference Gamut Compression', group: 'Colour', by: 'Academy Software Foundation', licence: 'Apache-2.0', url: 'https://github.com/aces-aswf/aces-core', notice: 'ACES Reference Gamut Compression',
		what: 'Brings colours outside the gamut back inside it, from its formulas.' },
	{ id: 'oklab', name: 'OKLab', group: 'Colour', by: 'Björn Ottosson', licence: 'Published method', url: 'https://bottosson.github.io/posts/oklab/', notice: 'OKLab',
		what: 'The perceptual space the colour controls work in.' },
	{ id: 'colour-science', name: 'colour-science', group: 'Colour', by: 'Colour Developers; the data is the CIE’s', licence: 'BSD-3-Clause', url: 'https://www.colour-science.org/', notice: 'colour-science',
		what: 'The CIE colour-matching functions and daylight tables black and white is computed with.' },
	{ id: 'jakob-hanika', name: 'Spectral upsampling', group: 'Colour', by: 'Wenzel Jakob and Johannes Hanika (2019)', licence: 'Published method', url: 'https://rgl.epfl.ch/publications/Jakob2019Spectral', notice: 'Jakob and Hanika',
		what: 'Turns a colour into a spectrum, for black and white through a film’s or a filter’s response.' },
	// Web
	{ id: 'svelte', name: 'Svelte and SvelteKit', group: 'Web', by: 'The Svelte contributors', licence: 'MIT', url: 'https://svelte.dev/', npm: ['svelte', '@sveltejs/kit'], notice: 'Svelte and SvelteKit',
		what: 'The web app: its pages, their state and their navigation, compiled into small scripts.' },
	{ id: 'tailwind', name: 'Tailwind CSS', group: 'Web', by: 'Tailwind Labs', licence: 'MIT', url: 'https://tailwindcss.com/', npm: ['tailwindcss'], notice: 'Tailwind CSS',
		what: 'The web app’s styles, from the tokens of the style guide.' },
	{ id: 'webgpu', name: 'WebGPU', group: 'Web', by: 'The W3C GPU for the Web group', licence: 'W3C standard', url: 'https://www.w3.org/TR/webgpu/',
		what: 'Runs the same shaders in the browser, so the preview is the export.' },
	{ id: 'server', name: 'Tokio, axum, hyper and tower-http', group: 'Web', by: 'The Tokio contributors', licence: 'MIT', url: 'https://tokio.rs/', crates: ['tokio', 'axum', 'hyper', 'tower-http'],
		what: 'The server: every request, the files and the event streams.' },
	{ id: 'reqwest', name: 'reqwest and rustls', group: 'Web', by: 'Sean McArthur; the rustls contributors', licence: 'MIT OR Apache-2.0', url: 'https://github.com/seanmonstar/reqwest', crates: ['reqwest', 'rustls'],
		what: 'The server’s own requests: to the worker, to Immich and for lens calibrations.' },
	{ id: 'serde', name: 'serde', group: 'Web', by: 'David Tolnay and Erick Tryzelaar', licence: 'MIT OR Apache-2.0', url: 'https://serde.rs/', crates: ['serde', 'serde_json'],
		what: 'Every edit, setting and answer, read and written as JSON.' },
	{ id: 'immich', name: 'Immich', group: 'Web', by: 'The Immich team', licence: 'AGPL-3.0', url: 'https://immich.app/', modules: ['immich'], program: true,
		what: 'Signs people in and holds their photos; Tonalité talks to it through its API and uses none of its code.' },
	// Fonts
	{ id: 'inter', name: 'Inter', group: 'Fonts', by: 'The Inter Project Authors', licence: 'OFL-1.1', url: 'https://rsms.me/inter/', notice: 'Inter', version: '4.1', modules: ['video-editor'],
		what: 'Inter Display draws a timeline’s titles, in the export and on the page.' },
	// Tools
	{ id: 'rust', name: 'Rust', group: 'Tools', by: 'The Rust Project', licence: 'MIT OR Apache-2.0', url: 'https://www.rust-lang.org/', tool: true,
		what: 'The language of the server, the renderer and the models’ program.' },
	{ id: 'vite', name: 'Vite', group: 'Tools', by: 'VoidZero and the Vite contributors', licence: 'MIT', url: 'https://vite.dev/', npm: ['vite'], tool: true,
		what: 'Builds the web app.' },
	{ id: 'typescript', name: 'TypeScript and svelte-check', group: 'Tools', by: 'Microsoft; the Svelte contributors', licence: 'Apache-2.0; MIT', url: 'https://www.typescriptlang.org/', npm: ['typescript', 'svelte-check'], tool: true,
		what: 'Check the web app’s code before it is built.' },
	{ id: 'playwright', name: 'Playwright', group: 'Tools', by: 'Microsoft', licence: 'Apache-2.0', url: 'https://playwright.dev/', npm: ['playwright'], tool: true,
		what: 'Drives a browser through the app in the tests.' },
	{ id: 'ts-rs', name: 'ts-rs', group: 'Tools', by: 'Aleph Alpha GmbH and contributors', licence: 'MIT', url: 'https://github.com/Aleph-Alpha/ts-rs', notice: 'ts-rs', tool: true,
		what: 'Writes the web app’s TypeScript for the edit from the Rust types.' },
	{ id: 'temml', name: 'Temml', group: 'Tools', by: 'Ron Kok and contributors', licence: 'MIT', url: 'https://temml.org/', npm: ['temml'], notice: 'Temml', tool: true,
		what: 'Turns the glossary’s formulas into MathML when the web app is built.' },
	{ id: 'cargo-deny', name: 'cargo-deny and cargo-about', group: 'Tools', by: 'Embark Studios', licence: 'MIT OR Apache-2.0', url: 'https://github.com/EmbarkStudios/cargo-deny', tool: true,
		what: 'Check every crate’s licence, and write their notices for each release.' }
];

/** The modules a project or crate can come with, by id, with their names (deploy/options.toml). */
function moduleTitles() {
	const titles = {};
	let id = null;
	for (const line of readFileSync(join(repo, 'deploy', 'options.toml'), 'utf8').split('\n')) {
		const m = line.match(/^(id|title) = "(.*)"$/);
		if (m?.[1] === 'id') id = m[2];
		else if (m?.[1] === 'title' && id) titles[id] = m[2];
	}
	titles['embed-web'] = 'The single-file program';
	return titles;
}

/** The features of `crates/tonality` that are modules: its `full`. */
function tonalityModules() {
	const toml = readFileSync(join(repo, 'crates', 'tonality', 'Cargo.toml'), 'utf8');
	return JSON.parse(toml.match(/^full = (\[.*\])$/m)[1]);
}

/** The add-ons: every recipe in addons/ but the template. */
export function addOns() {
	return readdirSync(join(repo, 'addons'), { withFileTypes: true })
		.filter((d) => d.isDirectory() && d.name !== 'template' && existsSync(join(repo, 'addons', d.name, 'Dockerfile')))
		.map((d) => d.name)
		.sort();
}

const LINUX = 'x86_64-unknown-linux-gnu';

/**
 * The crates `root` compiles in with `features` for `target`, as `cargo tree` resolves them for that package alone
 * (dev-dependencies left out): `name@version` → whether it is only built, never part of the program (a build
 * script's or a procedural macro's, or what only they use).
 */
function tree(root, features, target = LINUX) {
	const run = (edges) => {
		const args = ['tree', '-q', '--locked', '--manifest-path', join(repo, 'Cargo.toml'), '-p', root, '-e', edges, '--prefix', 'none', '--format', '{p}', '--target', target];
		if (features.length) args.push('--features', features.join(','));
		const out = execFileSync('cargo', args, { maxBuffer: 1 << 26, encoding: 'utf8' });
		const ids = new Set();
		for (const line of out.split('\n')) {
			const m = line.match(/^(\S+) v(\S+)/);
			if (m) ids.add(`${m[1]}@${m[2]}`);
		}
		return ids;
	};
	const program = run('normal,no-proc-macro');
	return new Map([...run('normal,build')].map((id) => [id, !program.has(id)]));
}

/**
 * A crate's licence: its SPDX expression, else, for one that ships only a licence file, the licence that file's
 * text is (as cargo-deny reads it).
 */
function crateLicence(p) {
	if (p.license) return p.license;
	const file = p.license_file && join(dirname(p.manifest_path), p.license_file);
	const text = file && existsSync(file) ? readFileSync(file, 'utf8') : '';
	if (/Apache License,?\s+Version 2\.0/i.test(text)) return 'Apache-2.0';
	if (/Permission is hereby granted, free of charge/i.test(text)) return 'MIT';
	throw new Error(`${p.name} ${p.version}: no licence, and its licence file (${p.license_file}) isn't one this script knows`);
}

/** A crate's link: its repository, else its home page, else crates.io. */
function crateUrl(p) {
	return (p.repository || p.homepage || `https://crates.io/crates/${p.name}`).replace(/\.git$/, '');
}

/** Every crate the shipped programs compile in, with the modules and add-ons that bring it, if any. */
function rustCrates() {
	// Every package any feature can bring, for its licence and link.
	const meta = JSON.parse(
		execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--all-features', '--manifest-path', join(repo, 'Cargo.toml')], { maxBuffer: 1 << 28, encoding: 'utf8' })
	);
	const pkgs = new Map(meta.packages.filter((p) => p.source !== null).map((p) => [`${p.name}@${p.version}`, p]));
	const crates = new Map();
	const add = (set, mark) => {
		for (const [key, buildOnly] of set) {
			const p = pkgs.get(key);
			if (!p) continue; // Tonalité's own
			let c = crates.get(key);
			if (!c) {
				c = { name: p.name, version: p.version, licence: crateLicence(p), url: crateUrl(p), buildOnly, marks: [] };
				crates.set(key, c);
			}
			c.buildOnly &&= buildOnly;
			c.marks.push(mark);
		}
	};
	add(tree('tonality', []), null);
	add(tree('tonality-color-wasm', [], 'wasm32-unknown-unknown'), null);
	for (const m of [...tonalityModules(), 'embed-web']) add(tree('tonality', [m]), { module: m });
	// tonality-ml, the models' program: built for module `masks`, as the image builds it (`--features import`).
	add(tree('tonality-ml', ['import']), { module: 'masks' });
	for (const a of addOns()) add(tree('tonality-ml', ['import', a]), { addOn: a });
	return [...crates.values()]
		.map(({ marks, buildOnly, ...c }) => {
			// In the core build: no mark. Otherwise the modules that bring it, else the add-ons.
			const out = { ...c };
			if (!marks.includes(null)) {
				const modules = [...new Set(marks.filter((m) => m.module).map((m) => m.module))].sort();
				if (modules.length) out.modules = modules;
				else out.addOns = [...new Set(marks.map((m) => m.addOn))].sort();
			}
			if (buildOnly) out.buildOnly = true;
			return out;
		})
		.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version, undefined, { numeric: true }));
}

/** The npm packages that bring their code into the pages; everything else in the lock file is a tool. */
export const IN_THE_APP = ['svelte', '@sveltejs/kit', 'tailwindcss'];

/** A package.json's link: its home page, else its repository, else npm. */
function npmUrl(name, pkg) {
	let url = pkg?.homepage || (typeof pkg?.repository === 'string' ? pkg.repository : pkg?.repository?.url) || '';
	url = url.replace(/^git\+/, '').replace(/^git:\/\//, 'https://').replace(/\.git(#.*)?$/, '').replace(/#readme$/, '');
	if (/^github:/.test(url)) url = `https://github.com/${url.slice(7)}`;
	if (/^[\w.-]+\/[\w.-]+$/.test(url)) url = `https://github.com/${url}`;
	return url.startsWith('https://') || url.startsWith('http://') ? url : `https://www.npmjs.com/package/${name}`;
}

/**
 * Every package of web/package-lock.json but the platform-specific builds of a tool (they differ only by machine),
 * `app` where it is one of `IN_THE_APP` or what they depend on.
 */
export function npmPackages() {
	const lock = JSON.parse(readFileSync(join(web, 'package-lock.json'), 'utf8'));
	const entries = Object.entries(lock.packages).filter(([path, p]) => path && !(p.optional && (p.os || p.cpu)));
	const byName = new Map();
	for (const [path, p] of entries) byName.set(path, { name: path.slice(path.lastIndexOf('node_modules/') + 13), p });
	// What the app's packages bring in: their dependencies, as npm resolved them (nearest node_modules first).
	const resolve = (from, dep) => {
		for (let at = from; ; ) {
			const hit = `${at ? at + '/' : ''}node_modules/${dep}`;
			if (byName.has(hit)) return hit;
			if (!at) return null;
			const i = at.lastIndexOf('/node_modules/');
			at = i < 0 ? '' : at.slice(0, i);
		}
	};
	const app = new Set();
	const stack = IN_THE_APP.map((n) => `node_modules/${n}`);
	while (stack.length) {
		const path = stack.pop();
		if (app.has(path) || !byName.has(path)) continue;
		app.add(path);
		for (const dep of Object.keys(byName.get(path).p.dependencies ?? {})) {
			const hit = resolve(path, dep);
			if (hit) stack.push(hit);
		}
	}
	const seen = new Map();
	for (const [path, { name, p }] of byName) {
		const key = `${name}@${p.version}`;
		const own = join(web, path, 'package.json');
		if (!existsSync(own)) throw new Error(`${path} is not installed: run \`npm ci\` first`);
		const entry = seen.get(key) ?? { name, version: p.version, licence: p.license ?? 'See its licence file', url: npmUrl(name, JSON.parse(readFileSync(own, 'utf8'))), app: false };
		entry.app ||= app.has(path);
		seen.set(key, entry);
	}
	return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version, undefined, { numeric: true }));
}

/** LibRaw's version, from its header; FFmpeg's, from the Dockerfile that builds it. */
function versions() {
	const h = readFileSync(join(repo, 'third_party', 'libraw', 'libraw', 'libraw_version.h'), 'utf8');
	const part = (n) => h.match(new RegExp(`#define LIBRAW_${n}_VERSION (\\d+)`))[1];
	const ffmpeg = readFileSync(join(repo, 'Dockerfile'), 'utf8').match(/^ARG FFMPEG_VERSION=(.+)$/m)[1];
	return { libraw: `${part('MAJOR')}.${part('MINOR')}.${part('PATCH')}`, ffmpeg };
}

/** Tonalité itself, as the README and every file's attribution line name it. */
function app() {
	const version = readFileSync(join(repo, 'Cargo.toml'), 'utf8').match(/^version = "(.*)"$/m)[1];
	return {
		name: 'Tonalité',
		version,
		by: 'LeoSavard',
		line: 'Written and published by LeoSavard on GitHub',
		url: 'https://github.com/LeoSavard/tonality-editor',
		licence: 'Apache-2.0'
	};
}

/** The whole list, as credits.json holds it. */
export function render() {
	const rust = rustCrates();
	const npm = npmPackages();
	const known = versions();
	const projects = PROJECTS.map(({ crates, npm: packages, ...p }) => {
		const found = [];
		for (const name of crates ?? []) {
			const c = rust.find((r) => r.name === name);
			if (!c) throw new Error(`${p.name}: crate ${name} is not in the build`);
			found.push(c.version);
		}
		for (const name of packages ?? []) {
			const c = npm.find((r) => r.name === name);
			if (!c) throw new Error(`${p.name}: npm package ${name} is not in package-lock.json`);
			found.push(c.version);
		}
		const version = p.version ?? known[p.id] ?? (found.length === 1 || (found.length && found.every((v) => v === found[0])) ? found[0] : undefined);
		const out = { ...p, ...(version ? { version } : {}) };
		if (crates) out.crates = crates;
		if (packages) out.npm = packages;
		return out;
	});
	// What a change shows the credits again for: who and what is credited, not a version bump.
	const hash = createHash('sha256')
		.update(JSON.stringify([projects.map((p) => [p.id, p.name, p.licence]), rust.map((c) => [c.name, c.licence]), npm.map((c) => [c.name, c.licence])]))
		.digest('hex')
		.slice(0, 16);
	const list = {
		hash,
		app: app(),
		groups: GROUPS,
		moduleNames: moduleTitles(),
		projects,
		rust,
		npm
	};
	return JSON.stringify(list, null, '\t') + '\n';
}

/** hash.ts for the list `json`. */
export function hashModule(json) {
	return `// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Written by scripts/credits.mjs: don't edit.
/** The credits' hash (credits.json): what the start-up check compares with the one this browser last showed. */
export const CREDITS_HASH = '${JSON.parse(json).hash}';
`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const fresh = render();
	const files = [
		[OUT, fresh],
		[HASH_OUT, hashModule(fresh)]
	];
	if (process.argv.includes('--check')) {
		const stale = files.some(([path, text]) => !existsSync(path) || readFileSync(path, 'utf8') !== text);
		if (stale) console.error('src/lib/credits/ is stale: run `npm run credits`');
		process.exit(stale ? 1 : 0);
	}
	for (const [path, text] of files) writeFileSync(path, text);
	console.log(`wrote ${OUT} and ${HASH_OUT}`);
}
