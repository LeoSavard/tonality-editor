// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor without its markup (docs/UX-PLAN.md, Part A): one photo's edit, its rendering on the GPU, the gestures
// on the photo, the pickers and the tools' state. Every surface — the phone, the phone on its side, the desktop —
// draws from the same editor; none of them holds behaviour of its own. Created during a component's
// initialisation (its effects belong to that component), with the edit's key and the page's address.
import { tick, untrack } from 'svelte';
import { DevelopPass, requestDevice } from '$lib/gpu/develop';
import { CLIP_HIGHS, CLIP_LOWS, MASK_INVERTED, PEAKING, SHOW_MASK, ViewPass, type ViewGeometry, type Viewport } from '$lib/gpu/view';
import { ColorSelections } from '$lib/color-range';
import { BRUSH, COLOR, GRADIENT, brushStroke, rangeUniform, usesModelMasks, type BrushSettings } from '$lib/masks';
import { MaskPainter, simplify } from '$lib/gpu/brush';
import { refineWithMasks } from '$lib/modules/masks/refine-setting';
import { HistogramPass, type HistogramData } from '$lib/gpu/histogram';
import { LensPass, correctedPoint, sourcePoint } from '$lib/gpu/lens';
import { DenoisePass, type Noise } from '$lib/gpu/denoise';
import { ColorPacker } from '$lib/color/pack';
import { api } from '$lib/api';
import { sentence } from '$lib/errors';
import type { Clipping, Reading } from '$lib/measure';
import { saveSettings, settings } from '$lib/settings';
import { beforeNavigate, goto } from '$app/navigation';
import { FIT, holds, insideQuad, placeOnCanvas, sharpEdge, visibleRegion, zoomAround, zoomStep, type Region } from './viewport';
import { actionFor } from './keys';
import { backQuery } from './back';
import { keepList, keptList, pathIn, placeIn } from './photo-list';
import { look } from '$lib/state/look.svelte';
import { pasteLook as applyCopiedLook } from '$lib/state/look-clipboard';
import { chooseSource as findSource } from './retouch';
import { COMPARE_WIDTH, forComparing, matchCamera, putLook, withDefaultLook, type Img } from './match-camera';
import { histogramFromHeader } from './photo-info';
import { groupOf as catalogGroup, type Group, type GroupId, type ToolId } from './catalog';
import { groups as offeredGroups, offered as isOffered, tools as offeredTools } from '$lib/tools/registry';
import { EditSession, type EditState } from '$lib/state/edit-session.svelte';
import type { RetouchTool, SpotSettings } from '$lib/ui/sections/section';
import { hasEvents, hasModule } from '$lib/modules';
import { inHand as stockInHand, isMissing as stockMissing, slideFor, stockFor } from '$lib/modules/film/stocks';
import { invertNegative, startNegative, takeNegativeOff } from '$lib/modules/film/negative';
import { lookFor } from '$lib/modules/luts/look';
import { cachedTable, isMissing as lutMissing, loadTable } from '$lib/modules/luts/luts';
import { DEPTH, MaskLibrary, type MaskSet } from '$lib/modules/masks/library';
import { DepthPass } from '$lib/modules/depth/pass';
import { decodeGrey as decodeFocus, rateEyes, weighByMask, type Eye, type Grey } from '$lib/modules/masks/peaking';
import type { Need } from '$lib/generated/edit/Need';
import { ProofView } from '$lib/modules/proof/view.svelte';
import { NO_GEOMETRY, isNoGeometry, project, twist, untwist } from '$lib/state/edit-view';
import type { CameraColor, Crop, DisplaySpace, EditParams, Frame, Geometry, MaskAdjustment, Meta } from '$lib/types';
import { originalFile } from '$lib/local/originals';
import { developOnDevice } from '$lib/local/develop';
import { track } from '$lib/activity.svelte';
import { DESKTOP_QUERY } from '$lib/ui/kit/phone.svelte';

export type Section = 'lens' | 'crop' | 'rendering' | 'wb' | 'light' | 'presence' | 'mono' | 'curve' | 'color' | 'grading' | 'lut' | 'channels' | 'depth' | 'masks' | 'retouch' | 'detail' | 'history';

export function createEditor(editKey: string, url: () => URL) {
	const SPACES: DisplaySpace[] = ['srgb', 'display-p3'];


	/**
	 * The photo's key, and the key of the edit open: the same, or — with the `copies` module — a virtual copy's
	 * `<key>~<copy id>` (DESIGN.md §15, "Virtual copies"). The file — proxy, masks, metadata, renders — is the
	 * photo's; the edit, its history and its exports are the copy's.
	 */
	const key = editKey.split('~')[0];
	let canvas: HTMLCanvasElement;
	/** The same element, as state: what starts the editor once the view has bound it. */
	let canvasEl = $state<HTMLCanvasElement | null>(null);
	let meta = $state<Meta | null>(null);
	let defaults: EditParams;
	let status = $state('Opening…');
	/** The white balance eyedropper is waiting for a tap on the photo. */
	let pickingWhite = $state(false);
	/** The film-base eyedropper (`Negative::base`), waiting for a tap (module `film`). */
	let pickingBase = $state(false);
	/** Tap to focus (module `depth`): the next tap sets the lens blur's focus distance. */
	let pickingFocus = $state(false);
	/** Retouch: the tool armed, the spot selected, what the next spot gets, and the spots on screen. */
	let retouchTool = $state<RetouchTool>('off');
	let spotSelected = $state<number | null>(null);
	let spotSettings = $state<SpotSettings>({ radius: 0.02, feather: 0, opacity: 100 });
	let spotMarks = $state<{ at: { x: number; y: number }; from: { x: number; y: number } | null; r: number }[]>([]);
	let error = $state('');
	/**
	 * The white balance the camera recorded, resolved once per photo. It is the Temperature slider's detent, so
	 * it must not follow the edit: it did (from each repack), and the detent then sat under the thumb, catching
	 * it every few pixels of a drag.
	 */
	let asShotWb = $state({ temperatureK: 5000, tint: 0 });
	/**
	 * The proxy was made on this device from its own copy of the original (docs/SERVERLESS.md), not downloaded: the
	 * editor is the same, and says so in case something it shows relies on the server's decode.
	 */
	let onDevice = $state(false);
	let onDeviceNoticeDismissed = $state(false);
	/**
	 * The installed app (the manifest's `display: standalone`), which is the only place the "developed on this
	 * device" note is shown: in a browser tab it was noise on every photo (the October interface review, item 11).
	 */
	let installedApp = $state(false);
	/** Device pixels per output pixel, as a percentage, or 0 at fit — the readout over the photo (item 2). */
	let zoomPercent = $state(0);
	/** The loupe over the photo, reached from the toggles beside Focus rather than three taps deep (item 8). */
	let loupeOver = $state(false);
	/** The proxy as it was uploaded, and the focus mask: what a rebuilt device needs (`useSource`). */
	let gpuSource: { width: number; height: number; f16: ArrayBuffer | ArrayBufferView } | null = null;
	let focusMaskBytes: ArrayBuffer | null = null;
	let recovering = false;
	/**
	 * The colour model the proxy is in when it isn't the server's: a developed photo the browser decoded into
	 * Display P3. Everything that packs or samples the proxy reads `cameraColor()`.
	 */
	let deviceColor: CameraColor | null = null;
	const cameraColor = () => deviceColor ?? meta!.info.color;
	let lut = $state<Float32Array | null>(null);
	/** The layers' curves as they render, a 4,096-entry row each: what the selected layer's curve editor draws. */
	let maskCurves = $state<Float32Array | null>(null);
	let histogram = $state<HistogramData | null>(null);
	/**
	 * What each side of the flip last measured (`$lib/measure`). Kept per side rather than for what is on
	 * screen, so flipping to the compared version and back leaves both renderings' numbers to read together.
	 */
	let measured = $state<{ edit: Reading | null; before: Reading | null }>({ edit: null, before: null });
	/** Measure is open: without WebGPU, its numbers are asked of the server only then (`measureOnServer`). */
	let measureOpen = $state(false);
	/** Where the probe reads, in the picture's own frame (0…1) — so it holds through a crop, a turn and the flip. */
	let probePoint = $state<[number, number] | null>(null);
	/** The probe is waiting for a tap on the photo. */
	let probing = $state(false);
	/** Readbacks in flight, per side: a slower one that resolves late must not overwrite a newer reading. */
	const probeSeq = { edit: 0, before: 0 };
	let clipHigh = $state(false);
	let clipLow = $state(false);
	/** Soft proofing (module `proof`): a view of the picture, not part of the edit. */
	const proofView = new ProofView();
	const setProof = (next: Parameters<ProofView['set']>[0]) => {
		proofView.set(next);
		schedule(true);
	};
	let peaking = $state(false);
	let before = $state(false);
	/**
	 * Split view: the compared version (or the photo as shot) left of the line, the edit right of it, framed alike.
	 * The compared side is developed into a texture of its own, again only when what it shows changes.
	 */
	let split = $state(false);
	let splitAt = $state(0.5);
	let splitTexture: GPUTexture | undefined;
	let splitShows = '';
	/** The camera's pane and the split both take the canvas's other half, so one turns the other off. */
	function setSplit(on: boolean) {
		split = on;
		if (on) showCamera = false;
		schedule(true);
		if (fallback) renderPreview();
	}
	function dragSplit(e: PointerEvent) {
		if (e.type === 'pointerdown') (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
		else if (!(e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) return;
		const r = canvas.getBoundingClientRect();
		splitAt = Math.min(Math.max((e.clientX - r.left) / r.width, 0.02), 0.98);
		schedule();
	}
	let section = $state<Section>('light');
	/** The tool open before this one: where the phone's full-sheet curve goes back to. */
	let previousSection = $state<Section>('light');
	let showPhoneHistogram = $state(true);
	/** The keyboard shortcuts, listed over the editor (`?`). */
	let showShortcuts = $state(false);
	/** What the worker can do (`GET /api/capabilities`); null until it says. */
	let capabilities = $state<{ gpu: boolean; adapter?: { name: string; backend: string; software: boolean } | null; modules?: string[]; models?: boolean; maskNames?: string[]; events?: { path: string; kinds: string[]; resume: boolean } | null } | null>(null);
	let softwareNoticeDismissed = $state(false);
	/** The editing tools put away so the photo has the screen: only the section tabs stay. Kept per device. */
	let toolsHidden = $state(typeof localStorage !== 'undefined' && localStorage.getItem('tonality.toolsHidden') === '1');
	/**
	 * Which screen this is (docs/UX-PLAN.md, A3): a desktop (wide and tall enough), a phone on its side (short and
	 * landscape), or a phone. `wide` is the desktop, where every tool is in the panel at once.
	 */
	let layout = $state<'phone' | 'landscape' | 'desktop'>('phone');
	let wide = $state(false);
	let exporting = $state(false);
	let loupeCenter = $state<[number, number]>([0.5, 0.5]);
	let detailOpen = $state(false);
	/** The crop section is open on the wide layout. */
	let cropOpen = $state(false);
	let fallbackImg = $state<HTMLImageElement | null>(null);
	/** A proxy is on the GPU, so the canvas shows the photo. */
	let proxyLoaded = $state(false);
	/** Moves after each frame drawn in the crop tool, so its overlay follows the canvas's layout. */
	let layoutTick = $state(0);
	/** Screen position (CSS px, relative to the canvas's positioned ancestor) of the AF point marker. */
	let markerPos = $state<{ x: number; y: number } | null>(null);
	let showAfPoint = $state(true);
	/** A JPEG, HEIC, PNG or TIFF: something else already developed it, so some controls have nothing to act on. */
	const developed = $derived(meta?.info.sourceKind === 'developed');

	/**
	 * No WebGPU here, so the server runs the develop pass instead and sends back a JPEG — same shaders, same
	 * parameters, same picture, a moment later. A change asks for a new one as it is made, a slider's too; only one
	 * is asked for at a time, the latest change once it is back, so a drag never queues a render per move.
	 */
	let fallback = $state(false);
	let previewUrl = $state<string | null>(null);
	let previewBusy = $state(false);
	let previewPending = false;
	/**
	 * Where the server's picture sits over the canvas, in CSS pixels: where the view pass would draw the output
	 * (`imageRect`), so zooming and panning move it at once, before anything new comes from the server.
	 */
	let fallbackPlace = $state<{ x: number; y: number; w: number; h: number } | null>(null);
	/**
	 * The shown preview's output, sized as the proxy WebGPU would develop (`editingEdge`), so that fit, 100 % and the
	 * readout mean what they mean with WebGPU; its proportions are the JPEG's.
	 */
	let previewOut: [number, number] | null = null;
	/** What the shown preview was asked for, without its size: a tile or split made for anything else is stale. */
	let previewKey = $state('');
	/** Zoomed in, a sharper render of the part on screen (`sharpEdge`, `visibleRegion`), over the preview. */
	let tile = $state<{ url: string; region: Region; edge: number; key: string } | null>(null);
	let tileBusy = false;
	let tileAgain = false;
	let tileTimer: ReturnType<typeof setTimeout> | undefined;
	/** The split's compared side, as a JPEG of its own. */
	let splitUrl = $state<string | null>(null);
	let displaySpace = $state<DisplaySpace>('srgb');
	let viewport: Viewport = { zoom: 1, panX: 0, panY: 0 };

	/** The edit, its saving and its versions (`$lib/state/edit-session`); the page draws what follows a change. */
	const session = new EditSession(editKey, {
		redraw: () => {
			schedule(true);
			if (fallback) livePreview();
		},
		settled: () => {
			if (fallback) renderPreview();
		},
		compared: () => {
			if (!before) return;
			schedule(true);
			if (fallback) renderPreview();
		},
		error: (message) => (error = message)
	});
	const edit = $derived(session.edit);
	const readOnly = $derived(session.readOnly);
	const compare = $derived(session.compare);
	const changed = () => {
		session.changed();
		offerBeforeHint();
	};

	// ---------- the before/after hint: how to compare, said once and quietly (owner's call: no button for it)
	const BEFORE_HINT_KEY = 'tonality.beforeHintSeen';
	let beforeHint = $state(false);
	let beforeHintDone = (() => {
		try {
			return localStorage.getItem(BEFORE_HINT_KEY) === '1';
		} catch {
			return true;
		}
	})();
	/** After the first change on this device, for a few seconds; never again once seen or once compared. */
	function offerBeforeHint() {
		if (beforeHintDone) return;
		beforeHintDone = true;
		beforeHint = true;
		setTimeout(() => (beforeHint = false), 5000);
		try {
			localStorage.setItem(BEFORE_HINT_KEY, '1');
		} catch {
			// Shown again next time; that is all.
		}
	}
	const committed = () => session.committed();
	/** The crop tool is in use: the canvas shows the whole straightened picture, with the crop's frame over it. */
	const cropping = $derived(!readOnly && !toolsHidden && (wide ? cropOpen : section === 'crop'));
	const compareEdit = () => compare?.edit ?? defaults;
	/**
	 * The compared version as the server is asked to develop it for an editor without WebGPU: from the decode the edit
	 * has. The tone map a ProRAW carries is part of its decode (DESIGN.md §5), and WebGPU develops the compared
	 * version from the proxy it holds, which follows the edit's switch; asked the same way, the server develops
	 * both sides from one decode, one session, rather than decoding the photo again for each side of the flip.
	 */
	function comparedOnServer(): EditParams {
		const c = $state.snapshot(compareEdit());
		if (meta?.info.cameraToneMap && edit && packerReady) c.cameraToneMap = packer.cameraToneMap($state.snapshot(edit));
		return c;
	}

	let develop: DevelopPass;
	let view: ViewPass;
	let hist: HistogramPass;
	let lensPass: LensPass;
	/** The lens pass's outputs at proxy size — the photo and its focus mask — and what they were made from. */
	let corrected: GPUTexture | undefined;
	/** What the lens pass made for develop: `corrected`, or `undefined` for the proxy itself. */
	let lensOut: GPUTexture | undefined;
	// Noise reduction over the whole preview (`$lib/gpu/denoise`): its output, which the lens pass reads in place of
	// the proxy; what it was made from; and the proxy's measured noise level.
	let denoisePass: DenoisePass | undefined;
	let denoised: GPUTexture | undefined;
	let cleanOut: GPUTexture | undefined;
	let noiseMadeFrom = '';
	let noiseFor: GPUTexture | undefined;
	let noiseSigma: { of: GPUTexture; noise: Noise } | undefined;
	let noiseMeasuring = false;
	let correctedMask: GPUTexture | undefined;
	let lensMadeFrom = '';
	/** Colour-range layers' selections, and the develop uniform and white balance of what is being shown. */
	let colorSelections: ColorSelections | undefined;
	/** The models' masks for this photo (module `masks`), and which there are: `null` until the worker says. */
	let maskLibrary: MaskLibrary | undefined;
	let maskSet = $state<MaskSet | null>(null);
	/** The person chose a model's mask for this photo: until then the models make nothing for it. */
	let maskSetAsked = $state(false);
	/** The model masks chosen before the models had made this photo's: each is added when they have. */
	let maskPending = $state<string[]>([]);
	/** The masks chosen that the models found nothing for in this photo (no sky indoors). */
	let maskMissing = $state<string[]>([]);
	/** "Refine edges" is running for this photo. */
	let refining = $state(false);
	let maskLibraryReady = $state(false);
	/** Focus peaking on the subject alone, and each face's eyes rated for sharpness (module `masks`). */
	let peakSubject = $state(false);
	let focusGrey: Grey | null = null;
	let eyes = $state<Eye[]>([]);
	let eyeMarks = $state<{ x: number; y: number; sharp: boolean; label: string }[]>([]);
	/** The model masks can be had here: the module, and the worker's `tonality-ml` with its weights and a GPU. */
	const modelMasks = $derived(hasModule(capabilities, 'masks') && capabilities?.models !== false);
	/**
	 * Lens blur and haze by distance (module `depth`): the module, and the depth model with it. The pass is made
	 * the first time an edit asks for it, on the device the other passes were built on.
	 */
	const depthModule = $derived(hasModule(capabilities, 'depth') && modelMasks);
	let gpuDevice: GPUDevice | undefined;
	let depthPass: DepthPass | undefined;
	let depthPassMaking = false;
	/** What the depth pass last made, and from what; and the depth map refined to the photo's edges. */
	let depthMadeFrom: { key: string; base: GPUTexture; depth: GPUTexture } | undefined;
	let refinedFrom: { base: GPUTexture; depth: GPUTexture; out: GPUTexture } | undefined;
	let shownUniform: Uint8Array | undefined;
	let shownBalance = '';
	/** The layer being edited, and whether its mask is shown over the photo. */
	let maskSelected = $state<number | null>(null);
	let maskShown = $state(false);
	let brush = $state<BrushSettings>({ mode: 'off', size: 50, feather: 50, flow: 100 });
	/** Painting happens on the photo while a layer is selected and the brush is on. */
	const painting = $derived(!readOnly && !toolsHidden && !cropping && brush.mode !== 'off' && maskSelected !== null && (wide || section === 'masks'));
	/** The camera's own rendering beside the edit (a RAW's embedded JPEG); false once it turned out to have none. */
	let showCamera = $state(false);
	let cameraMissing = $state(false);
	const cameraOffered = $derived(!developed && !cameraMissing);
	/** The photo and the camera's rendering side by side — not while cropping or painting, which need the canvas whole. */
	const sideBySide = $derived(showCamera && cameraOffered && !cropping && !painting);
	let painter: MaskPainter;
	/**
	 * Layers with brush strokes, painted at the proxy's size by layer slot: what they were painted from, a
	 * version that moves with every live stroke, and the lens-corrected copy develop reads.
	 */
	const layerTextures = new Map<number, { key: string; version: number; painted: GPUTexture; corrected?: GPUTexture; correctedFrom: string; shape?: GPUTexture }>();
	/**
	 * The stroke being painted: its finger, layer, settings, its points so far (fractions of the photo), and
	 * those not drawn yet — pointer events only collect them; each frame draws what arrived since the last.
	 */
	let stroke: { pointerId: number; layer: number; settings: ReturnType<typeof brushStroke>; points: [number, number][]; drawn: number } | null = null;
	/**
	 * While a stroke is painted, the photo developed without its layer and with it at full weight: each frame
	 * blends the two by the mask where the brush went, instead of developing the whole photo again.
	 */
	let preview: { without: GPUTexture; within: GPUTexture; invert: boolean } | null = null;
	/** The histogram missed a develop while the brush was on; it catches up once the brush is off. */
	let histogramStale = false;
	/** The brush outline on screen, CSS pixels. */
	let brushCursor = $state<{ x: number; y: number; r: number } | null>(null);
	/**
	 * Without WebGPU, the stroke being painted as it goes, drawn over the server's picture until the server has
	 * rendered it: its path in CSS pixels over the canvas, the brush's radius there, and its settings.
	 */
	let strokeLine = $state<{ points: { x: number; y: number }[]; r: number; erase: boolean; feather: number; flow: number; saved?: number } | null>(null);
	/** Strokes ended without WebGPU so far: a render asked for after the `saved`-th has it. */
	let strokesSaved = 0;
	/** Geometry frames, by geometry and picture size. */
	const frames = new Map<string, Frame>();
	/** The uniforms the corrected proxy was made with: they also move markers set in sensor geometry. */
	let lensUniform: Uint8Array | undefined;
	let packer: ColorPacker;
	let packerReady = $state(false);

	// ---------- what the edit needs beyond the core (DESIGN.md §4, "What an edit needs")
	/** Bumped when something an edit needs arrives, or is known missing. */
	let needsTick = $state(0);
	const needs = $derived.by((): Need[] => (edit && packerReady ? packer.needs($state.snapshot(edit)) : []));
	/** Whether this install has `n`: yes, no, or not known yet. */
	function hasNeed(n: Need): boolean | null {
		void needsTick;
		if (!capabilities) return null;
		if (n.kind === 'module') return n.name === 'masks' ? modelMasks : n.name === 'depth' ? depthModule : hasModule(capabilities, n.name);
		if (n.kind === 'lut') return !hasModule(capabilities, 'luts') ? false : cachedTable(n.id) ? true : lutMissing(n.id) ? false : null;
		// A stock (module `film`): in hand, or known missing — a colour stock's profile with it.
		if (!hasModule(capabilities, 'film')) return false;
		return stockInHand(n.id, () => needsTick++) ? true : stockMissing(n.id) ? false : null;
	}
	const missingNeeds = $derived(needs.filter((n) => hasNeed(n) === false));
	/** Nothing is drawn while the edit needs what is missing, or not yet here. */
	const blocked = $derived(needs.some((n) => hasNeed(n) !== true));
	$effect(() => {
		for (const n of needs) if (n.kind === 'lut' && capabilities && hasModule(capabilities, 'luts')) loadTable(n.id, () => needsTick++);
	});
	$effect(() => {
		if (!blocked && packerReady) schedule(true);
	});

	/** Go on editing without what is missing (`EditParams::without`), saved as a new version. */
	async function editWithout() {
		if (!edit) return;
		const next = packer.without($state.snapshot(edit), missingNeeds);
		update((e) => {
			// Fields `without` took away are absent from `next`, so they go here too.
			for (const k of Object.keys(e) as (keyof EditParams)[]) if (!(k in next)) delete e[k];
			Object.assign(e, next);
		});
		committed();
		await session.commit();
	}
	let display: DisplaySpace = 'srgb';
	let developDirty = true;
	let frame = 0;
	let histStride = 1;

	function schedule(dev = false) {
		developDirty ||= dev;
		if (!frame) frame = requestAnimationFrame(draw);
	}

	/**
	 * View and export in another space from now on: the canvas is configured again and the develop uniforms
	 * repacked for it. Saved as the setting, so the next photo and the Settings page agree.
	 */
	async function setOutputSpace(next: DisplaySpace) {
		if (next === display) return;
		display = next;
		displaySpace = next;
		view?.setDisplayP3(next === 'display-p3');
		schedule(true);
		if (fallback) renderPreview();
		try {
			await saveSettings({ ...(await settings()), outputSpace: next });
		} catch (e) {
			error = sentence(e);
		}
	}

	/**
	 * The photo alone (docs/STYLE.md, "On the photo"): every overlay on it and the tools' sheet hidden in one action, and
	 * the photo drawn as it exports — no clip warnings, focus peaking, mask or markers. Not remembered: a photo always
	 * opens with its tools. Leaving it puts the tools back as they were.
	 */
	let clean = $state(false);
	let toolsBeforeClean = false;
	function setClean(on: boolean) {
		if (on === clean) return;
		if (on) {
			toolsBeforeClean = !toolsHidden;
			toolsHidden = true;
			pickingWhite = pickingFocus = probing = false;
		} else if (toolsBeforeClean) toolsHidden = false;
		clean = on;
		schedule();
	}

	function setToolsHidden(hidden: boolean, open?: Section) {
		if (clean && !hidden) clean = false;
		toolsHidden = hidden;
		localStorage.setItem('tonality.toolsHidden', hidden ? '1' : '0');
		if (hidden) pickingWhite = pickingFocus = probing = false;
		if (!open) return;
		section = open;
		// On the desktop every section is a <details>: open the one asked for and bring it into view.
		if (wide)
			tick().then(() => {
				const d = document.getElementById(`section-${open}`) as HTMLDetailsElement | null;
				if (d) {
					// The section and the group it sits in.
					for (let at: HTMLDetailsElement | null = d; at; at = at.parentElement?.closest('details') ?? null) at.open = true;
					d.scrollIntoView({ block: 'start' });
				}
			});
	}

	const NO_TABLE: Float32Array = new Float32Array(0);
	/** The response table of the colour stock last packed for (module `film`); empty without one. */
	let slideResponse: Float32Array = NO_TABLE;

	/** Resolve the edit through the colour packer — wasm, so it works with or without a GPU. */
	function repack() {
		const source = before ? compareEdit() : $state.snapshot(edit!);
		// The stock the black and white names, once fetched (module `film`); without it, the film type's class.
		const film = hasModule(capabilities, 'film');
		const stock = film ? stockFor(source.monochrome?.film, () => schedule(true)) : null;
		// And the colour stock its film rendering names, with its profile's table for the GPU.
		const slide = film ? slideFor(source.film?.stock, () => schedule(true)) : null;
		slideResponse = slide?.response ?? NO_TABLE;
		const packed = packer.pack(source, cameraColor(), meta!.info.sourceKind ?? 'raw', display, { modelMasks, stock, slide: slide?.model });
		shownUniform = packed.uniform;
		shownBalance = JSON.stringify(source.whiteBalance);
		if (!before) {
			lut = packed.lut;
			maskCurves = packed.maskCurves;
		}
		return packed;
	}

	/** Develop what is shown — the edit, or the compared version while `before` — into the output or `into`. */
	function developShown(into?: GPUTexture) {
		const shown = before ? compareEdit() : edit!;
		// The spots first: they change the proxy every pass after reads.
		const m = cameraColor().asShotMul;
		if (develop.setSpots($state.snapshot(shown.spots ?? []), [m[0], m[1], m[2]])) {
			lensMadeFrom = '';
			noiseMadeFrom = '';
			depthMadeFrom = undefined;
			refinedFrom = undefined;
		}
		correctNoise();
		correctLens();
		depthEffects();
		const packed = repack();
		develop.setUniforms(packed.uniform);
		develop.setProfile(packed.profile);
		develop.setDefringe(packed.defringe);
		develop.setChannels(packed.channels);
		develop.setProof(hasModule(capabilities, 'proof') ? proofView.post(packer, display, () => schedule(true)) : null);
		develop.setLook(hasModule(capabilities, 'luts') ? lookFor($state.snapshot(shown.lut), packer, display, () => schedule(true)) : null);
		develop.setToneLut(packed.lut);
		develop.setMono(packed.monoLut);
		develop.setSlide(packed.slideExposure, slideResponse);
		develop.setMasks(packed.masks, (shown.masks ?? []).map((m, i) => layerTexture(i, m)), packed.maskCurves);
		if (into) develop.renderInto(into);
		else develop.render();
	}

	/** The selected layer, when its mask is shown over the photo: Show is on, or the brush is. */
	function shownMask(): MaskAdjustment | undefined {
		return maskSelected !== null && (maskShown || brush.mode !== 'off') && !before && !clean ? edit?.masks?.[maskSelected] : undefined;
	}

	function draw() {
		frame = 0;
		// The page left before this frame came: its canvas is gone (the photo may still be loading, and ask for more).
		if (!canvas || !edit || !meta || blocked) return;
		// Without WebGPU there is nothing to draw here: the picture is a JPEG the server developed. The
		// packer still runs, so the white-balance readout and the curve stay live while sliders move.
		if (fallback) {
			if (developDirty) {
				repack();
				developDirty = false;
			}
			placeFallback();
			return;
		}
		if (!develop?.output) return;
		if (stroke && preview) drawStroke();
		// The split's compared side, developed as the flip to it would be, into its own texture.
		const splitKey = split && !before ? `${compare?.id ?? 'as shot'}|${display}|${develop.proxy?.label}|${develop.proxy?.width}` : '';
		if (splitKey && (splitKey !== splitShows || !splitTexture)) {
			splitTexture?.destroy();
			splitTexture = develop.variantTarget('split, compared');
			before = true;
			developShown(splitTexture);
			before = false;
			splitShows = splitKey;
			developDirty = true;
		}
		if (developDirty) {
			developShown();
			// Counted until the GPU has done it: a pass that takes long (denoise, a big photo on a phone) makes the
			// photo say "processing"; an ordinary frame never does ($lib/activity).
			void track(develop.device.queue.onSubmittedWorkDone(), 'Developing on this device');
			developDirty = false;
			histogramStale = true;
		}
		// Not while the brush is on: the mask is what's being judged then, and the readback costs a phone frames.
		if (histogramStale && !painting) {
			const out = outputGeometry(before ? compareEdit().geometry : edit.geometry);
			// Which rendering this is: the readback resolves later, by which time the flip may have moved on.
			const side = before ? 'before' : 'edit';
			hist.run(develop.output, histStride, (h) => { histogram = h; recordClipping(side, h); }, out ? { toPicture: out.toPicture, size: out.size } : undefined);
			// The copy is queued here, so it reads the picture as it stands now whatever renders next.
			if (probePoint) readProbe(side, probePoint);
			histogramStale = false;
		}
		const showing = shownMask();
		const overlay = showing && layerTexture(maskSelected!, showing);
		view.useOverlay(overlay);
		const maskFlags = overlay ? SHOW_MASK | (showing.invert ? MASK_INVERTED : 0) : 0;
		const shown = displayFrame();
		const geometry: ViewGeometry | undefined = shown ? { toPicture: shown.frame.toPicture, size: shown.frame.size } : undefined;
		view.render(develop.output, canvas, viewport, clean ? 0 : (clipHigh ? CLIP_HIGHS : 0) | (clipLow ? CLIP_LOWS : 0) | (peaking ? PEAKING : 0) | maskFlags, geometry, split && !before && !clean && splitTexture ? { texture: splitTexture, at: splitAt } : undefined);
		// The first picture is on screen: said on the page, for the crawler and the smoke tests to time it by.
		if (document.documentElement.dataset.picture !== 'shown') document.documentElement.dataset.picture = 'shown';
		markerPos = cropping || clean ? null : imageToScreen(afPoint());
		spotMarks = !cropping && !clean && (section === 'retouch' || retouchTool !== 'off') ? markSpots() : [];
		placeEyes();
		// The zoom readout: device pixels per output pixel, which is what the double tap's 100 % means. 0 at fit,
		// where there is nothing to say and nothing to go back to.
		zoomPercent = viewport.zoom > 1.001 ? Math.round(imageRect().fit * viewport.zoom * 100) : 0;
		if (cropping) layoutTick++;
		placeCamera();
	}

	/** Each face's eyes, marked sharp or soft where they sit on screen, while peaking. */
	function placeEyes() {
		eyeMarks = peaking && !cropping && !clean
			? eyes.flatMap((e) => {
					const p = imageToScreen({ x: e.at[0], y: e.at[1] });
					return p ? [{ ...p, sharp: e.sharp, label: `${e.side === 'right' ? 'Right' : 'Left'} eye of face ${e.face + 1}: ${e.sharp ? 'sharp' : 'soft'} (${Math.round(e.score * 100)} %)` }] : [];
				})
			: [];
	}

	// ---------- the camera's own rendering beside the edit, at the edit's zoom and position
	let cameraPane = $state<HTMLDivElement | null>(null);
	let cameraImg = $state<HTMLImageElement | null>(null);
	let cameraTransform = $state('');

	/**
	 * Put the camera's JPEG where each of its points sits in the edit's view. The JPEG is the whole picture, as the
	 * proxy is, so a point of the picture (the edit's output frame mapped back through crop, straighten and turns) is
	 * a point of the JPEG; three canvas points give the affine map that turns the JPEG's pixels into the pane's, which
	 * has the canvas's size. Zoom, pan, a crop and a straighten all follow; keystone and lens correction are
	 * linearised at the centre, close enough to compare by.
	 */
	function placeCamera() {
		const img = cameraImg;
		if (!sideBySide || !img?.naturalWidth || !shownHere()) return;
		const r = imageRect();
		const toPicture = displayFrame()?.frame.toPicture ?? [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
		const at = (x: number, y: number) => project(toPicture, [(x - r.x) / r.w, (y - r.y) / r.h]);
		const [cx, cy, d] = [canvas.width / 2, canvas.height / 2, Math.max(16, canvas.width / 4)];
		const [s0, sx, sy] = [at(cx, cy), at(cx + d, cy), at(cx, cy + d)];
		// d(picture)/d(canvas pixel), and its inverse.
		const [a, b, c, e] = [(sx[0] - s0[0]) / d, (sy[0] - s0[0]) / d, (sx[1] - s0[1]) / d, (sy[1] - s0[1]) / d];
		const det = a * e - b * c;
		if (!Number.isFinite(det) || Math.abs(det) < 1e-12) return;
		const inv = [e / det, -b / det, -c / det, a / det];
		// JPEG pixel m → picture m / (W, H) → canvas pixel p0 + inv · (m / (W, H) − s0) → pane CSS pixel p / dpr.
		const [W, H, k] = [img.naturalWidth, img.naturalHeight, 1 / devicePixelRatio];
		const m = [(inv[0] * k) / W, (inv[2] * k) / W, (inv[1] * k) / H, (inv[3] * k) / H];
		const tx = (cx - (inv[0] * s0[0] + inv[1] * s0[1])) * k;
		const ty = (cy - (inv[2] * s0[0] + inv[3] * s0[1])) * k;
		cameraTransform = `matrix(${m.join(',')},${tx},${ty})`;
	}

	// The pane takes the canvas's wheel as it takes its pointers; a wheel listener must be able to cancel.
	$effect(() => {
		const pane = cameraPane;
		if (!pane) return;
		pane.addEventListener('wheel', wheel, { passive: false });
		return () => pane.removeEventListener('wheel', wheel);
	});

	// ---------- geometry: crop, straighten, keystone, turns (tonality_color::geometry, through wasm)

	/** The picture's size: the proxy's, or without WebGPU the photo's as the metadata gives it (oriented). */
	function pictureSize(): [number, number] | null {
		const proxy = develop?.proxy;
		if (proxy) return [proxy.width, proxy.height];
		return meta ? [meta.info.width, meta.info.height] : null;
	}

	function frameOf(g: Geometry, size: [number, number]): Frame {
		const key = JSON.stringify([g, size]);
		let f = frames.get(key);
		if (!f) {
			if (frames.size > 64) frames.clear();
			f = packer.frame(g, size);
			frames.set(key, f);
		}
		return f;
	}

	/** An edit's output frame, or `null` when it has no geometry: the output is then the picture. */
	function outputGeometry(g: Geometry | undefined): Frame | null {
		const size = pictureSize();
		return size && g && !isNoGeometry(g) ? frameOf(g, size) : null;
	}

	/** What the crop tool shows: everything the straightened picture covers, and the crop with it. */
	function cropView(g: Geometry, size: [number, number]): Geometry {
		const b = frameOf(g, size).bounds;
		const c = g.crop;
		return { ...g, crop: { left: Math.min(b.left, c.left), top: Math.min(b.top, c.top), right: Math.max(b.right, c.right), bottom: Math.max(b.bottom, c.bottom) } };
	}

	/** The geometry the canvas shows, and its frame: the edit's, or in the crop tool the whole picture. */
	function displayFrame(): { geometry: Geometry; frame: Frame } | null {
		const size = pictureSize();
		if (!size || !edit) return null;
		const g = before ? compareEdit().geometry : edit.geometry;
		if (cropping && !before) {
			const shown = cropView(g ?? NO_GEOMETRY, size);
			return { geometry: shown, frame: frameOf(shown, size) };
		}
		const frame = outputGeometry(g);
		return frame ? { geometry: g!, frame } : null;
	}

	/** The crop tool's frame on screen, in the shown output's coordinates. */
	function cropOnScreen(): [number, number, number, number] | null {
		const size = pictureSize();
		if (!size || !edit) return null;
		const g = edit.geometry ?? NO_GEOMETRY;
		const all = cropView(g, size).crop;
		const c = g.crop;
		const pre = (x: number, y: number): [number, number] => [(x - all.left) / (all.right - all.left), (y - all.top) / (all.bottom - all.top)];
		const corners = [twist(g, pre(c.left, c.top)), twist(g, pre(c.right, c.bottom))];
		return [Math.min(corners[0][0], corners[1][0]), Math.min(corners[0][1], corners[1][1]), Math.max(corners[0][0], corners[1][0]), Math.max(corners[0][1], corners[1][1])];
	}

	/**
	 * The picture's outline in the crop tool, as fractions of what it shows: without WebGPU the server's render
	 * repeats the picture's edge past it, so the editor covers what lies outside, as the view pass leaves it empty.
	 */
	function cropOutline(): [number, number][] | null {
		const size = pictureSize();
		if (!size || !edit || !cropping) return null;
		const g = edit.geometry ?? NO_GEOMETRY;
		const all = cropView(g, size).crop;
		return frameOf(g, size).quad.map(([x, y]) => twist(g, [(x - all.left) / (all.right - all.left), (y - all.top) / (all.bottom - all.top)]));
	}

	/** A crop drawn on screen (the shown output's coordinates) back in crop coordinates. */
	function cropFromScreen(r: [number, number, number, number]): Crop {
		const size = pictureSize()!;
		const g = edit!.geometry ?? NO_GEOMETRY;
		const all = cropView(g, size).crop;
		const back = (s: number, t: number) => {
			const [p, q] = untwist(g, [s, t]);
			return [all.left + p * (all.right - all.left), all.top + q * (all.bottom - all.top)];
		};
		const [a, b] = [back(r[0], r[1]), back(r[2], r[3])];
		return { left: Math.min(a[0], b[0]), top: Math.min(a[1], b[1]), right: Math.max(a[0], b[0]), bottom: Math.max(a[1], b[1]) };
	}

	/** Inside the convex outline the picture makes after straightening and keystone. */

	function cropFits(r: [number, number, number, number]): boolean {
		const size = pictureSize();
		if (!size || !edit) return false;
		const c = cropFromScreen(r);
		const quad = frameOf(edit.geometry ?? NO_GEOMETRY, size).quad;
		return [[c.left, c.top], [c.right, c.top], [c.right, c.bottom], [c.left, c.bottom]].every((p) => insideQuad(quad, p as [number, number]));
	}

	/**
	 * Change the geometry, fitting the crop to it, and drop it altogether once it does nothing. Not for a photo whose
	 * file asks for a crop to start with (`info.userCrop`, a merged panorama's): with no geometry it would open
	 * cropped again, so "all of the picture" is kept, said outright.
	 */
	function setGeometry(patch: Partial<Geometry>) {
		const size = pictureSize();
		if (!edit || !size) return;
		const was: Geometry = $state.snapshot(edit.geometry) ?? NO_GEOMETRY;
		const next = packer.fit({ ...was, ...patch }, was, size);
		if (isNoGeometry(next) && !next.ratio && !meta?.info.userCrop) delete edit.geometry;
		else edit.geometry = next;
		changed();
	}

	function setCrop(r: [number, number, number, number]) {
		if (!edit) return;
		edit.geometry = { ...($state.snapshot(edit.geometry) ?? NO_GEOMETRY), crop: cropFromScreen(r) };
		changed();
	}

	/**
	 * Upright: the picture as developed, its lines found and the geometry solved so they stand true
	 * (`tonality_color::upright::stand_up`). The lens's focal length, in picture diagonals, sets Aspect when the photo
	 * gives it with a crop factor. False when the photo hasn't the lines for the mode.
	 */
	async function upright(mode: 'level' | 'vertical' | 'full'): Promise<boolean> {
		const size = pictureSize();
		if (!edit || !size || !(fallback || develop)) return false;
		const info = meta?.info;
		const crop = info?.lensIdentity?.cropFactor;
		const focal = info && info.focalLengthMm > 0 && crop ? (info.focalLengthMm * crop) / 43.27 : null;
		let next: Geometry | null;
		if (fallback) {
			// Without WebGPU the server develops the proxy WebGPU would have here, takes its luminance as
			// `DevelopPass.luminance` does and solves with the same code (`POST …/upright`).
			const r = await api(`/api/assets/${key}/upright`, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({ edit: $state.snapshot(edit), colorSpace: display, longEdge: editingEdge(), mode, focal, ...proofAsked() })
			});
			next = ((await r.json()) as { geometry: Geometry | null }).geometry;
		} else {
			const { lum, size: lumSize } = await develop.luminance(800);
			const was: Geometry = $state.snapshot(edit.geometry) ?? NO_GEOMETRY;
			next = packer.upright(was, size, lum, lumSize, mode, focal);
		}
		if (!next || !edit) return false;
		edit.geometry = next;
		changed();
		committed();
		return true;
	}

	// ---------- retouch

	/** A point of the proxy (0…1, before lens correction) → the canvas, in CSS pixels. */
	function spotToScreen(p: [number, number]) {
		const proxy = proxyDims();
		if (!proxy) return null;
		return imageToScreen(correctedPoint(lensUniform, proxy[0], proxy[1], { x: p[0], y: p[1] }));
	}

	/** The spots as the overlay draws them: centre, source and radius on screen. */
	function markSpots() {
		const proxy = proxyDims();
		if (!proxy || !shownHere() || !edit?.spots?.length) return [];
		const scale = imageRect().w / outputWidth() / devicePixelRatio;
		return edit.spots.flatMap((s) => {
			const at = spotToScreen(s.at);
			if (!at) return [];
			return [{ at, from: s.kind === 'redEye' ? null : spotToScreen(s.from), r: s.radius * Math.max(proxy[0], proxy[1]) * scale }];
		});
	}

	/**
	 * Where a heal or clone at `p` (radius `r`, a share of the long edge) should take from: of the places two to
	 * four radii away, inside the photo, the one whose surroundings — rings of log luminance around it — are most
	 * like the target's, so the edge it blends into is the same kind of surface.
	 */
	async function chooseSource(p: [number, number], r: number): Promise<[number, number]> {
		// Without WebGPU the server looks, in the same proxy with the same code ported (`retouch::choose_source`).
		if (fallback) {
			const resp = await api(`/api/assets/${key}/spot-source`, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({ edit: $state.snapshot(edit!), longEdge: editingEdge(), at: p, radius: r })
			});
			return ((await resp.json()) as { from: [number, number] }).from;
		}
		const { lum, size } = await develop.proxyLuminance(512);
		return findSource(lum, size, p, r);
	}

	/** A tap with a retouch tool armed: a spot there, selected. */
	async function addSpot(e: PointerEvent) {
		const p = screenToSource(px(e));
		if (!p || !edit || p.some((v) => v < 0 || v > 1)) return;
		const kind = retouchTool as Exclude<RetouchTool, 'off'>;
		const { radius, feather, opacity } = spotSettings;
		const from = kind === 'redEye' ? p : await chooseSource(p, radius);
		update((ed) => {
			ed.spots = [...(ed.spots ?? []), { kind, at: p, from, radius, feather, opacity }];
		});
		spotSelected = (edit.spots?.length ?? 1) - 1;
		committed();
	}

	/** Drag a spot's centre or its source. */
	function dragSpot(e: PointerEvent, i: number, which: 'at' | 'from') {
		e.stopPropagation();
		if (readOnly) return;
		const el = e.currentTarget as Element;
		el.setPointerCapture(e.pointerId);
		spotSelected = i;
		const move = (ev: PointerEvent) => {
			const p = screenToSource(px(ev));
			if (!p) return;
			update((ed) => {
				const s = ed.spots?.[i];
				if (s) s[which] = [Math.min(1, Math.max(0, p[0])), Math.min(1, Math.max(0, p[1]))];
			});
		};
		const up = () => {
			el.removeEventListener('pointermove', move as EventListener);
			el.removeEventListener('pointerup', up);
			el.removeEventListener('pointercancel', up);
			committed();
		};
		el.addEventListener('pointermove', move as EventListener);
		el.addEventListener('pointerup', up);
		el.addEventListener('pointercancel', up);
	}

	/** A quarter turn. A locked ratio turns with the photo, so the same part of it stays cropped. */
	function turn(by: 1 | -1) {
		const g = edit?.geometry ?? NO_GEOMETRY;
		setGeometry({ rotate: (g.rotate + by + 4) % 4, ratio: g.ratio ? 1 / g.ratio : 0 });
		committed();
	}

	/** The photo's own proportions in the output's orientation. */
	function originalRatio(): number {
		const size = pictureSize() ?? [3, 2];
		return (edit?.geometry?.rotate ?? 0) % 2 ? size[1] / size[0] : size[0] / size[1];
	}

	/** All of the picture again, nothing turned or straightened: for a photo that opened cropped as its file asks
	 * (`setGeometry`), said outright, which is a change the save keeps. */
	function resetGeometry() {
		if (!edit) return;
		if (meta?.info.userCrop) edit.geometry = { ...NO_GEOMETRY, crop: { ...NO_GEOMETRY.crop } };
		else delete edit.geometry;
		changed();
		committed();
	}

	$effect(() => {
		// The brush going off is when a paused histogram catches up.
		if (!painting) untrack(() => schedule());
	});

	$effect(() => {
		// The crop tool shows the whole picture at fit: no zoom or pan to fight its handles. Only entering and
		// leaving it re-runs this; what the redraw reads is not this effect's business.
		if (cropping) viewport = { ...FIT };
		untrack(() => {
			schedule();
			if (fallback && edit) renderPreview();
		});
	});

	/**
	 * Noise reduction over the whole preview, before the lens pass (as the worker runs it before develop): when the
	 * shown edit's noise settings, the proxy or its retouch spots changed, never per frame, and nothing at all when
	 * both amounts are 0. The proxy's noise level is measured once, in the background; until it is, the preview
	 * shows the proxy as it is (owner's call, 2026-11-21: the loupe alone showed it).
	 */
	function correctNoise() {
		const proxy = develop.proxy;
		const d = (before ? compareEdit() : edit)?.detail;
		const luminance = d?.denoiseLuminance ?? 0;
		const chroma = d?.denoiseChroma ?? 0;
		if (!proxy || !denoisePass || (luminance <= 0 && chroma <= 0)) {
			if (cleanOut) lensMadeFrom = '';
			cleanOut = undefined;
			noiseMadeFrom = '';
			return;
		}
		if (noiseSigma?.of !== proxy) {
			if (!noiseMeasuring) {
				noiseMeasuring = true;
				denoisePass
					.measure(proxy, (lum, w, h) => packer.noiseModel(lum, w, h))
					.then((noise) => {
						noiseSigma = { of: proxy, noise };
						// A develop, not only a view: the denoised proxy is what develop reads.
						schedule(true);
					})
					.catch((e) => console.warn('measuring the preview\'s noise:', e))
					.finally(() => (noiseMeasuring = false));
			}
			return;
		}
		const made = JSON.stringify([luminance, chroma, proxy.width, proxy.height, noiseSigma.noise]);
		if (made === noiseMadeFrom && noiseFor === proxy && cleanOut) return;
		noiseMadeFrom = made;
		noiseFor = proxy;
		if (denoised?.width !== proxy.width || denoised?.height !== proxy.height) {
			denoised?.destroy();
			denoised = denoisePass.target(proxy, 'denoised');
		}
		denoisePass.run(proxy, denoised, luminance, chroma, noiseSigma.noise);
		cleanOut = denoised;
		lensMadeFrom = '';
	}

	/** Width ÷ height before orientation: where the photo's edges are for the lens pass. */
	const sensorAspect = (info: Meta['info']) => ((info.orientationFlip ?? 0) & 4 ? info.height / info.width : info.width / info.height);

	/**
	 * Run the lens pass over the proxy and its focus mask when the correction on screen changed — a lens
	 * setting, the version being compared, a new proxy — and point develop and the view at the results. Cheap
	 * to call on every develop: it does nothing unless something it depends on moved.
	 */
	function correctLens() {
		// The denoised proxy when noise reduction is on (`correctNoise`), else the proxy as uploaded.
		const proxy = cleanOut ?? develop.proxy;
		const profile = meta?.info.lensProfile;
		const lens = before ? compareEdit().lens : edit?.lens;
		const mask = view.focusMaskSource;
		const madeFrom = JSON.stringify([lens, proxy?.width, proxy?.height, mask.width, mask.height, profile?.id]);
		if (madeFrom === lensMadeFrom) return;
		lensMadeFrom = madeFrom;
		const flip = meta!.info.orientationFlip ?? 0;
		lensUniform = proxy && profile && lens ? packer.packLens(profile, $state.snapshot(lens), sensorAspect(meta!.info), [proxy.width, proxy.height], flip) : undefined;
		if (!proxy || !lensUniform) {
			lensOut = undefined;
			view.useFocusMask(undefined);
			return;
		}
		if (corrected?.width !== proxy.width || corrected?.height !== proxy.height) {
			corrected?.destroy();
			corrected = lensPass.target(proxy, 'lens corrected');
		}
		lensPass.run(proxy, corrected, lensUniform);
		lensOut = corrected;
		// The mask moves with the picture, but isn't a brightness: no vignetting gain on it.
		const maskUniform = mask.width > 1 ? packer.packLens(profile!, { ...$state.snapshot(lens!), vignetting: 0 }, sensorAspect(meta!.info), [mask.width, mask.height], flip) : undefined;
		if (maskUniform) {
			if (correctedMask?.width !== mask.width || correctedMask?.height !== mask.height) {
				correctedMask?.destroy();
				correctedMask = lensPass.target(mask, 'lens corrected focus mask');
			}
			lensPass.run(mask, correctedMask, maskUniform);
			view.useFocusMask(correctedMask);
		} else view.useFocusMask(undefined);
	}

	/** Lens uniforms for a mask of `size`: the shown correction without vignetting; none when it is off. */
	function maskLens(size: [number, number]): { uniform: Uint8Array; madeFrom: string } | undefined {
		const profile = meta?.info.lensProfile;
		const lens = before ? compareEdit().lens : edit?.lens;
		if (!profile || !lens) return undefined;
		const uniform = packer.packLens(profile, { ...$state.snapshot(lens), vignetting: 0 }, sensorAspect(meta!.info), size, meta!.info.orientationFlip ?? 0);
		return uniform && { uniform, madeFrom: JSON.stringify([lens, profile.id]) };
	}

	/**
	 * A layer's mask in the frame being developed: a colour range's selection as it is, or — a gradient, or once
	 * it has brush strokes, or while one is being painted — painted at the proxy's size and lens-corrected.
	 * `undefined` while something it needs is loading (that redraws when it arrives) and for a layer on a mask the
	 * core doesn't make (docs/MODULES.md), which then weighs nothing.
	 */
	function layerTexture(i: number, m: MaskAdjustment): GPUTexture | undefined {
		if (!m.strokes?.length && !m.range && !m.edge && stroke?.layer !== i && m.mask !== GRADIENT) return m.mask === COLOR ? colorTexture(i, m) : m.mask === BRUSH ? undefined : maskTexture(m.mask);
		const entry = layerEntry(i, m);
		if (!entry) return undefined;
		const size: [number, number] = [entry.painted.width, entry.painted.height];
		const lens = maskLens(size);
		if (!lens) return entry.painted;
		const from = `${lens.madeFrom}:${entry.key}:${entry.version}`;
		if (entry.correctedFrom !== from) {
			entry.corrected ??= painter.mask(size, `layer ${i} corrected`);
			painter.correct(entry.painted, entry.corrected, lens.uniform);
			entry.correctedFrom = from;
		}
		return entry.corrected;
	}

	/**
	 * Haze and lens blur by distance (module `depth`) over what the lens pass made, for develop to read — when the
	 * edit shown has either, and the depth mask and the photo's airlight have arrived (asking for them if not).
	 * Without the module, or without either effect, develop reads what the lens pass made. Cheap to call on every
	 * develop: the pass only runs when the lens result, the settings or the depth mask changed.
	 */
	function depthEffects() {
		const shown = before ? compareEdit() : edit!;
		const base = lensOut ?? cleanOut ?? develop.proxy;
		const wanted = depthModule && ((shown.haze ?? 0) !== 0 || (shown.lensBlur?.amount ?? 0) > 0);
		if (wanted && !maskSet) loadMaskSet();
		if (wanted && !depthPass && !depthPassMaking && gpuDevice) {
			depthPassMaking = true;
			const device = gpuDevice;
			DepthPass.create(device)
				.then((pass) => {
					if (device === gpuDevice) depthPass = pass;
					schedule(true);
				})
				.finally(() => (depthPassMaking = false));
		}
		const airlight = maskSet?.airlight;
		const coarse = wanted && airlight && depthPass ? maskTexture(DEPTH) : undefined;
		// The map with the photo's own edges, so a blur's edge follows hair rather than the model's 518².
		// It depends on the photo and the map alone, so it is kept until one of them changes.
		let depth = coarse;
		if (coarse && base && depthPass) {
			if (refinedFrom?.base !== base || refinedFrom?.depth !== coarse) {
				refinedFrom = { base, depth: coarse, out: depthPass.refine(base, coarse, [base.width, base.height]) };
			}
			depth = refinedFrom.out;
		}
		const uniform = depth && base ? packer.packDepth($state.snapshot(shown), airlight!, [base.width, base.height]) : undefined;
		if (!uniform || !depth || !base || !depthPass) {
			depthMadeFrom = undefined;
			develop.setInput(lensOut ?? cleanOut);
			return;
		}
		const made = `${lensMadeFrom}|${uniform.join(',')}`;
		if (depthMadeFrom?.key === made && depthMadeFrom.base === base && depthMadeFrom.depth === depth) return;
		depthMadeFrom = { key: made, base, depth };
		develop.setInput(depthPass.run(base, depth, uniform));
	}

	/** A model's mask (module `masks`) once loaded; asked for, and drawn again when it lands, until then. */
	function maskTexture(name: string): GPUTexture | undefined {
		if (!maskLibrary || !modelMasks) return undefined;
		const t = maskLibrary.ready(name);
		if (!t) maskLibrary.load(name).then(() => schedule(true), () => {});
		return t;
	}

	// Which masks the photo has, once asked for ("ML-assisted masks") or needed to render the edit: a layer on a
	// model's mask, or a colour range kept to skin. A brush or a gradient never starts the models (the owner,
	// 2026-12-01: "no extra work wasted on a simple gradient mask"); depth effects ask for theirs (`depthEffects`).
	$effect(() => {
		if (maskLibraryReady && modelMasks && (maskSetAsked || usesModelMasks(edit?.masks))) loadMaskSet();
	});

	/** Asks the models for this photo's masks. */
	function askMaskSet() {
		maskSetAsked = true;
	}

	/**
	 * A model's mask chosen in Masks → Add: added at once when the models have made this photo's masks; otherwise
	 * they are asked for (once per photo) and it is added when they are ready. Another tap while it waits takes
	 * it back.
	 */
	function addModelMask(name: string) {
		if (maskSet?.available) return addMask(name);
		maskMissing = [];
		if (maskPending.includes(name)) {
			maskPending = maskPending.filter((n) => n !== name);
			return;
		}
		maskPending = [...maskPending, name];
		askMaskSet();
	}

	/** The masks chosen while the models worked, added now they have: those the photo has, in the order chosen. */
	function addPendingMasks(set: MaskSet) {
		if (!set.available || !maskPending.length) return;
		const chosen = maskPending;
		maskPending = [];
		maskMissing = chosen.filter((n) => !set.names.includes(n));
		for (const name of chosen) if (set.names.includes(name) && (edit?.masks?.length ?? 0) < 8) addMask(name);
	}

	/** "Refine edges": ViTMatte redraws the subject's edge, and the layers on the subject follow. */
	function refineEdges() {
		if (!maskLibrary || refining) return;
		refining = true;
		maskLibrary
			.refine()
			.then((set) => {
				maskSet = set;
				schedule(true);
			})
			.catch((e: unknown) => {
				if (maskSet) maskSet = { ...maskSet, failed: e instanceof Error ? e.message : String(e) };
			})
			.finally(() => (refining = false));
	}

	/** After a failure: ask the models again. Whatever was chosen and still waits is added when they answer. */
	function retryMasks() {
		maskSet = null;
	}

	/** Ask the worker which masks this photo has — the first time for a photo, that computes them. */
	function loadMaskSet() {
		if (!maskLibrary || maskSet || !modelMasks) return;
		maskLibrary.manifest(refineWithMasks()).then((set) => {
			maskSet = set;
			addPendingMasks(set);
			// Faces arrived: the eyes can be rated.
			if (set.faces.length) applyPeaking();
			schedule(true);
		});
	}

	/** A colour-range layer's selection (`$lib/color-range`), under the white balance of what is shown. */
	function colorTexture(i: number, m: MaskAdjustment): GPUTexture | undefined {
		if (!colorSelections || !shownUniform || !m.color) return undefined;
		return colorSelections.texture(i, $state.snapshot(m.color), shownUniform, shownBalance, () => schedule(true));
	}

	/** Layer `i` painted from its base and strokes, up to date unless a stroke is being drawn on it. */
	function layerEntry(i: number, m: MaskAdjustment) {
		const proxy = develop?.proxy;
		if (!proxy || !painter) return undefined;
		let base: GPUTexture | undefined;
		if (m.mask === GRADIENT) {
			if (!m.gradient) return undefined;
		} else if (m.mask === COLOR) {
			base = colorTexture(i, m);
			if (!base) return undefined;
		} else if (m.mask !== BRUSH) {
			base = maskTexture(m.mask);
			if (!base) return undefined;
		}
		let entry = layerTextures.get(i);
		if (!entry || entry.painted.width !== proxy.width || entry.painted.height !== proxy.height) {
			entry?.painted.destroy();
			entry?.corrected?.destroy();
			entry?.shape?.destroy();
			entry = { key: '', version: 0, painted: painter.mask([proxy.width, proxy.height], `layer ${i}`), correctedFrom: '' };
			layerTextures.set(i, entry);
		}
		const key = JSON.stringify([m.mask, m.range ?? null, m.edge ?? null, m.strokes ?? [], m.gradient ?? null, m.mask === COLOR ? [m.color ?? null, shownBalance] : null]);
		if (m.mask === GRADIENT && m.gradient) {
			// The shape is the base, drawn at the proxy's size whenever it moves.
			entry.shape ??= painter.mask([proxy.width, proxy.height], `layer ${i} shape`);
			if (entry.key !== key) painter.gradient(entry.shape, packer.gradientUniform($state.snapshot(m.gradient), [proxy.width, proxy.height]));
			base = entry.shape;
		}
		if (entry.key !== key && stroke?.layer !== i) {
			painter.paint(entry.painted, base, $state.snapshot(m.strokes) ?? [], rangeUniform(m.range));
			// The edge last, over the range and the strokes. (While a stroke is drawn it shows without the edge.)
			const plan = m.edge ? packer.edgePlan($state.snapshot(m.edge), [proxy.width, proxy.height]) : null;
			if (plan) painter.edge(entry.painted, plan);
			entry.key = key;
		}
		return entry;
	}

	/**
	 * Drop everything cached from a device that has gone away. The textures are not destroyed: the device took
	 * its memory with it, and each is derived from the proxy or strokes the edit still
	 * holds, so the next frame makes them again.
	 *
	 * The memos matter as much as the textures. `correctLens` returns early when nothing in
	 * the edit changed, so after a rebuild it would go on handing the new device views it rejects — which
	 * shows up as a frame that never arrives and no error anywhere, not as a failure.
	 */
	function forgetGpuCaches() {
		layerTextures.clear();
		corrected = undefined;
		lensOut = undefined;
		denoised = undefined;
		cleanOut = undefined;
		noiseMadeFrom = '';
		noiseFor = undefined;
		noiseSigma = undefined;
		correctedMask = undefined;
		lensMadeFrom = '';
		depthMadeFrom = undefined;
		refinedFrom = undefined;
	}

	function forgetLayers() {
		for (const e of layerTextures.values()) {
			e.painted.destroy();
			e.corrected?.destroy();
			e.shape?.destroy();
		}
		layerTextures.clear();
	}

	function addMask(name: string) {
		if (!edit) return;
		const m: MaskAdjustment = { mask: name, invert: false, amount: 100, exposure: 0, contrast: 0, saturation: 0, temperature: 0, tint: 0 };
		// A gradient starts where it is most often wanted: a linear one darkening the sky from the top, a radial
		// one on the middle of the frame.
		if (name === 'gradient-linear' || name === 'gradient-radial') {
			m.mask = GRADIENT;
			m.gradient = name === 'gradient-linear' ? { kind: 'linear', from: [0.5, 0.2], to: [0.5, 0.55] } : { kind: 'radial', centre: [0.5, 0.5], axes: [0.25, 0.18], angle: 0, feather: 50 };
		}
		// A colour range starts on skin tones, anywhere in the photo (`ColorRange::default`).
		if (name === COLOR) m.color = { hue: 55, width: 40, saturation: [8, 60], feather: 10 };
		edit.masks = [...(edit.masks ?? []), m];
		maskSelected = edit.masks.length - 1;
		maskShown = true;
		// A brush mask is nothing until it is painted.
		brush.mode = name === BRUSH ? 'paint' : 'off';
		changed();
		committed();
	}

	function removeMask(index: number) {
		if (!edit?.masks) return;
		const rest = edit.masks.filter((_, i) => i !== index);
		// No masks is no field at all: the edit then serializes exactly as one made before masks existed.
		if (rest.length) edit.masks = rest;
		else delete edit.masks;
		maskSelected = null;
		brush.mode = 'off';
		// Slots moved: what was painted for one now belongs to another.
		forgetLayers();
		changed();
		committed();
	}

	/** A field patched to `undefined` is removed, so the layer is stored without it. */
	function setMask(index: number, patch: Partial<MaskAdjustment>) {
		const layer = edit?.masks?.[index] as Record<string, unknown> | undefined;
		if (!layer) return;
		for (const [k, v] of Object.entries(patch)) {
			if (v === undefined) delete layer[k];
			else layer[k] = v;
		}
		changed();
	}

	// ---------- the brush

	/**
	 * The other way: a point of the photo before lens correction (0…1) → CSS pixels over the canvas, for a
	 * gradient's handles. There is no closed form through lens correction, crop and straighten, so it is
	 * solved — a few Newton steps on `screenToSource`, from where the point would be without them.
	 */
	function sourceToScreen(q: [number, number], _frame: number): { x: number; y: number } | null {
		if (!shownHere()) return null;
		const r = imageRect();
		let s = { x: r.x + q[0] * r.w, y: r.y + q[1] * r.h };
		for (let k = 0; k < 8; k++) {
			const f = screenToSource(s);
			const fx = screenToSource({ x: s.x + 1, y: s.y });
			const fy = screenToSource({ x: s.x, y: s.y + 1 });
			if (!f || !fx || !fy) return null;
			const e = [q[0] - f[0], q[1] - f[1]];
			if (Math.hypot(e[0], e[1]) < 1e-6) break;
			const [a, b, c, d] = [fx[0] - f[0], fy[0] - f[0], fx[1] - f[1], fy[1] - f[1]];
			const det = a * d - b * c;
			if (Math.abs(det) < 1e-15) return null;
			s = { x: s.x + (d * e[0] - b * e[1]) / det, y: s.y + (-c * e[0] + a * e[1]) / det };
		}
		return { x: s.x / devicePixelRatio, y: s.y / devicePixelRatio };
	}

	/** The proxy's size, which a gradient's axes are measured against; the markup passes `layoutTick`. */
	function proxySize(_frame: number): [number, number] | null {
		return lensSize();
	}

	/**
	 * The size the lens correction and the gradients are measured at: the proxy's, or without WebGPU the photo's
	 * (`fallbackLens` packs the correction for it). Only the proportions count.
	 */
	function lensSize(): [number, number] | null {
		const p = develop?.proxy;
		if (p) return [p.width, p.height];
		return fallback ? pictureSize() : null;
	}

	/** Something is on screen to point at: the GPU's output, or without WebGPU the server's picture. */
	const shownHere = () => (fallback ? previewOut !== null : !!develop?.output);

	/** A canvas pixel → the photo before lens correction (0…1), where strokes are stored. */
	function screenToSource(p: { x: number; y: number }): [number, number] | null {
		const size = lensSize();
		if (!size || !shownHere()) return null;
		const r = imageRect();
		const o: [number, number] = [(p.x - r.x) / r.w, (p.y - r.y) / r.h];
		const uv = project(displayFrame()?.frame.toPicture ?? [[1, 0, 0], [0, 1, 0], [0, 0, 1]], o);
		const q = sourcePoint(lensUniform, size[0], size[1], { x: uv[0], y: uv[1] });
		return [q.x, q.y];
	}

	/**
	 * The white balance eyedropper: the camera RGB around the tapped point (lens, straighten and crop undone,
	 * clipped pixels left out) becomes the neutral the temperature and tint are solved for.
	 */
	async function pickWhite(e: PointerEvent) {
		const p = screenToSource(px(e));
		if (!p || !(fallback || develop?.proxy) || !packer || !meta || p.some((v) => v < 0 || v > 1)) return;
		// What is under the tap: a square about 9 CSS pixels across at any zoom, in proxy pixels (at least 3 × 3
		// to average noise, at most 33 × 33 so a thin grey line still counts).
		const perCanvasPx = outputWidth() / imageRect().w;
		const radius = Math.min(16, Math.max(1, Math.round(4 * devicePixelRatio * perCanvasPx)));
		const rgb = await sampleSource(p, radius);
		// Stay armed when the spot is no good: the message asks for another one, so taking the tool away would
		// make that impossible without reaching for the button again.
		if (!rgb || rgb.some((v) => v <= 0)) {
			status = rgb ? 'That spot has no colour to balance. Pick a grey with some light in it.' : 'That spot is clipped. Pick a grey that isn\'t.';
			setTimeout(() => (status = ''), 3000);
			return;
		}
		pickingWhite = false;
		// On a negative, the neutral is what develop makes of the sample: inverted.
		const neutral = edit?.negative ? invertNegative(rgb, edit.negative) : rgb;
		const wb = packer.whiteFromNeutral(cameraColor(), neutral);
		const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, Math.round(v)));
		update((ed) => {
			ed.whiteBalance = { mode: 'custom', temperatureK: clamp(wb.temperatureK, 2000, 12000), tint: clamp(wb.tint, -150, 150) };
		});
		committed();
	}

	/**
	 * Turn a film negative on or off (module `film`). On, it starts from the clearest film in the frame as its base
	 * and a white balance that makes the inverted picture's mean grey (`startNegative`).
	 */
	async function setNegative(on: boolean) {
		if (!edit || !packer || !(fallback || develop)) return;
		if (!on) {
			pickingBase = false;
			update(takeNegativeOff);
			committed();
			return;
		}
		const { negative, mean } = startNegative(await sourcePixels(256));
		const wb = packer.whiteFromNeutral(cameraColor(), mean);
		const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, Math.round(v)));
		update((ed) => {
			ed.negative = negative;
			ed.whiteBalance = { mode: 'custom', temperatureK: clamp(wb.temperatureK, 2000, 12000), tint: clamp(wb.tint, -150, 150) };
		});
		committed();
	}

	/** The film-base eyedropper: the camera RGB around the tap becomes the negative's base. */
	async function pickBase(e: PointerEvent) {
		pickingBase = false;
		const p = screenToSource(px(e));
		if (!p || !(fallback || develop) || !edit?.negative || p.some((v) => v < 0 || v > 1)) return;
		const rgb = await sampleSource(p, 4);
		if (!rgb || rgb.some((v) => v <= 0)) return;
		update((ed) => {
			if (ed.negative) ed.negative.base = rgb;
		});
		committed();
	}

	/**
	 * Tap to focus (module `depth`): the depth mask's value under the tap (a 5 × 5 average) becomes the lens
	 * blur's focus distance. The mask is in the same frame `screenToSource` maps to: oriented, before lens
	 * correction.
	 */
	async function pickFocus(e: PointerEvent) {
		pickingFocus = false;
		const p = screenToSource(px(e));
		if (!p || !maskLibrary || p.some((v) => v < 0 || v > 1)) return;
		const depth = await maskLibrary.values(DEPTH);
		const [cx, cy] = [Math.round(p[0] * (depth.width - 1)), Math.round(p[1] * (depth.height - 1))];
		let [sum, n] = [0, 0];
		for (let y = Math.max(0, cy - 2); y <= Math.min(depth.height - 1, cy + 2); y++)
			for (let x = Math.max(0, cx - 2); x <= Math.min(depth.width - 1, cx + 2); x++) {
				sum += depth.data[y * depth.width + x];
				n++;
			}
		const focus = Math.round((sum / n / 255) * 100);
		update((ed) => {
			ed.lensBlur = { ...(ed.lensBlur ?? { amount: 50, focus, range: 10 }), focus };
		});
		committed();
	}

	/**
	 * The proxy's width of the output shown, in its pixels: the GPU's output, or without WebGPU the proxy WebGPU would
	 * have on this screen (`previewOut`), so a square read under a tap is as many pixels either way.
	 */
	function outputWidth(): number {
		if (fallback) return previewOut?.[0] ?? 1;
		return displayFrame()?.frame.size[0] ?? develop.output!.width;
	}

	/**
	 * A square of the photo as decoded (camera RGB, before white balance) around `at` (0…1, before lens correction),
	 * `radius` proxy pixels out, its clipped pixels left out: `DevelopPass.sampleSource`, or without WebGPU the same
	 * read by the server from the same proxy (`POST …/sample`). Null when every pixel there is clipped.
	 */
	async function sampleSource(at: [number, number], radius: number): Promise<[number, number, number] | null> {
		if (!fallback) return develop.sampleSource(at, radius);
		const r = await api(`/api/assets/${key}/sample`, {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ edit: before ? comparedOnServer() : $state.snapshot(edit!), colorSpace: display, longEdge: editingEdge(), at, radius, from: 'source' })
		});
		return ((await r.json()) as { rgb: [number, number, number] | null }).rgb;
	}

	/**
	 * The soft proof, when it is on, for the server to apply after develop as WebGPU's develop does (module `proof`):
	 * the options, which the server composes into the proof's table.
	 */
	function proofAsked(): { proof?: object } {
		const o = proofView.options;
		return hasModule(capabilities, 'proof') && proofView.on && o?.id ? { proof: $state.snapshot(o) } : {};
	}

	/** The proxy as decoded, box-averaged to at most `edge` a side: `DevelopPass.sourcePixels`, or the server's. */
	async function sourcePixels(edge: number): Promise<[number, number, number][]> {
		if (!fallback) return develop.sourcePixels(edge);
		const r = await api(`/api/assets/${key}/sample`, {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ edit: $state.snapshot(edit!), colorSpace: display, longEdge: editingEdge(), at: [0, 0], radius: edge, from: 'blocks' })
		});
		return ((await r.json()) as { blocks: [number, number, number][] }).blocks;
	}

	/**
	 * Without WebGPU, Measure read by the server from the version on `side` developed as WebGPU would develop it here
	 * (`POST …/sample`, `developed`): the probe, and how much of the output is at white and at black, counted at
	 * the same size. While Measure is open, or a probe is set.
	 */
	async function measureOnServer(side: 'edit' | 'before') {
		const mine = ++probeSeq[side];
		const r = await api(`/api/assets/${key}/sample`, {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ edit: side === 'before' ? comparedOnServer() : $state.snapshot(edit!), colorSpace: display, longEdge: editingEdge(), at: probePoint ?? [-1, -1], radius: PROBE_RADIUS, from: 'developed', ...proofAsked() })
		}).catch(() => null);
		const found = r?.ok ? ((await r.json()) as { rgb: [number, number, number] | null; max: number; clipping?: Clipping }) : null;
		if (mine !== probeSeq[side] || !found) return;
		const kept = measured[side];
		measured = {
			...measured,
			[side]: { label: sideLabel(side), clipping: found.clipping ?? kept?.clipping ?? null, probe: probePoint && found.rgb ? { rgb: found.rgb, max: found.max } : null }
		};
	}

	// ---------- measuring

	/** What the readout calls each side of the flip. */
	function sideLabel(side: 'edit' | 'before'): string {
		if (side === 'edit') return 'Edit';
		return compare?.label ?? (developed ? 'As saved' : 'As shot');
	}

	/** A canvas pixel → the picture's own frame (0…1), the frame the developed texture is in. */
	function screenToPicture(point: { x: number; y: number }): [number, number] | null {
		if (!shownHere()) return null;
		const r = imageRect();
		const o: [number, number] = [(point.x - r.x) / r.w, (point.y - r.y) / r.h];
		if (o.some((v) => v < 0 || v > 1)) return null;
		return project(displayFrame()?.frame.toPicture ?? [[1, 0, 0], [0, 1, 0], [0, 0, 1]], o);
	}

	/** The probe reads a square about this far out, in proxy pixels: enough to average a proxy's noise. */
	const PROBE_RADIUS = 4;

	function recordClipping(side: 'edit' | 'before', h: HistogramData) {
		const kept = measured[side];
		measured = {
			...measured,
			[side]: {
				label: sideLabel(side),
				clipping: { atWhite: h.clippedHigh, atBlack: h.clippedLow, counted: h.total },
				probe: probePoint ? (kept?.probe ?? null) : null
			}
		};
	}

	async function readProbe(side: 'edit' | 'before', at: [number, number]) {
		if (fallback) return measureOnServer(side);
		const mine = ++probeSeq[side];
		const probe = await develop.sampleDeveloped(at, PROBE_RADIUS);
		if (mine !== probeSeq[side]) return;
		const kept = measured[side];
		measured = { ...measured, [side]: { label: sideLabel(side), clipping: kept?.clipping ?? null, probe } };
	}

	/** The probe: the tapped place becomes the point both renderings are read at. */
	function pickProbe(e: PointerEvent) {
		probing = false;
		const p = screenToPicture(px(e));
		if (!p) return;
		probePoint = p;
		readProbe(before ? 'before' : 'edit', p);
	}

	function clearProbe() {
		probePoint = null;
		probeSeq.edit++;
		probeSeq.before++;
		measured = {
			edit: measured.edit && { ...measured.edit, probe: null },
			before: measured.before && { ...measured.before, probe: null }
		};
	}

	/** The rendering on screen first, then the other side's once it has been seen. */
	const readings = $derived(
		[before ? measured.before : measured.edit, before ? measured.edit : measured.before].filter((r): r is Reading => !!r)
	);

	/**
	 * The proxy's size: the GPU's, or without WebGPU the one WebGPU would have on this screen (`editingEdge`), which a
	 * stroke's spacing and simplifying are measured in, so a stroke is saved alike either way.
	 */
	function proxyDims(): [number, number] | null {
		const proxy = develop?.proxy;
		if (proxy) return [proxy.width, proxy.height];
		const size = fallback ? pictureSize() : null;
		if (!size) return null;
		const k = Math.min(1, editingEdge() / Math.max(size[0], size[1]));
		return [Math.max(1, Math.round(size[0] * k)), Math.max(1, Math.round(size[1] * k))];
	}

	/** The brush's radius in proxy pixels, and on screen in CSS pixels. */
	function brushRadius() {
		const proxy = proxyDims();
		if (!proxy || !shownHere()) return { px: 0, css: 0 };
		const px = brushStroke(brush).radius * Math.max(proxy[0], proxy[1]);
		const r = imageRect();
		return { px, css: (px * (r.w / outputWidth())) / devicePixelRatio };
	}

	function startStroke(e: PointerEvent) {
		const i = maskSelected;
		const m = i !== null ? edit?.masks?.[i] : undefined;
		const p = screenToSource(px(e));
		// Without WebGPU the stroke is collected and drawn over the picture as it goes; the server renders it once it ends.
		if (fallback) {
			if (i === null || !m || !p) return;
			const settings = brushStroke(brush);
			stroke = { pointerId: e.pointerId, layer: i, settings, points: [p], drawn: 0 };
			strokeLine = { points: [{ x: e.offsetX, y: e.offsetY }], r: brushRadius().css, erase: settings.erase, feather: settings.feather, flow: settings.flow };
			return;
		}
		if (i === null || !m || !p || !edit?.masks || !develop.output) return;
		// Whatever is waiting to be developed first, so both renders below start from the edit as it is.
		if (developDirty) draw();
		// The layer's mask painted from its strokes so far — before the stroke is live, which holds repainting.
		const entry = layerEntry(i, m);
		if (!entry) return;
		const settings = brushStroke(brush);
		stroke = { pointerId: e.pointerId, layer: i, settings, points: [p], drawn: 0 };
		// And lens-corrected, as it renders now: the stroke draws onto both.
		layerTexture(i, m);
		// Without the layer (its amount at 0), and with it at full weight everywhere: an empty mask, inverted.
		const textures = edit.masks.map((l, j) => layerTexture(j, l));
		const packed = repack();
		const layerTone = 32 + i * 192 + 16;
		const without = packed.masks.slice();
		new DataView(without.buffer).setFloat32(layerTone + 8, 0, true);
		const within = packed.masks.slice();
		new DataView(within.buffer).setFloat32(layerTone + 12, 1, true);
		preview = { without: develop.variantTarget('without the layer'), within: develop.variantTarget('with the layer'), invert: m.invert };
		develop.renderVariant(preview.without, without, textures);
		develop.renderVariant(preview.within, within, textures.map((t, j) => (j === i ? undefined : t)));
		painter.begin(entry.painted, { ...settings, points: [] });
		schedule();
	}

	function extendStroke(e: PointerEvent) {
		const dims = proxyDims();
		if (!stroke || !dims) return;
		const proxy = { width: dims[0], height: dims[1] };
		// Spaced at a fraction of the radius: smooth curves, without a point per pixel moved.
		const spacing = Math.max(1, 0.15 * stroke.settings.radius * Math.max(proxy.width, proxy.height));
		let last = stroke.points[stroke.points.length - 1];
		for (const ev of e.getCoalescedEvents?.() ?? [e]) {
			strokeLine?.points.push({ x: ev.offsetX, y: ev.offsetY });
			const p = screenToSource(px(ev));
			if (!p || Math.hypot((p[0] - last[0]) * proxy.width, (p[1] - last[1]) * proxy.height) < spacing) continue;
			stroke.points.push(p);
			last = p;
		}
		if (stroke.points.length > stroke.drawn && !fallback) schedule();
	}

	/**
	 * Draw what the stroke gained since the last frame: onto the mask, through the lens correction and into
	 * the picture — each only over the area the stroke has covered.
	 */
	function drawStroke() {
		const s = stroke!;
		const entry = layerTextures.get(s.layer);
		if (!entry || s.points.length === s.drawn) return;
		const fresh = s.points.slice(s.drawn);
		painter.extend(fresh, s.drawn ? s.points[s.drawn - 1] : undefined);
		s.drawn = s.points.length;
		const box = painter.liveBox;
		if (!box) return;
		const [w, h] = [entry.painted.width, entry.painted.height];
		let mask = entry.painted;
		let area = box;
		const lens = maskLens([w, h]);
		if (lens && entry.corrected) {
			// The box in the corrected picture: where its edges' points land, with a margin for the curve between.
			const xs = [box[0], (box[0] + box[2]) / 2, box[2]];
			const ys = [box[1], (box[1] + box[3]) / 2, box[3]];
			const pts = xs.flatMap((x) => ys.map((y) => correctedPoint(lensUniform, w, h, { x: x / w, y: y / h })));
			const margin = 4 + 0.005 * Math.max(w, h);
			area = [Math.min(...pts.map((p) => p.x)) * w - margin, Math.min(...pts.map((p) => p.y)) * h - margin, Math.max(...pts.map((p) => p.x)) * w + margin, Math.max(...pts.map((p) => p.y)) * h + margin];
			painter.correct(entry.painted, entry.corrected, lens.uniform, area);
			mask = entry.corrected;
		}
		painter.blend(preview!.without, preview!.within, mask, preview!.invert, develop.output!, area);
	}

	function endPreview() {
		preview?.without.destroy();
		preview?.within.destroy();
		preview = null;
	}

	/** The stroke into the edit, simplified and rounded: a few dozen points, not one per pointer event. */
	function endStroke() {
		const dims = proxyDims();
		const proxy = dims && { width: dims[0], height: dims[1] };
		const s = stroke;
		if (s && s.drawn < s.points.length && preview) drawStroke();
		stroke = null;
		if (!fallback) {
			painter.end();
			endPreview();
		}
		const m = s && edit?.masks?.[s.layer];
		if (!s || !m || !proxy) return;
		const radiusPx = s.settings.radius * Math.max(proxy.width, proxy.height);
		const round = (v: number) => Math.round(v * 1e4) / 1e4;
		const inPx = s.points.map(([x, y]) => [x * proxy.width, y * proxy.height] as [number, number]);
		const points = simplify(inPx, Math.max(0.5, radiusPx * 0.1)).map(([x, y]) => [round(x / proxy.width), round(y / proxy.height)] as [number, number]);
		const saved = { erase: s.settings.erase, radius: round(s.settings.radius), feather: round(s.settings.feather), flow: round(s.settings.flow), points };
		if (strokeLine) strokeLine.saved = ++strokesSaved;
		setMask(s.layer, { strokes: [...($state.snapshot(m.strokes) ?? []), saved] });
		committed();
	}

	/** A second finger arrived: that was a pinch, not a stroke. */
	function cancelStroke() {
		if (!stroke) return;
		if (fallback) {
			stroke = null;
			strokeLine = null;
			return;
		}
		const entry = layerTextures.get(stroke.layer);
		painter.cancel();
		stroke = null;
		endPreview();
		if (entry) entry.version++;
		schedule(true);
	}

	function moveBrushCursor(e: PointerEvent) {
		brushCursor = painting ? { x: e.offsetX, y: e.offsetY, r: brushRadius().css } : null;
	}

	/** The AF point where it sits in the picture on screen — moved by the lens correction when one is on. */
	function afPoint() {
		const p = meta?.info.afPoint;
		const size = lensSize();
		return p && size ? correctedPoint(lensUniform, size[0], size[1], p) : p;
	}

	/**
	 * Where what is shown sits on the canvas, in canvas pixels, at the current zoom and pan — the edit's output,
	 * or the whole picture in the crop tool; `fit` is its scale at zoom 1. Without WebGPU, the server's JPEG, placed alike.
	 */
	function imageRect() {
		if (fallback) return placeOnCanvas(previewOut ?? [1, 1], [canvas.width, canvas.height], viewport);
		const out = displayFrame()?.frame.size ?? [develop.output!.width, develop.output!.height];
		return placeOnCanvas(out, [canvas.width, canvas.height], viewport);
	}

	/** `imageRect` in CSS pixels, for overlays. The markup passes `layoutTick` so it asks again each frame. */
	function overlayRect(_frame: number) {
		const r = imageRect();
		return { x: r.x / devicePixelRatio, y: r.y / devicePixelRatio, w: r.w / devicePixelRatio, h: r.h / devicePixelRatio };
	}

	/** A point of the picture (0…1, lens-corrected) → CSS pixels over the canvas, or null off-screen/absent. */
	function imageToScreen(point: { x: number; y: number } | null | undefined): { x: number; y: number } | null {
		if (!point || !shownHere()) return null;
		const shown = displayFrame();
		const [u, v] = shown ? project(shown.frame.fromPicture, [point.x, point.y]) : [point.x, point.y];
		if (u < 0 || v < 0 || u > 1 || v > 1) return null;
		const r = imageRect();
		const px = r.x + u * r.w;
		const py = r.y + v * r.h;
		if (px < 0 || py < 0 || px > canvas.width || py > canvas.height) return null;
		return { x: px / devicePixelRatio, y: py / devicePixelRatio };
	}

	/** A point of the picture → where it is in the edit's output, which is what the loupe is centred in. */
	function toOutput(p: { x: number; y: number }): [number, number] {
		const out = outputGeometry(edit?.geometry);
		return out ? project(out.fromPicture, [p.x, p.y]) : [p.x, p.y];
	}

	/** Move the loupe to the AF point and make sure it's visible. */
	function jumpToAfPoint() {
		const point = afPoint();
		if (!point) return;
		loupeCenter = toOutput(point);
		section = 'detail';
		detailOpen = true;
	}

	// ---------- without WebGPU: the server's renders, placed and zoomed here

	// Without WebGPU, an overlay switched on or off is a new preview from the server.
	$effect(() => {
		void [clipHigh, clipLow, peaking, clean, maskSelected, maskShown, brush.mode, proofView.on, proofView.options];
		if (fallback) untrack(() => renderPreview());
	});
	// And peaking with the model masks rates the eyes (`applyPeaking`), once the faces are known.
	$effect(() => {
		void [peaking, maskSet];
		if (fallback && peaking && maskSet?.faces?.length) untrack(() => applyPeaking());
	});

	/** Peaking on the subject alone, painted by the server (`tonality_worker::overlays::PEAK_SUBJECT`). */
	const PEAK_SUBJECT = 32;

	/**
	 * The proxy's long edge with WebGPU on this screen, as `start` asks for it: what 100 % is measured against,
	 * without WebGPU as with it.
	 */
	function editingEdge(limit = Infinity): number {
		const phone = matchMedia('(pointer: coarse)').matches;
		const wanted = Math.round(Math.max(innerWidth, innerHeight) * devicePixelRatio * 1.25);
		return Math.min(wanted, limit, phone ? 2560 : 4096);
	}

	/** The long edge of the whole picture asked for: the screen's, as it always was. */
	const screenEdge = () => Math.round(Math.min(Math.max(innerWidth, innerHeight) * devicePixelRatio, 2560));

	/**
	 * What a preview of the shown version is asked for, without its size or region, and the output it is placed as.
	 * `compared` is the split's other side: the compared version framed as the edit is, as the view pass frames it.
	 */
	function previewRequest(compared = false) {
		const shownEdit: EditParams = compared ? { ...comparedOnServer(), geometry: $state.snapshot(edit!.geometry) } : before ? comparedOnServer() : $state.snapshot(edit!);
		if (!shownEdit.geometry) delete shownEdit.geometry;
		// The crop tool shows the whole straightened picture, the crop drawn over it here.
		const size = pictureSize();
		if (cropping && !before && size) shownEdit.geometry = cropView(shownEdit.geometry ?? NO_GEOMETRY, size);
		const shown = displayFrame()?.frame.size ?? size ?? [1, 1];
		const k = size ? editingEdge() / Math.max(size[0], size[1]) : 1;
		const mask = !compared && !cropping && shownMask() ? maskSelected! : undefined;
		return {
			body: {
				edit: shownEdit,
				colorSpace: display,
				// Painted in by the server, as the view pass would draw them; none while cropping. The mask shown is the
				// edit's layer, on the edit's side only.
				overlays: cropping || clean ? 0 : (clipHigh ? CLIP_HIGHS : 0) | (clipLow ? CLIP_LOWS : 0) | (peaking ? PEAKING : 0) | (peaking && peakSubject && maskSet?.names.includes('subject') ? PEAK_SUBJECT : 0) | (mask !== undefined ? SHOW_MASK : 0),
				...(mask !== undefined ? { mask } : {}),
				...proofAsked()
			},
			out: [shown[0] * k, shown[1] * k] as [number, number]
		};
	}

	/**
	 * The last few renders, by what they were asked: flipping to the compared version and back, or undoing a step,
	 * shows one again at once instead of asking the server again.
	 */
	const renders = new Map<string, { url: string; histogram: HistogramData | null }>();
	async function fetchRender(body: object): Promise<{ url: string; histogram: HistogramData | null }> {
		const asked = JSON.stringify(body);
		const kept = renders.get(asked);
		if (kept) {
			renders.delete(asked);
			renders.set(asked, kept);
			return kept;
		}
		const r = await api(`/api/assets/${key}/preview`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: asked });
		// The server's histogram (`x-histogram`: `histogram.wgsl`'s 1,026 counts, base64), as the GPU pass reports one.
		const made = { histogram: histogramFromHeader(r.headers.get('x-histogram')), url: URL.createObjectURL(await r.blob()) };
		renders.set(asked, made);
		for (const [k, old] of renders) {
			if (renders.size <= 8) break;
			if (old.url === previewUrl || old.url === splitUrl || old.url === tile?.url) continue;
			renders.delete(k);
			URL.revokeObjectURL(old.url);
		}
		return made;
	}

	/**
	 * Ask the server for the shown version, developed. Only ever one request in flight: a change arriving while one
	 * runs is served by another round after it, with the edit as it then is, so a drag can't queue a render per move.
	 */
	async function renderPreview() {
		if (!edit || !meta) return;
		if (previewBusy) {
			previewPending = true;
			return;
		}
		previewBusy = true;
		try {
			do {
				previewPending = false;
				const askedStrokes = strokesSaved;
				const asked = previewRequest();
				const made = await fetchRender({ ...asked.body, longEdge: screenEdge() });
				const side = before ? 'before' : 'edit';
				if (made.histogram) {
					histogram = made.histogram;
					recordClipping(side, made.histogram);
				}
				// Measure read again in the version as it now is, as each develop does with WebGPU.
				if (probePoint || measureOpen) measureOnServer(side);
				// The split's other side, which a slider moving leaves as it was: from the renders kept, mostly.
				splitUrl = split && !before ? (await fetchRender({ ...previewRequest(true).body, longEdge: screenEdge() })).url : null;
				previewUrl = made.url;
				// The stroke drawn as it went gives way to the server's render of it, once one has it.
				if (strokeLine?.saved !== undefined && strokeLine.saved <= askedStrokes) strokeLine = null;
				previewOut = asked.out;
				previewKey = JSON.stringify(asked.body);
				schedule();
			} while (previewPending);
		} catch (e) {
			error = sentence(e);
		} finally {
			previewBusy = false;
		}
	}

	/** A change being made (a slider dragged, a key held): a new preview once it has paused for a moment. */
	let liveTimer: ReturnType<typeof setTimeout> | undefined;
	function livePreview() {
		clearTimeout(liveTimer);
		liveTimer = setTimeout(() => renderPreview(), 40);
	}

	/** The lens correction packed for the photo's size, so the AF point and a gradient's handles sit where it moves them. */
	let fallbackLensFrom = '';
	function fallbackLens() {
		const size = pictureSize();
		const profile = meta?.info.lensProfile;
		const lens = (before ? compareEdit() : edit)?.lens;
		const from = JSON.stringify([lens, size, profile?.id]);
		if (from === fallbackLensFrom) return;
		fallbackLensFrom = from;
		lensUniform = size && profile && lens ? packer.packLens(profile, $state.snapshot(lens), sensorAspect(meta!.info), size, meta!.info.orientationFlip ?? 0) : undefined;
	}

	/** Each frame without WebGPU: the server's picture placed as the view pass would draw it, and what sits over it. */
	function placeFallback() {
		if (!previewOut) return;
		fallbackLens();
		const r = imageRect();
		const k = 1 / devicePixelRatio;
		fallbackPlace = { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k };
		zoomPercent = viewport.zoom > 1.001 ? Math.round(r.fit * viewport.zoom * 100) : 0;
		markerPos = cropping || clean ? null : imageToScreen(afPoint());
		placeEyes();
		spotMarks = !cropping && !clean && (section === 'retouch' || retouchTool !== 'off') ? markSpots() : [];
		layoutTick++;
		placeCamera();
		clearTimeout(tileTimer);
		tileTimer = setTimeout(renderTile, 200);
	}

	/** The tile is of the preview on screen (same edit, same overlays), so it never sits over an older or newer one. */
	const tileShown = $derived(fallback && !!tile && !!previewUrl && tile.key === previewKey);

	/**
	 * Zoomed in without WebGPU, the part on screen rendered at the size it is shown, once zoom, pan and the edit have
	 * stopped for a moment; out at fit again, the tile goes.
	 */
	async function renderTile() {
		if (!fallback || !previewOut || !edit || previewBusy || previewPending) return;
		const r = imageRect();
		const edge = cropping ? 0 : sharpEdge(Math.max(r.w, r.h), screenEdge());
		if (!edge) {
			tile = null;
			return;
		}
		const { seen, wanted } = visibleRegion(r, [canvas.width, canvas.height]);
		if (tile && tile.key === previewKey && tile.edge === edge && holds(tile.region, seen)) return;
		if (tileBusy) {
			tileAgain = true;
			return;
		}
		tileBusy = true;
		try {
			const asked = previewKey;
			const made = await fetchRender({ ...JSON.parse(asked), longEdge: edge, region: wanted });
			// The preview moved on while this was made: it is the next round's to ask again.
			if (asked === previewKey) tile = { url: made.url, region: wanted, edge, key: asked };
		} catch {
			// The whole picture is still there, only softer.
		} finally {
			tileBusy = false;
		}
		if (tileAgain) {
			tileAgain = false;
			renderTile();
		}
	}

	// The eyedropper belongs to the White balance section: leaving it on a phone puts the eyedropper away.
	$effect(() => {
		if (!wide && section !== 'wb') pickingWhite = false;
		if (!wide && section !== 'depth') pickingFocus = false;
		if (!wide) probing = false;
	});

	// The history loads when it's first looked at, not with every photo.
	$effect(() => {
		if ((section === 'history' || wide) && edit && !session.versions) session.loadVersions();
	});

	/** The proxy asked for last: with the tone map the photo's file carries or without it, and at what size. */
	let proxyToneMap = true;
	let proxyEdge = 0;
	let proxySeq = 0;

	/** Whether `e` has the file's own tone map: only a file that carries one (Apple's ProRAW) has two proxies. */
	function toneMapFor(e: EditParams | null | undefined): boolean {
		return !meta?.info.cameraToneMap || !e || !packerReady || packer.cameraToneMap(e);
	}

	async function loadProxy(longEdge: number) {
		const toneMap = toneMapFor(edit);
		const plain = toneMap ? '' : '&camera_tone_map=false';
		const seq = ++proxySeq;
		proxyToneMap = toneMap;
		proxyEdge = longEdge;
		const [proxyResp, focusResp] = await Promise.all([api(`/api/assets/${key}/proxy?long_edge=${longEdge}${plain}`), api(`/api/assets/${key}/focus?edge=${longEdge}${plain}`)]);
		// The switch moved again while this one loaded: the later load is the one to show.
		if (seq !== proxySeq) return;
		const w = Number(proxyResp.headers.get('x-width'));
		const h = Number(proxyResp.headers.get('x-height'));
		useSource(w, h, await proxyResp.arrayBuffer());
		useFocusMask(await focusResp.arrayBuffer());
		schedule(true);
	}

	// The file's own tone map turned on or off, by its switch, Undo or a version from History: it is part of the
	// decode, as the specification places it, so the server's other proxy replaces this one (DESIGN.md §5).
	$effect(() => {
		if (!proxyLoaded || onDevice || fallback || !meta?.info.cameraToneMap) return;
		if (toneMapFor(edit) === proxyToneMap) return;
		status = 'Loading preview…';
		loadProxy(proxyEdge)
			.then(() => (status = ''))
			.catch((e) => (error = sentence(e)));
	});

	/**
	 * Give the develop pass its source, keeping the bytes. A lost device is then rebuilt from what is already
	 * here rather than fetching a 35 MB proxy again or decoding the original a second time — which is the whole
	 * difference between recovering and asking for a reload (the pipeline review, §6).
	 */
	function useSource(width: number, height: number, f16: ArrayBuffer | ArrayBufferView) {
		gpuSource = { width, height, f16 };
		develop.setSource(width, height, f16);
		proxyLoaded = true;
	}

	/** The focus mask the view peaks with. */
	async function useFocusMask(png: ArrayBuffer) {
		focusMaskBytes = png;
		if (modelMasks)
			decodeFocus(png)
				.then((g) => {
					focusGrey = g;
					applyPeaking();
				})
				.catch(() => {});
		await view.loadFocusMask(png);
		// The lens pass corrects the mask: make it run again.
		lensMadeFrom = '';
		schedule(true);
	}

	/**
	 * With the model masks (module `masks`): the focus mask weighted by the subject mask when Subject is on, and the
	 * eyes rated from the photo's own (an eye is sharp or not whatever else is).
	 */
	async function applyPeaking() {
		// Without WebGPU the server weighs the focus mask by the subject's (`PEAK_SUBJECT`); the eyes are rated here
		// from the focus mask WebGPU would peak with, at the same size.
		if (fallback) {
			if (!focusGrey && peaking) {
				const edge = editingEdge();
				focusGrey = await decodeFocus(await (await api(`/api/assets/${key}/focus?edge=${edge}${toneMapFor(edit) ? '' : '&camera_tone_map=false'}`)).blob()).catch(() => null);
			}
			eyes = focusGrey && maskSet?.faces?.length ? rateEyes(focusGrey, maskSet.faces) : [];
			renderPreview();
			return;
		}
		if (!focusGrey || !focusMaskBytes) return;
		eyes = maskSet?.faces?.length ? rateEyes(focusGrey, maskSet.faces) : [];
		if (peakSubject && maskSet?.names.includes('subject') && maskLibrary) {
			try {
				view.setFocusMaskPixels(weighByMask(focusGrey, await decodeFocus(await (await api(`/api/assets/${key}/masks/subject`)).blob())));
			} catch {
				await view.loadFocusMask(focusMaskBytes);
			}
		} else await view.loadFocusMask(focusMaskBytes);
		lensMadeFrom = '';
		schedule(true);
	}

	/**
	 * On a phone that still holds the original — it was imported from here — develop the proxy here instead of
	 * downloading it (a 2,560-pixel proxy is some 35 MB over the network, and the server may not decode every
	 * format the phone does). False, and the server's proxy is used as before, wherever it can't: no copy on the
	 * device, a format the device can't decode, or `?server` in the address. `?device` asks for it on a desktop.
	 */
	async function developHere(device: GPUDevice, edge: number, phone: boolean): Promise<boolean> {
		const q = url().searchParams;
		if (q.has('server') || !(phone || q.has('device'))) return false;
		const original = await originalFile(key).catch(() => null);
		if (!original) return false;
		status = 'Developing on this device…';
		const local = await developOnDevice(device, original, packer, edge).catch((e) => `it failed (${e instanceof Error ? e.message : e})`);
		if (typeof local === 'string') {
			console.info(`Not developed on this device, so the server develops it: ${local}.`);
			return false;
		}
		if (local.camera) {
			deviceColor = local.camera;
			const asShot = packer.pack(defaults, cameraColor(), meta!.info.sourceKind ?? 'raw', display);
			asShotWb = { temperatureK: asShot.temperatureK, tint: asShot.tint };
		}
		useSource(local.proxy.width, local.proxy.height, local.proxy.f16);
		proxyLoaded = true;
		onDevice = true;
		status = '';
		// For tests and for looking: `?inspect` leaves the proxy and its colour model on the window.
		if (q.has('inspect')) Object.assign(window, { __sidecarInspect: { proxy: local.proxy, camera: local.rawColor ?? cameraColor(), info: local.raw, space: local.space } });
		schedule(true);
		// Focus peaking's mask is the server's to compute; it arrives when it does, and nothing waits for it.
		api(`/api/assets/${key}/focus?edge=${edge}`)
			.then((r) => r.arrayBuffer())
			.then((b) => useFocusMask(b))
			.catch(() => {});
		return true;
	}

	/**
	 * Every GPU pass, built against `device`, and the watch for that device being lost. Separate from `start`
	 * because it is run again on recovery.
	 */
	async function buildPasses(device: GPUDevice) {
		[develop, view, hist, lensPass, painter] = await Promise.all([
			DevelopPass.create(device),
			ViewPass.create(device, canvas, display === 'display-p3'),
			HistogramPass.create(device),
			LensPass.create(device),
			MaskPainter.create(device)
		]);
		// Without it the preview shows no noise reduction, as before; the loupe and the export still do.
		denoisePass = await DenoisePass.create(device).catch((e) => {
			console.warn('no noise reduction in the preview:', e);
			return undefined;
		});
		// The depth pass (module `depth`) is made again on this device when an edit next asks for it.
		gpuDevice = device;
		depthPass = undefined;
		colorSelections = new ColorSelections(device, key, packer);
		maskLibrary?.destroy();
		maskLibrary = new MaskLibrary(device, key);
		maskLibraryReady = true;
		// For tests and for looking, as `?inspect` already leaves the proxy on the window: a real device loss
		// followed by the real recovery. Destroying it invalidates every pipeline and texture built above, so
		// what runs afterwards is the rebuild and nothing else.
		if (url().searchParams.has('inspect')) {
			Object.assign(window, {
				__sidecarGpu: {
					device,
					lose: () => {
						device.destroy();
						return recoverDevice('test');
					}
				}
			});
		}
		device.lost.then((info) => {
			// `destroyed` is this page taking the device down itself; anything else is the browser doing it.
			if (info.reason === 'destroyed' || recovering) return;
			void recoverDevice(info.reason || 'unknown');
		});
	}

	/**
	 * Rebuild after the browser takes the GPU device away, instead of asking for a reload. iOS drops the device
	 * when Safari is backgrounded, which made a phone session cost a reload every time one answered a message.
	 * The proxy bytes are still here (`useSource`), so this is a few pipelines and an upload, not a fetch or a
	 * decode. A device lost while the page is hidden is rebuilt when it comes back: asking for one while
	 * backgrounded is how iOS loses it again.
	 */
	async function recoverDevice(why: string) {
		const giveUp = (detail: string) =>
			(error = `The GPU was reset (${detail}). Reload to continue — your edits are kept as a draft.`);
		if (recovering || !gpuSource) return giveUp(why);
		recovering = true;
		try {
			if (document.visibilityState === 'hidden') {
				await new Promise<void>((resolve) => {
					const back = () => {
						if (document.visibilityState !== 'visible') return;
						document.removeEventListener('visibilitychange', back);
						resolve();
					};
					document.addEventListener('visibilitychange', back);
				});
			}
			status = 'The GPU was reset; rebuilding…';
			const device = await requestDevice();
			if (!device) throw new Error('no device');
			forgetGpuCaches();
			await buildPasses(device);
			useSource(gpuSource.width, gpuSource.height, gpuSource.f16);
			if (focusMaskBytes) await useFocusMask(focusMaskBytes);
			status = '';
			error = '';
			schedule(true);
		} catch (e) {
			giveUp(`${why}; rebuilding it failed: ${e instanceof Error ? e.message : e}`);
			status = '';
		} finally {
			recovering = false;
		}
	}

	async function start() {
		document.documentElement.dataset.picture = 'opening';
		api('/api/capabilities')
			.then((r) => r.json())
			.then((c) => {
				capabilities = c;
				// A section the worker can't run, left open from another photo, gives way to Light.
				if (!offered(section)) section = 'light';
			})
			.catch(() => {});
		try {
			const [metaResp, stateResp] = await Promise.all([api(`/api/assets/${key}/meta`), api(`/api/assets/${editKey}/edit`)]);
			meta = await metaResp.json();
			const state: EditState = await stateResp.json();
			// A browser without WebGPU still edits: the server runs the develop pass instead. Logged, not
			// swallowed silently: "no WebGPU" in the UI can mean navigator.gpu is missing, requestAdapter()
			// found no adapter, or requestDevice() itself rejected, and only the console message says which.
			const [device, p] = await Promise.all([
				requestDevice().catch((e) => {
					console.error('WebGPU unavailable, falling back to server-rendered preview:', e);
					return null;
				}),
				ColorPacker.load(),
			]);
			fallback = device === null;
			packer = p;
			packerReady = true;
			defaults = packer.defaultEdit();
			const asShot = packer.pack(defaults, meta!.info.color, meta!.info.sourceKind ?? 'raw', display);
			asShotWb = { temperatureK: asShot.temperatureK, tint: asShot.tint };
			await session.begin(state, meta!.info.lensProfile, meta!.info.exposureIntent, meta!.info.userCrop);
			// Saved on another device while open here: shown as it lands (`$lib/events`, where the server's
			// capabilities name a stream). Stopped as the page's canvas goes (`mount`).
			if (hasEvents(capabilities)) session.listen();
			const prefs = await settings();
			display = prefs.outputSpace;
			displaySpace = display;
			clipHigh = prefs.clipHighlights;
			clipLow = prefs.clipShadows;
			if (!device) {
				// The model masks' manifest and values come all the same, for the masks panel, the eyes and tap to focus.
				maskLibrary = new MaskLibrary(null, key);
				maskLibraryReady = true;
				status = 'Rendering on the server…';
				await renderPreview();
				status = '';
				return;
			}
			await buildPasses(device);
			const phone = matchMedia('(pointer: coarse)').matches;
			histStride = phone ? 2 : 1;
			const edge = editingEdge(device.limits.maxTextureDimension2D);
			if (await developHere(device, edge, phone)) return;
			status = 'Loading preview…';
			await loadProxy(768);
			status = '';
			await loadProxy(edge);
		} catch (e) {
			error = sentence(e);
		}
	}

	// ---------- the phone's panel: its height, set by holding its handle and then dragging
	const SHEET_KEY = 'tonality.sheetVh';
	const SHEET_MIN = 22;
	/** The panel's height on a phone at first: under a third of the screen, so the photo keeps well over half of it
	 *  (the owner, 2026-12-01: the photo felt cramped). Four slider rows at 56 px fit (docs/STYLE.md). A height the
	 *  person chose is remembered on the device. */
	const SHEET_DEFAULT = 30;
	/** What a tap on the handle steps through. */
	const SHEET_STEPS = [30, 50, 70];
	const SHEET_MAX = 85;
	let sheet = $state<{ vh: number | null; armed: boolean }>({ vh: null, armed: false });
	try {
		const v = Number(localStorage.getItem(SHEET_KEY));
		if (v >= SHEET_MIN && v <= SHEET_MAX) sheet.vh = v;
	} catch {
		// No storage: the panel keeps its usual height.
	}
	let sheetHold: ReturnType<typeof setTimeout> | undefined;

	// ---------- the desktop sidebar: which sections are open, as each person last left them
	const OPEN_KEY = 'tonality.openSections';
	const openSections = (() => {
		try {
			const v = JSON.parse(localStorage.getItem(OPEN_KEY) ?? 'null');
			if (Array.isArray(v)) return new Set<Section>(v);
		} catch {
			// Nothing remembered: the defaults.
		}
		return new Set<Section>(['wb', 'light']);
	})();
	function rememberOpen(id: Section, open: boolean) {
		// Crop and Detail open themselves from shortcuts and taps; only a person's own choice is remembered.
		if (id === 'crop') return;
		if (open) openSections.add(id);
		else openSections.delete(id);
		try {
			localStorage.setItem(OPEN_KEY, JSON.stringify([...openSections]));
		} catch {
			// Remembered for this page only.
		}
	}

	// ---------- the tool last chosen in each group, per device: a group reopens on it (docs/UX-REVIEW-2.md)
	const LAST_KEY = 'tonality.lastTools';
	const lastTools: Partial<Record<GroupId, Section>> = (() => {
		try {
			const v = JSON.parse(localStorage.getItem(LAST_KEY) ?? 'null');
			if (v && typeof v === 'object' && !Array.isArray(v)) return v;
		} catch {
			// Nothing remembered: each group opens on its first tool.
		}
		return {};
	})();
	/** A tool a person chose: the one its group opens on next time, on the phone's strip and the desktop's panel. */
	function rememberTool(id: Section) {
		const g = groupOf(id);
		if (g.tools.length < 2 || lastTools[g.id] === id) return;
		lastTools[g.id] = id;
		try {
			localStorage.setItem(LAST_KEY, JSON.stringify(lastTools));
		} catch {
			// Remembered for this page only.
		}
	}
	/** The tool a group opens on: the one last chosen in it, if this server still offers it, else its first. */
	function toolFor(g: Group): Section {
		const t = lastTools[g.id];
		return t && g.tools.includes(t as ToolId) ? t : g.tools[0];
	}
	let sheetFrom = { y: 0, id: -1 };

	function sheetDown(e: PointerEvent) {
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		sheetFrom = { y: e.clientY, id: e.pointerId };
		clearTimeout(sheetHold);
		sheetHold = setTimeout(() => {
			sheet.armed = true;
			navigator.vibrate?.(10);
		}, 350);
	}

	function sheetMove(e: PointerEvent) {
		if (e.pointerId !== sheetFrom.id) return;
		// Moving before the hold has armed it is a swipe, not a resize: let it go.
		if (!sheet.armed) {
			if (Math.abs(e.clientY - sheetFrom.y) > 8) clearTimeout(sheetHold);
			return;
		}
		const vh = ((innerHeight - e.clientY) / innerHeight) * 100;
		sheet.vh = Math.round(Math.min(SHEET_MAX, Math.max(SHEET_MIN, vh)));
	}

	function sheetUp(e: PointerEvent) {
		if (e.pointerId !== sheetFrom.id) return;
		clearTimeout(sheetHold);
		sheetFrom.id = -1;
		if (!sheet.armed) {
			// A tap, not a drag: the next height.
			if (e.type === 'pointerup' && Math.abs(e.clientY - sheetFrom.y) < 8) {
				const now = sheet.vh ?? SHEET_DEFAULT;
				sheet.vh = SHEET_STEPS.find((v) => v > now + 1) ?? SHEET_STEPS[0];
				try {
					localStorage.setItem(SHEET_KEY, String(sheet.vh));
				} catch {
					// The height lasts as long as the page.
				}
			}
			return;
		}
		sheet.armed = false;
		try {
			if (sheet.vh) localStorage.setItem(SHEET_KEY, String(sheet.vh));
		} catch {
			// The height lasts as long as the page.
		}
	}

	// ---------- gestures on the photo: pinch zoom, pan, double-tap 100 %, press-and-hold for as shot
	const pointers = new Map<number, { x: number; y: number }>();
	let pinch: { dist: number; zoom: number; mid: { x: number; y: number }; panX: number; panY: number } | null = null;
	let holdTimer: ReturnType<typeof setTimeout> | undefined;
	let downAt = { x: 0, y: 0, t: 0 };
	let lastTapAt = 0;
	/**
	 * A finger's sideways swipe on the photo steps to the previous or next photo: only at fit (zoomed in, a drag pans)
	 * and while no tool takes drags or taps on the photo — the crop's frame, a mask's brush or gradient, retouch's
	 * spots, an eyedropper. Not from the screen's edges, which are Safari's back and forward swipes (DESIGN.md).
	 */
	let swipeFrom: { x: number; y: number; t: number } | null = null;
	const SWIPE = 60;
	const swipes = () =>
		place >= 0 &&
		viewport.zoom <= 1.001 &&
		!cropping &&
		!painting &&
		!(maskSelected !== null && (wide || section === 'masks')) &&
		section !== 'retouch' &&
		retouchTool === 'off' &&
		!pickingWhite &&
		!pickingFocus &&
		!pickingBase &&
		!probing;

	/**
	 * A pointer in device pixels of the view it is over: the canvas, or the camera's pane beside it, which is the
	 * canvas's size and shows the same picture at the same place, so it has the canvas's coordinates and the same
	 * gestures (`data-view` marks both).
	 */
	const px = (e: PointerEvent | WheelEvent) => {
		const host = (e.target as Element | null)?.closest?.('[data-view]') ?? canvas;
		const r = host.getBoundingClientRect();
		return { x: (e.clientX - r.left) * devicePixelRatio, y: (e.clientY - r.top) * devicePixelRatio };
	};

	function zoomAt(point: { x: number; y: number }, nextZoom: number, from = { zoom: viewport.zoom, panX: viewport.panX, panY: viewport.panY }) {
		viewport = zoomAround(point, nextZoom, [canvas.width, canvas.height], from);
		schedule();
	}

	function setBefore(on: boolean) {
		if (before === on) return;
		// Comparing is the hint learnt: it isn't needed again.
		beforeHint = false;
		beforeHintDone = true;
		before = on;
		schedule(true);
		if (fallback) renderPreview();
	}

	function canvasDown(e: PointerEvent) {
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		pointers.set(e.pointerId, px(e));
		downAt = { ...px(e), t: performance.now() };
		clearTimeout(holdTimer);
		swipeFrom = e.pointerType === 'touch' && pointers.size === 1 && e.clientX > 24 && e.clientX < innerWidth - 24 && swipes() ? { x: e.clientX, y: e.clientY, t: downAt.t } : null;
		// With the brush on, one finger paints; a second one turns it into a pinch.
		if (painting && pointers.size === 1) startStroke(e);
		else if (pointers.size === 1 && !pickingWhite && !pickingFocus && !probing && retouchTool === 'off') holdTimer = setTimeout(() => setBefore(true), 450);
		if (pointers.size === 2) {
			swipeFrom = null;
			cancelStroke();
			clearTimeout(holdTimer);
			const [a, b] = [...pointers.values()];
			pinch = { dist: Math.hypot(a.x - b.x, a.y - b.y), zoom: viewport.zoom, mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }, panX: viewport.panX, panY: viewport.panY };
		}
	}

	function canvasMove(e: PointerEvent) {
		moveBrushCursor(e);
		const prev = pointers.get(e.pointerId);
		if (!prev) return;
		const cur = px(e);
		pointers.set(e.pointerId, cur);
		if (stroke?.pointerId === e.pointerId) {
			extendStroke(e);
			return;
		}
		if (Math.hypot(cur.x - downAt.x, cur.y - downAt.y) > 8 * devicePixelRatio) clearTimeout(holdTimer);
		if (pinch && pointers.size >= 2) {
			const [a, b] = [...pointers.values()];
			zoomAt(pinch.mid, pinch.zoom * (Math.hypot(a.x - b.x, a.y - b.y) / pinch.dist), { zoom: pinch.zoom, panX: pinch.panX, panY: pinch.panY });
		} else if (pointers.size === 1 && viewport.zoom > 1) {
			viewport = { ...viewport, panX: viewport.panX + cur.x - prev.x, panY: viewport.panY + cur.y - prev.y };
			schedule();
		}
	}

	function canvasUp(e: PointerEvent) {
		pointers.delete(e.pointerId);
		clearTimeout(holdTimer);
		if (pointers.size < 2) pinch = null;
		if (stroke?.pointerId === e.pointerId) {
			if (e.type === 'pointercancel') cancelStroke();
			else endStroke();
			return;
		}
		if (before) {
			setBefore(false);
			return;
		}
		const now = performance.now();
		if (swipeFrom && pointers.size === 0 && e.type === 'pointerup') {
			const [dx, dy] = [e.clientX - swipeFrom.x, e.clientY - swipeFrom.y];
			const quick = now - swipeFrom.t < 700;
			swipeFrom = null;
			if (quick && Math.abs(dx) >= SWIPE && Math.abs(dx) > 2 * Math.abs(dy)) {
				// Towards the left brings the next photo in from the right, as a page is turned.
				step(dx < 0 ? 1 : -1);
				return;
			}
		}
		const still = Math.hypot(px(e).x - downAt.x, px(e).y - downAt.y) < 8 * devicePixelRatio && now - downAt.t < 300;
		if (still && pointers.size === 0) {
			if (retouchTool !== 'off' && !readOnly && shownHere()) {
				addSpot(e);
				return;
			}
			if (pickingWhite && shownHere()) {
				pickWhite(e);
				return;
			}
			if (pickingFocus && shownHere()) {
				pickFocus(e);
				return;
			}
			if (pickingBase && shownHere()) {
				pickBase(e);
				return;
			}
			if (probing && shownHere()) {
				pickProbe(e);
				return;
			}
			if (!shownHere() || cropping || painting) return;
			const r = imageRect();
			// What is shown is the edit's output: the loupe is centred in it.
			const u = (px(e).x - r.x) / r.w;
			const v = (px(e).y - r.y) / r.h;
			if (u >= 0 && u <= 1 && v >= 0 && v <= 1 && (section === 'detail' || detailOpen || loupeOver)) loupeCenter = [u, v];
			if (now - lastTapAt < 320) {
				zoomAt(px(e), viewport.zoom > 1.01 ? 1 : Math.max(2, 1 / r.fit));
				lastTapAt = 0;
			} else lastTapAt = now;
		}
	}

	function wheel(e: WheelEvent) {
		e.preventDefault();
		zoomAt(px(e), viewport.zoom * Math.exp(-e.deltaY * 0.002));
	}

	function keydown(e: KeyboardEvent) {
		const t = e.target as HTMLElement | null;
		if (t?.tagName === 'INPUT' || t?.tagName === 'TEXTAREA' || t?.tagName === 'SELECT' || t?.isContentEditable) return;
		// A sheet of the kit (`role=dialog`) handles its own keys.
		if (t?.closest?.('[role=dialog]') && !showShortcuts) return;
		const action = actionFor(e, { sheetOpen: showShortcuts, picking: pickingWhite || pickingFocus || probing || pickingBase });
		if (!action) return;
		// An arrow a control took for itself (a slider, the tabs, the panel's edge, the split) moves that control only.
		if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && (e.defaultPrevented || t?.closest?.('[role=slider],[role=separator],[role=tablist],[role=radiogroup],[role=listbox],[role=menu]'))) return;
		if (action === 'undo' || action === 'redo' || action === 'save') e.preventDefault();
		switch (action) {
			case 'shortcuts':
				showShortcuts = !showShortcuts;
				break;
			case 'close':
				showShortcuts = false;
				break;
			case 'stop-picking':
				pickingWhite = pickingFocus = probing = pickingBase = false;
				break;
			case 'undo':
				session.undo();
				break;
			case 'redo':
				session.redo();
				break;
			case 'paste':
				// Only a look: with none copied, the key is left to the page.
				if (look.copied && pasteLook()) e.preventDefault();
				break;
			case 'save':
				session.commit();
				break;
			case 'before':
				setBefore(!before);
				break;
			case 'hide-tools':
				setToolsHidden(!toolsHidden);
				break;
			case 'clean':
				setClean(!clean);
				break;
			case 'export':
				exporting = true;
				break;
			case 'detail':
				section = 'detail';
				detailOpen = !detailOpen;
				break;
			case 'crop':
				if (wide) cropOpen = !cropOpen;
				else section = section === 'crop' ? 'light' : 'crop';
				break;
			case 'previous':
			case 'next':
				if (showShortcuts || place < 0) break;
				e.preventDefault();
				step(action === 'next' ? 1 : -1);
				break;
			case 'clipping': {
				const on = !(clipHigh && clipLow);
				clipHigh = clipLow = on;
				schedule();
				break;
			}
			case 'zoom-in':
			case 'zoom-out':
				// About the middle of the view, as a pinch there would.
				if (!shownHere()) break;
				zoomAt({ x: canvas.width / 2, y: canvas.height / 2 }, zoomStep(viewport.zoom, imageRect().fit, action === 'zoom-in' ? 1 : -1));
				break;
			case 'zoom-fit':
				viewport = { ...FIT };
				schedule();
				break;
		}
	}

	/**
	 * Leaving the photo — the back arrow, the browser's back, a swipe back — waits for its save, which then goes as an
	 * ordinary request (no 64 KiB limit), and only then leaves. A save that fails or takes over five seconds lets it
	 * go anyway; the edit stays on the device as a draft and is saved when the photo is next opened.
	 */
	let leaving = false;
	const unsaved = () => session.dirty && session.writable && !session.readOnly;
	/** The save leaving waits for: done, failed, or five seconds, whichever comes first. */
	function saveBeforeLeaving(): Promise<unknown> {
		status = 'Saving…';
		return Promise.race([session.commit(), new Promise((r) => setTimeout(r, 5000))]).finally(() => (status = ''));
	}
	beforeNavigate((nav) => {
		if (leaving || nav.type === 'leave' || !nav.to) return;
		// Another photo's editor is a page of its own: this editor, its canvas and its GPU are this photo's for their
		// whole life, so it is loaded afresh rather than given a new key. So is a link marked to reload the page.
		const reload = nav.willUnload || (nav.to.route.id === '/edit/[key]' && nav.to.params?.key !== editKey);
		if (!unsaved() && !reload) return;
		if (!unsaved() && nav.willUnload) return;
		nav.cancel();
		leaving = true;
		const to = nav.to.url;
		const delta = nav.type === 'popstate' ? nav.delta : undefined;
		(unsaved() ? saveBeforeLeaving() : Promise.resolve()).finally(() => {
			if (reload) location.assign(to);
			else if (delta) history.go(delta);
			else goto(to);
		});
	});

	// ---------- the previous and next photo of the list it was opened from (`./photo-list`)
	const photoList = keptList();
	/** Where this photo is in that list; -1 without one, or when it isn't in it. */
	const place = $derived(photoList ? placeIn(photoList, [editKey, key], meta?.fileName) : -1);
	const neighbour = (by: 1 | -1) => (place >= 0 ? (photoList?.items[place + by] ?? null) : null);
	let stepping = $state(false);
	/**
	 * Open the previous (-1) or next (1) photo of the list, in place of this one: its edit saved first, as on leaving,
	 * and the way back kept, so Back still goes to the list (and the browser's back too: the step replaces this page).
	 */
	async function step(by: 1 | -1) {
		const to = neighbour(by);
		if (!to || !photoList || stepping || leaving) return;
		stepping = true;
		try {
			// A folder's file is opened (ingested) by its path first, which gives its key; kept for the next visit.
			if (to.key === undefined && photoList.folder) {
				const r = await api(`/api/folders/${photoList.folder.root}/open`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ path: pathIn(photoList.folder, to.name) }) });
				to.key = (await r.json()).key as string;
			}
			if (!to.key) return;
			const here = photoList.items[place];
			if (here.key === undefined) here.key = key;
			keepList(photoList);
			if (unsaved()) await saveBeforeLeaving();
			leaving = true;
			location.replace(`/edit/${to.key}${backQuery(url())}`);
		} catch (e) {
			error = sentence(e);
		} finally {
			if (!leaving) stepping = false;
		}
	}

	// The editor starts once the view has given it its canvas, which the GPU's view pass draws into for as long as
	// the editor lives: every surface keeps that one element, so it is never replaced.
	let started = false;
	$effect(() => {
		if (!canvasEl) return;
		return untrack(() => mount());
	});
	function mount() {
		const mq = matchMedia(DESKTOP_QUERY);
		const side = matchMedia('(orientation: landscape) and (max-height: 500px)');
		const onWide = () => {
			layout = mq.matches ? 'desktop' : side.matches ? 'landscape' : 'phone';
			wide = layout === 'desktop';
		};
		onWide();
		mq.addEventListener('change', onWide);
		side.addEventListener('change', onWide);
		// Installed, so launched from /m rather than opened in a tab. iOS Safari answered `navigator.standalone`
		// before it understood the media query, and still does from a home-screen icon.
		const app = matchMedia('(display-mode: standalone)');
		const onApp = () => (installedApp = app.matches || (navigator as { standalone?: boolean }).standalone === true);
		onApp();
		app.addEventListener('change', onApp);
		const ro = new ResizeObserver(() => {
			canvas.width = Math.round(canvas.clientWidth * devicePixelRatio);
			canvas.height = Math.round(canvas.clientHeight * devicePixelRatio);
			schedule();
		});
		ro.observe(canvas);
		// Closing or switching apps can't be waited for: the save goes as it can (keepalive when small enough), and
		// the device's draft holds the rest.
		const onHide = () => document.visibilityState === 'hidden' && session.commit(true);
		const onNet = () => session.network(navigator.onLine);
		addEventListener('online', onNet);
		addEventListener('offline', onNet);
		document.addEventListener('visibilitychange', onHide);
		canvas.addEventListener('wheel', wheel, { passive: false });
		// Mounted again (another canvas) after the photo opened: hear its saves elsewhere again.
		if (hasEvents(capabilities)) session.listen();
		if (!started) {
			started = true;
			start();
		}
		const el = canvas;
		return () => {
			session.end();
			cancelAnimationFrame(frame);
			frame = 0;
			// A preview or a zoomed tile asked for a moment ago (a save heard just before the way back) has no canvas
			// to draw on any more.
			clearTimeout(liveTimer);
			clearTimeout(tileTimer);
			ro.disconnect();
			mq.removeEventListener('change', onWide);
			side.removeEventListener('change', onWide);
			app.removeEventListener('change', onApp);
			document.removeEventListener('visibilitychange', onHide);
			removeEventListener('online', onNet);
			removeEventListener('offline', onNet);
			el.removeEventListener('wheel', wheel);
		};
	}

	// ---------- match the camera (`./match-camera`)
	let matching = $state(false);
	/** What the last match did, said under its button: how far from the camera, before and after. */
	let matchNote = $state('');

	/** The camera's own rendering, as a look: fitted from server renders against the JPEG in the RAW, then set as
	 *  one change (one undo). */
	async function matchToCamera() {
		if (!edit || matching || readOnly) return;
		matching = true;
		matchNote = '';
		try {
			const read = async (blob: Blob, size?: { w: number; h: number }): Promise<Img> => {
				const bmp = await createImageBitmap(blob);
				const w = size?.w ?? COMPARE_WIDTH;
				const h = size?.h ?? Math.round((w * bmp.height) / bmp.width);
				if (size && Math.abs(bmp.width / bmp.height - w / h) > 0.012) throw new Error("The camera's JPEG is framed differently from the RAW, so the two can't be compared.");
				const c = new OffscreenCanvas(w, h);
				const g = c.getContext('2d')!;
				g.imageSmoothingQuality = 'high';
				g.drawImage(bmp, 0, 0, w, h);
				bmp.close();
				return { w, h, data: g.getImageData(0, 0, w, h).data };
			};
			const cam = await api(`/api/assets/${key}/camera`);
			if (!cam.ok) throw new Error("This photo has no camera rendering to match.");
			const camera = await read(await cam.blob());
			const render = async (e: EditParams) => {
				const r = await api(`/api/assets/${key}/preview`, {
					method: 'POST',
					headers: { 'content-type': 'application/json' },
					body: JSON.stringify({ edit: forComparing(e), colorSpace: 'srgb', longEdge: 720 })
				});
				if (!r.ok) throw new Error(await r.text());
				return read(await r.blob(), { w: camera.w, h: camera.h });
			};
			const start = withDefaultLook($state.snapshot(edit) as EditParams, defaults);
			const res = await matchCamera(start, camera, render, (step) => (matchNote = step));
			update((e) => putLook(e, res.edit));
			committed();
			matchNote = `Matched: ${res.before.toFixed(1)} → ${res.after.toFixed(1)} from the camera (mean ΔE in OKLab, ×100).`;
		} catch (e) {
			matchNote = e instanceof Error ? e.message : String(e);
		} finally {
			matching = false;
		}
	}

	// ---------- edit helpers
	/** What sections call to change the edit (`$lib/ui/sections`): apply it, then redraw and mark it unsaved. */
	function update(mutate: (e: EditParams) => void) {
		if (!edit) return;
		mutate(edit);
		changed();
	}

	/** Pastes the look copied in History (`$lib/state/look.svelte`) as one step; whether there was one to paste. */
	function pasteLook(): boolean {
		if (!edit || readOnly || !look.copied) return false;
		update((e) => applyCopiedLook(e));
		committed();
		return true;
	}

	/** What this server offers (`$lib/tools/registry`): a tool it can't run is left out (owner's call, 2026-10-26). */
	const offer = () => ({ capabilities, depth: depthModule });
	const offered = (id: Section) => isOffered(id as ToolId, offer());
	const sections = $derived(offeredTools(offer()));
	const groups = $derived(offeredGroups(offer()));
	const sectionById = (id: Section) => sections.find((t) => t.id === id) ?? sections[0];
	const groupOf = (id: Section) => groups.find((g) => g.tools.includes(id as ToolId)) ?? groups.find((g) => g.id === catalogGroup(id as ToolId).id) ?? groups[0];

	return {
		editKey,
		get layout() { return layout; },
		get SHEET_DEFAULT() { return SHEET_DEFAULT; },
		get SPACES() { return SPACES; },
		get key() { return key; },
		get canvas() { return canvas; },
		set canvas(v) { canvas = v; canvasEl = v; },
		get meta() { return meta; },
		set meta(v) { meta = v; },
		get defaults() { return defaults; },
		set defaults(v) { defaults = v; },
		get status() { return status; },
		set status(v) { status = v; },
		get pickingWhite() { return pickingWhite; },
		set pickingWhite(v) { pickingWhite = v; },
		get pickingBase() { return pickingBase; },
		set pickingBase(v) { pickingBase = v; },
		get pickingFocus() { return pickingFocus; },
		set pickingFocus(v) { pickingFocus = v; },
		get retouchTool() { return retouchTool; },
		set retouchTool(v) { retouchTool = v; },
		get spotSelected() { return spotSelected; },
		set spotSelected(v) { spotSelected = v; },
		get spotSettings() { return spotSettings; },
		set spotSettings(v) { spotSettings = v; },
		get spotMarks() { return spotMarks; },
		set spotMarks(v) { spotMarks = v; },
		get error() { return error; },
		set error(v) { error = v; },
		get asShotWb() { return asShotWb; },
		set asShotWb(v) { asShotWb = v; },
		get onDevice() { return onDevice; },
		set onDevice(v) { onDevice = v; },
		get onDeviceNoticeDismissed() { return onDeviceNoticeDismissed; },
		set onDeviceNoticeDismissed(v) { onDeviceNoticeDismissed = v; },
		get installedApp() { return installedApp; },
		set installedApp(v) { installedApp = v; },
		get zoomPercent() { return zoomPercent; },
		set zoomPercent(v) { zoomPercent = v; },
		get loupeOver() { return loupeOver; },
		set loupeOver(v) { loupeOver = v; },
		get gpuSource() { return gpuSource; },
		set gpuSource(v) { gpuSource = v; },
		get focusMaskBytes() { return focusMaskBytes; },
		set focusMaskBytes(v) { focusMaskBytes = v; },
		get recovering() { return recovering; },
		set recovering(v) { recovering = v; },
		get deviceColor() { return deviceColor; },
		set deviceColor(v) { deviceColor = v; },
		get cameraColor() { return cameraColor; },
		get lut() { return lut; },
		set lut(v) { lut = v; },
		get maskCurves() { return maskCurves; },
		set maskCurves(v) { maskCurves = v; },
		get histogram() { return histogram; },
		set histogram(v) { histogram = v; },
		get measured() { return measured; },
		set measured(v) { measured = v; },
		get probePoint() { return probePoint; },
		set probePoint(v) { probePoint = v; },
		get probing() { return probing; },
		set probing(v) { probing = v; },
		get probeSeq() { return probeSeq; },
		get clipHigh() { return clipHigh; },
		set clipHigh(v) { clipHigh = v; },
		get clipLow() { return clipLow; },
		set clipLow(v) { clipLow = v; },
		get proofView() { return proofView; },
		get setProof() { return setProof; },
		get peaking() { return peaking; },
		set peaking(v) { peaking = v; },
		get before() { return before; },
		set before(v) { before = v; },
		get split() { return split; },
		set split(v) { split = v; },
		get splitAt() { return splitAt; },
		set splitAt(v) { splitAt = v; },
		get splitTexture() { return splitTexture; },
		set splitTexture(v) { splitTexture = v; },
		get splitShows() { return splitShows; },
		set splitShows(v) { splitShows = v; },
		get setSplit() { return setSplit; },
		get dragSplit() { return dragSplit; },
		get section() { return section; },
		set section(v) { if (v !== section) previousSection = section; section = v; rememberTool(v); },
		get previousSection() { return previousSection; },
		get showPhoneHistogram() { return showPhoneHistogram; },
		set showPhoneHistogram(v) { showPhoneHistogram = v; },
		get showShortcuts() { return showShortcuts; },
		set showShortcuts(v) { showShortcuts = v; },
		get capabilities() { return capabilities; },
		set capabilities(v) { capabilities = v; },
		get softwareNoticeDismissed() { return softwareNoticeDismissed; },
		set softwareNoticeDismissed(v) { softwareNoticeDismissed = v; },
		get toolsHidden() { return toolsHidden; },
		get clean() { return clean; },
		setClean,
		set toolsHidden(v) { toolsHidden = v; },
		get wide() { return wide; },
		set wide(v) { wide = v; },
		get exporting() { return exporting; },
		set exporting(v) { exporting = v; },
		get loupeCenter() { return loupeCenter; },
		set loupeCenter(v) { loupeCenter = v; },
		get detailOpen() { return detailOpen; },
		set detailOpen(v) { detailOpen = v; },
		get cropOpen() { return cropOpen; },
		set cropOpen(v) { cropOpen = v; },
		get fallbackImg() { return fallbackImg; },
		set fallbackImg(v) { fallbackImg = v; },
		get proxyLoaded() { return proxyLoaded; },
		set proxyLoaded(v) { proxyLoaded = v; },
		get layoutTick() { return layoutTick; },
		set layoutTick(v) { layoutTick = v; },
		get markerPos() { return markerPos; },
		set markerPos(v) { markerPos = v; },
		get showAfPoint() { return showAfPoint; },
		set showAfPoint(v) { showAfPoint = v; },
		get developed() { return developed; },
		/** The file's own tone map (Apple's ProRAW) on or off in this edit; null for a file that carries none. */
		get cameraToneMap() { return meta?.info.cameraToneMap ? toneMapFor(edit) : null; },
		get fallback() { return fallback; },
		set fallback(v) { fallback = v; },
		get fallbackPlace() { return fallbackPlace; },
		get tile() { return tile; },
		get tileShown() { return tileShown; },
		get splitUrl() { return splitUrl; },
		get previewUrl() { return previewUrl; },
		set previewUrl(v) { previewUrl = v; },
		get previewBusy() { return previewBusy; },
		set previewBusy(v) { previewBusy = v; },
		get previewPending() { return previewPending; },
		set previewPending(v) { previewPending = v; },
		get displaySpace() { return displaySpace; },
		set displaySpace(v) { displaySpace = v; },
		get viewport() { return viewport; },
		set viewport(v) { viewport = v; },
		get session() { return session; },
		get edit() { return edit; },
		get readOnly() { return readOnly; },
		get compare() { return compare; },
		get changed() { return changed; },
		get BEFORE_HINT_KEY() { return BEFORE_HINT_KEY; },
		get beforeHint() { return beforeHint; },
		set beforeHint(v) { beforeHint = v; },
		get beforeHintDone() { return beforeHintDone; },
		set beforeHintDone(v) { beforeHintDone = v; },
		get offerBeforeHint() { return offerBeforeHint; },
		get committed() { return committed; },
		get cropping() { return cropping; },
		get compareEdit() { return compareEdit; },
		get develop() { return develop; },
		set develop(v) { develop = v; },
		get view() { return view; },
		set view(v) { view = v; },
		get hist() { return hist; },
		set hist(v) { hist = v; },
		get lensPass() { return lensPass; },
		set lensPass(v) { lensPass = v; },
		get corrected() { return corrected; },
		set corrected(v) { corrected = v; },
		get lensOut() { return lensOut; },
		set lensOut(v) { lensOut = v; },
		get correctedMask() { return correctedMask; },
		set correctedMask(v) { correctedMask = v; },
		get lensMadeFrom() { return lensMadeFrom; },
		set lensMadeFrom(v) { lensMadeFrom = v; },
		get colorSelections() { return colorSelections; },
		set colorSelections(v) { colorSelections = v; },
		get maskLibrary() { return maskLibrary; },
		set maskLibrary(v) { maskLibrary = v; },
		get maskSet() { return maskSet; },
		get maskSetAsked() { return maskSetAsked; },
		get askMaskSet() { return askMaskSet; },
		get addModelMask() { return addModelMask; },
		get maskPending() { return maskPending; },
		get maskMissing() { return maskMissing; },
		get refining() { return refining; },
		get refineEdges() { return refineEdges; },
		get retryMasks() { return retryMasks; },
		set maskSet(v) { maskSet = v; },
		get maskLibraryReady() { return maskLibraryReady; },
		set maskLibraryReady(v) { maskLibraryReady = v; },
		get peakSubject() { return peakSubject; },
		set peakSubject(v) { peakSubject = v; },
		get focusGrey() { return focusGrey; },
		set focusGrey(v) { focusGrey = v; },
		get eyes() { return eyes; },
		set eyes(v) { eyes = v; },
		get eyeMarks() { return eyeMarks; },
		set eyeMarks(v) { eyeMarks = v; },
		get modelMasks() { return modelMasks; },
		get depthModule() { return depthModule; },
		get gpuDevice() { return gpuDevice; },
		set gpuDevice(v) { gpuDevice = v; },
		get depthPass() { return depthPass; },
		set depthPass(v) { depthPass = v; },
		get depthPassMaking() { return depthPassMaking; },
		set depthPassMaking(v) { depthPassMaking = v; },
		get depthMadeFrom() { return depthMadeFrom; },
		set depthMadeFrom(v) { depthMadeFrom = v; },
		get refinedFrom() { return refinedFrom; },
		set refinedFrom(v) { refinedFrom = v; },
		get shownUniform() { return shownUniform; },
		set shownUniform(v) { shownUniform = v; },
		get shownBalance() { return shownBalance; },
		set shownBalance(v) { shownBalance = v; },
		get maskSelected() { return maskSelected; },
		set maskSelected(v) { maskSelected = v; },
		get maskShown() { return maskShown; },
		set maskShown(v) { maskShown = v; },
		get brush() { return brush; },
		set brush(v) { brush = v; },
		get painting() { return painting; },
		get showCamera() { return showCamera; },
		set showCamera(v) { showCamera = v; },
		get cameraMissing() { return cameraMissing; },
		set cameraMissing(v) { cameraMissing = v; },
		get cameraOffered() { return cameraOffered; },
		get matching() { return matching; },
		get matchNote() { return matchNote; },
		matchToCamera,
		get sideBySide() { return sideBySide; },
		get painter() { return painter; },
		set painter(v) { painter = v; },
		get layerTextures() { return layerTextures; },
		get stroke() { return stroke; },
		set stroke(v) { stroke = v; },
		get preview() { return preview; },
		set preview(v) { preview = v; },
		get histogramStale() { return histogramStale; },
		set histogramStale(v) { histogramStale = v; },
		get brushCursor() { return brushCursor; },
		set brushCursor(v) { brushCursor = v; },
		get frames() { return frames; },
		get lensUniform() { return lensUniform; },
		set lensUniform(v) { lensUniform = v; },
		get packer() { return packer; },
		set packer(v) { packer = v; },
		get packerReady() { return packerReady; },
		set packerReady(v) { packerReady = v; },
		get needsTick() { return needsTick; },
		set needsTick(v) { needsTick = v; },
		get needs() { return needs; },
		get hasNeed() { return hasNeed; },
		get missingNeeds() { return missingNeeds; },
		get blocked() { return blocked; },
		get editWithout() { return editWithout; },
		get display() { return display; },
		set display(v) { display = v; },
		get developDirty() { return developDirty; },
		set developDirty(v) { developDirty = v; },
		get frame() { return frame; },
		set frame(v) { frame = v; },
		get histStride() { return histStride; },
		set histStride(v) { histStride = v; },
		get schedule() { return schedule; },
		get setOutputSpace() { return setOutputSpace; },
		get setToolsHidden() { return setToolsHidden; },
		get NO_TABLE() { return NO_TABLE; },
		get slideResponse() { return slideResponse; },
		set slideResponse(v) { slideResponse = v; },
		get repack() { return repack; },
		get developShown() { return developShown; },
		get draw() { return draw; },
		get cameraPane() { return cameraPane; },
		set cameraPane(v) { cameraPane = v; },
		get cameraImg() { return cameraImg; },
		set cameraImg(v) { cameraImg = v; },
		get cameraTransform() { return cameraTransform; },
		set cameraTransform(v) { cameraTransform = v; },
		get placeCamera() { return placeCamera; },
		get pictureSize() { return pictureSize; },
		get frameOf() { return frameOf; },
		get outputGeometry() { return outputGeometry; },
		get cropView() { return cropView; },
		get displayFrame() { return displayFrame; },
		get cropOnScreen() { return cropOnScreen; },
		get cropOutline() { return cropOutline; },
		get cropFromScreen() { return cropFromScreen; },
		get cropFits() { return cropFits; },
		get setGeometry() { return setGeometry; },
		get setCrop() { return setCrop; },
		get upright() { return upright; },
		get spotToScreen() { return spotToScreen; },
		get markSpots() { return markSpots; },
		get chooseSource() { return chooseSource; },
		get addSpot() { return addSpot; },
		get dragSpot() { return dragSpot; },
		get turn() { return turn; },
		get originalRatio() { return originalRatio; },
		get resetGeometry() { return resetGeometry; },
		get sensorAspect() { return sensorAspect; },
		get correctLens() { return correctLens; },
		get maskLens() { return maskLens; },
		get layerTexture() { return layerTexture; },
		get depthEffects() { return depthEffects; },
		get maskTexture() { return maskTexture; },
		get loadMaskSet() { return loadMaskSet; },
		get colorTexture() { return colorTexture; },
		get layerEntry() { return layerEntry; },
		get forgetGpuCaches() { return forgetGpuCaches; },
		get forgetLayers() { return forgetLayers; },
		get addMask() { return addMask; },
		get removeMask() { return removeMask; },
		get setMask() { return setMask; },
		get sourceToScreen() { return sourceToScreen; },
		get proxySize() { return proxySize; },
		get screenToSource() { return screenToSource; },
		get pickWhite() { return pickWhite; },
		get setNegative() { return setNegative; },
		get pickBase() { return pickBase; },
		get pickFocus() { return pickFocus; },
		get sideLabel() { return sideLabel; },
		get screenToPicture() { return screenToPicture; },
		get PROBE_RADIUS() { return PROBE_RADIUS; },
		get recordClipping() { return recordClipping; },
		get readProbe() { return readProbe; },
		get pickProbe() { return pickProbe; },
		get clearProbe() { return clearProbe; },
		get measureOpen() { return measureOpen; },
		set measureOpen(v) {
			measureOpen = v;
			if (v && fallback) measureOnServer(before ? 'before' : 'edit');
		},
		get readings() { return readings; },
		get brushRadius() { return brushRadius; },
		get strokeLine() { return strokeLine; },
		get startStroke() { return startStroke; },
		get extendStroke() { return extendStroke; },
		get drawStroke() { return drawStroke; },
		get endPreview() { return endPreview; },
		get endStroke() { return endStroke; },
		get cancelStroke() { return cancelStroke; },
		get moveBrushCursor() { return moveBrushCursor; },
		get afPoint() { return afPoint; },
		get imageRect() { return imageRect; },
		get overlayRect() { return overlayRect; },
		get imageToScreen() { return imageToScreen; },
		get toOutput() { return toOutput; },
		get jumpToAfPoint() { return jumpToAfPoint; },
		get renderPreview() { return renderPreview; },
		get loadProxy() { return loadProxy; },
		get useSource() { return useSource; },
		get useFocusMask() { return useFocusMask; },
		get applyPeaking() { return applyPeaking; },
		get developHere() { return developHere; },
		get buildPasses() { return buildPasses; },
		get recoverDevice() { return recoverDevice; },
		get start() { return start; },
		get SHEET_KEY() { return SHEET_KEY; },
		get SHEET_MIN() { return SHEET_MIN; },
		get SHEET_MAX() { return SHEET_MAX; },
		get sheet() { return sheet; },
		set sheet(v) { sheet = v; },
		get sheetHold() { return sheetHold; },
		set sheetHold(v) { sheetHold = v; },
		get OPEN_KEY() { return OPEN_KEY; },
		get openSections() { return openSections; },
		get rememberOpen() { return rememberOpen; },
		get sheetFrom() { return sheetFrom; },
		set sheetFrom(v) { sheetFrom = v; },
		get sheetDown() { return sheetDown; },
		get sheetMove() { return sheetMove; },
		get sheetUp() { return sheetUp; },
		get pointers() { return pointers; },
		get pinch() { return pinch; },
		set pinch(v) { pinch = v; },
		get holdTimer() { return holdTimer; },
		set holdTimer(v) { holdTimer = v; },
		get downAt() { return downAt; },
		set downAt(v) { downAt = v; },
		get lastTapAt() { return lastTapAt; },
		set lastTapAt(v) { lastTapAt = v; },
		get px() { return px; },
		get zoomAt() { return zoomAt; },
		get setBefore() { return setBefore; },
		get canvasDown() { return canvasDown; },
		get canvasMove() { return canvasMove; },
		get canvasUp() { return canvasUp; },
		get wheel() { return wheel; },
		get keydown() { return keydown; },
		get update() { return update; },
		get pasteLook() { return pasteLook; },
		/** The look copied, if one is: the top bar's Paste shows while there is. */
		get lookCopied() { return look.copied; },
		get sectionById() { return sectionById; },
		get offered() { return offered; },
		get sections() { return sections; },
		get groups() { return groups; },
		get groupOf() { return groupOf; },
		get rememberTool() { return rememberTool; },
		get toolFor() { return toolFor; },
		get previousPhoto() { return neighbour(-1); },
		get nextPhoto() { return neighbour(1); },
		get inList() { return place >= 0; },
		get stepping() { return stepping; },
		get step() { return step; },
	};
}

export type Editor = ReturnType<typeof createEditor>;
