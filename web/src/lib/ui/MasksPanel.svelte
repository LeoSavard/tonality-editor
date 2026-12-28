<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Mask layers (DESIGN.md §15). A layer is a mask — painted, a gradient, or a range of colours, each refined
with the brush or not — and its own light and colour: everything the global edit has,
added on top of it where the mask is. "Show" greys out what the selected mask leaves out. -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import type { Band, MaskAdjustment, MaskEdge, MixerBand } from '$lib/types';
	import { BRUSH, COLOR, GRADIENT, MASK_LABELS, maskLabel, type BrushMode, type BrushSettings } from '$lib/masks';
	import type { Gradient } from '$lib/types';
	import { curvePointOffset, isIdentityCurve, withCurvePoint } from '$lib/state/edit-view';
	import Slider from '$lib/ui/Slider.svelte';
	import ColorMixer from '$lib/ui/ColorMixer.svelte';
	import CurveEditor from '$lib/ui/CurveEditor.svelte';
	import { decimals, signed } from '$lib/ui/format';
	import { untrack, type Snippet } from 'svelte';

	type Props = {
		masks: MaskAdjustment[];
		selected: number | null;
		/** The selected layer's mask is shown over the photo. */
		shown: boolean;
		brush: BrushSettings;
		/** The selected layer's curve as it renders. */
		curveLut: Float32Array | null;
		disabled?: boolean;
		onadd: (name: string) => void;
		onremove: (index: number) => void;
		onselect: (index: number) => void;
		/** A field set to `undefined` is removed: the layer is then stored without it. */
		onchange: (index: number, patch: Partial<MaskAdjustment>) => void;
		oncommit: () => void;
		onshow: (on: boolean) => void;
		onbrush: (patch: Partial<BrushSettings>) => void;
		/** Masks a module makes from the photo (module `masks`), offered beside the core's kinds. */
		models?: string[];
		/** A model's mask chosen (`models`); `onadd` when not given. */
		onmodel?: (name: string) => void;
		/** The model masks chosen that wait for the models: their buttons show the time waited. */
		waiting?: string[];
		/** The models that made each of those masks, credited under the layer. */
		madeBy?: Record<string, string>;
		/** What the module has to say under Add: that it is still making the masks, the faces it found. */
		notice?: Snippet;
		/** A module's own controls for layer `i`, after the colour range's. */
		layerExtra?: Snippet<[MaskAdjustment, number]>;
	};
	let { masks, selected, shown, brush, curveLut, disabled = false, onadd, onremove, onselect, onchange, oncommit, onshow, onbrush, models = [], onmodel, waiting = [], madeBy, notice, layerExtra }: Props = $props();

	/** Seconds since the first of `waiting` was chosen, counted while any waits. */
	let waited = $state(0);
	$effect(() => {
		if (!waiting.length) return;
		const since = performance.now();
		waited = 0;
		const t = setInterval(() => (waited = Math.floor((performance.now() - since) / 1000)), 1000);
		return () => clearInterval(t);
	});

	const MAX = 8;

	/** The people the models find, in the order Add offers them; each person's own (`person-1`…) after them. */
	const PEOPLE = ['subject', 'skin', 'face-skin', 'body-skin', 'hair', 'clothes'];
	const person = (n: string) => Number(/^person-([1-9][0-9]*)$/.exec(n)?.[1] ?? 0);
	type AddItem = { name: string; label: string; model: boolean };
	/** Add's groups: the tools, the gradients, then the models' masks — people and the photo's features (depth,
	 *  sky, and anything else a model makes) — each only where there is something in it. */
	const groups = $derived.by(() => {
		const model = (name: string): AddItem => ({ name, label: maskLabel(name), model: true });
		const people = [...PEOPLE.filter((n) => models.includes(n)), ...models.filter(person).sort((a, b) => person(a) - person(b))].map(model);
		const features = models.filter((n) => !PEOPLE.includes(n) && !person(n)).map(model);
		const all: { id: string; label: string; items: AddItem[] }[] = [
			{ id: 'tools', label: 'Tools', items: [{ name: BRUSH, label: MASK_LABELS[BRUSH], model: false }, { name: COLOR, label: MASK_LABELS[COLOR], model: false }] },
			{ id: 'gradients', label: 'Gradients', items: [{ name: 'gradient-linear', label: 'Linear gradient', model: false }, { name: 'gradient-radial', label: 'Radial gradient', model: false }] },
			{ id: 'people', label: 'People', items: people },
			{ id: 'features', label: 'Features', items: features }
		];
		return all.filter((g) => g.items.length);
	});
	/** The group open under Add; closed by a second tap, by opening another, or by a layer added from it. */
	let open = $state<string | null>(null);
	let counted = untrack(() => masks.length);
	$effect(() => {
		const n = masks.length;
		if (n > counted) open = null;
		counted = n;
	});
	$effect(() => {
		if (open && !groups.some((g) => g.id === open)) open = null;
	});
	const TEMP_TRACK = 'linear-gradient(90deg,#5f7fb6,#9aa0a6 50%,#c9a15f)';
	const TINT_TRACK = 'linear-gradient(90deg,#6f9f6f,#9aa0a6 50%,#b07aa6)';
	const BANDS: Band[] = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'];
	const zeroMixer = () => Object.fromEntries(BANDS.map((b) => [b, { hue: 0, saturation: 0, luminance: 0 }])) as Record<Band, MixerBand>;

	/** "Brush", "Not brush", and a number after the first when a kind is used twice. */
	function label(i: number): string {
		const m = masks[i];
		const base = m.mask === GRADIENT && m.gradient ? (m.gradient.kind === 'linear' ? 'Linear gradient' : 'Radial gradient') : maskLabel(m.mask);
		const same = masks.slice(0, i).filter((o) => o.mask === m.mask).length;
		return `${m.invert ? 'Not ' : ''}${base}${same ? ` ${same + 1}` : ''}`;
	}

	const layer = $derived(selected !== null ? masks[selected] : undefined);

	/** Change layer `i`'s edge; an edge of no width is none. Moving any control first gives it a width. */
	function setEdge(i: number, patch: Partial<MaskEdge>) {
		const now = masks[i]?.edge ?? { width: 0, feather: 100, shift: 0 };
		const next = { ...now, width: now.width || 20, ...patch };
		onchange(i, { edge: next.width > 0 ? next : undefined });
	}

	function setCurve(curve: [number, number][]) {
		if (selected === null) return;
		onchange(selected, { curve: isIdentityCurve(curve) ? undefined : curve });
	}

	function setMixer(band: Band, field: keyof MixerBand, v: number) {
		if (selected === null || !layer) return;
		const mixer = structuredClone(layer.mixer ?? zeroMixer());
		mixer[band][field] = v;
		const unused = BANDS.every((b) => mixer[b].hue === 0 && mixer[b].saturation === 0 && mixer[b].luminance === 0);
		onchange(selected, { mixer: unused ? undefined : mixer });
	}

	const chip = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${chipLook(on)}`;
</script>

{#snippet group(title: string)}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">{title}</p>
{/snippet}

<div class="grid gap-3">
	{#if masks.length}
		<div class="flex flex-wrap gap-1.5 text-xs" role="listbox" aria-label="Mask layers">
			{#each masks as _, i (i)}
				<button type="button" role="option" aria-selected={selected === i} class={chip(selected === i)} onclick={() => onselect(i)}>{label(i)}</button>
			{/each}
		</div>
	{/if}

	{#if masks.length < MAX}
		<!-- Add, in groups (the owner, 2026-12-21, from the phone: docs/PEER.md P-32): a tap opens one, a second closes
		     it, one open at a time; a group is shown only where it has something to add. -->
		<div class="flex flex-wrap items-center gap-1.5 text-xs">
			<span class="text-fg-2">Add</span>
			{#each groups as g (g.id)}
				<button type="button" aria-expanded={open === g.id} aria-controls="mask-add-{g.id}" class={chip(open === g.id)} data-testid="mask.group.{g.id}" onclick={() => (open = open === g.id ? null : g.id)}>{g.label}</button>
			{/each}
		</div>
		{#each groups.filter((g) => g.id === open) as g (g.id)}
			<div id="mask-add-{g.id}" class="flex flex-wrap items-center gap-1.5 text-xs" role="group" aria-label="Add from {g.label}">
				{#each g.items as it (it.name)}
					{@const wait = waiting.includes(it.name)}
					<button type="button" {disabled} aria-busy={it.model ? wait : undefined} class="inline-flex min-h-control min-w-control items-center justify-center gap-1 rounded-control px-2.5 py-1 disabled:opacity-40 {chipLook(wait)}" data-testid="mask.add.{it.name}" onclick={() => (it.model ? (onmodel ?? onadd)(it.name) : onadd(it.name))}>
						{it.label}{#if wait}<span class="text-fg-2 tabular-nums motion-safe:animate-pulse">· {waited} s</span>{/if}
					</button>
				{/each}
			</div>
		{/each}
	{/if}
	{@render notice?.()}

	{#if layer && selected !== null}
		{@const i = selected}
		<div class="grid gap-2 rounded bg-raised/50 p-2">
			<div class="flex items-center justify-between gap-2 text-xs">
				<span class="truncate font-medium text-fg">{label(i)}</span>
				<div class="flex shrink-0 gap-1">
					<!-- The mask over the photo: drawn by the view pass, or without WebGPU painted by the server (`SHOW_MASK`). -->
					<button type="button" aria-pressed={shown} class={chip(shown)} onclick={() => onshow(!shown)}>Show</button>
					<button type="button" aria-pressed={layer.invert} {disabled} class={chip(layer.invert)} onclick={() => { onchange(i, { invert: !layer.invert }); oncommit(); }}>Invert</button>
					<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg-2" aria-label="Remove {label(i)}" onclick={() => onremove(i)}>✕</button>
				</div>
			</div>
			{#if madeBy?.[layer.mask]}<p class="-mt-1 text-xs text-fg-2">By {madeBy[layer.mask]}</p>{/if}
			<Slider id="mask-amount" term="masks" label="Amount" value={layer.amount} {...span('masks[].amount')} defaultValue={100} {disabled} format={(v) => `${decimals(v)} %`} onchange={(v) => onchange(i, { amount: v })} {oncommit} />
			{@render group('Edge')}
			<Slider id="mask-edge-width" label="Edge width" value={layer.edge?.width ?? 0} {...span('masks[].edge.width')} defaultValue={0} {disabled} format={(v) => decimals(v)} onchange={(v) => setEdge(i, { width: v })} {oncommit} />
			{#if layer.edge}
				<Slider id="mask-edge-feather" label="Feather" value={layer.edge.feather} {...span('masks[].edge.feather')} defaultValue={100} {disabled} format={(v) => `${decimals(v)} %`} onchange={(v) => setEdge(i, { feather: v })} {oncommit} />
				<Slider id="mask-edge-shift" label="Shift" value={layer.edge.shift} {...span('masks[].edge.shift')} defaultValue={0} bipolar {disabled} format={(v) => (v < 0 ? `${decimals(-v)} in` : v > 0 ? `${decimals(v)} out` : '0')} onchange={(v) => setEdge(i, { shift: v })} {oncommit} />
				<Help>Width: how far. Feather: how soft. Shift: inward or outward.</Help>
			{/if}
			{#if layer.mask === GRADIENT && layer.gradient}
				{@const g = layer.gradient}
				{@render group('Shape')}
				{#if g.kind === 'linear'}
					<Help>Full effect at the larger handle, none at the smaller. Drag the ends or line.</Help>
				{:else}
					{@const set = (patch: Partial<Extract<Gradient, { kind: 'radial' }>>) => onchange(i, { gradient: { ...g, ...patch } })}
					<Help>Full effect inside, none at the outline. Invert puts it outside.</Help>
					<Slider id="gradient-size" label="Size" value={Math.round(g.axes[0] * 100)} min={1} max={100} defaultValue={25} {disabled} format={(v) => `${decimals(v)} %`} onchange={(v) => set({ axes: [v / 100, (g.axes[1] * v) / 100 / Math.max(g.axes[0], 0.01)] })} {oncommit} />
					<Slider id="gradient-roundness" label="Roundness" value={Math.round((g.axes[1] / Math.max(g.axes[0], 0.01)) * 100)} min={5} max={100} defaultValue={72} {disabled} format={(v) => `${decimals(v)} %`} onchange={(v) => set({ axes: [g.axes[0], (g.axes[0] * v) / 100] })} {oncommit} />
					<Slider id="gradient-angle" label="Angle" value={g.angle} min={-90} max={90} defaultValue={0} bipolar {disabled} format={(v) => `${decimals(v)}°`} onchange={(v) => set({ angle: v })} {oncommit} />
					<Slider id="gradient-feather" label="Feather" value={g.feather} {...span('masks[].gradient.feather')} defaultValue={50} {disabled} format={(v) => `${decimals(v)} %`} onchange={(v) => set({ feather: v })} {oncommit} />
				{/if}
			{/if}
			{#if layer.mask === COLOR}
				{@const c = layer.color ?? { hue: 55, width: 40, saturation: [8, 60] as [number, number], feather: 10 }}
				{@render group('Colours')}
				<div class="h-2 rounded-full" style="background: linear-gradient(to right, {[0, 60, 120, 180, 240, 300, 360].map((h) => `oklch(0.7 0.13 ${h})`).join(', ')})" aria-hidden="true"></div>
				<Slider id="range-hue" label="Hue" value={c.hue} {...span('masks[].color.hue')} defaultValue={55} {disabled} format={(v) => `${decimals(v)}°`} onchange={(v) => onchange(i, { color: { ...c, hue: v } })} {oncommit} />
				<Slider id="range-width" label="Width" value={c.width} {...span('masks[].color.width')} defaultValue={40} {disabled} format={(v) => `${decimals(v)}°`} onchange={(v) => onchange(i, { color: { ...c, width: v } })} {oncommit} />
				<Slider id="range-sat-from" label="Saturation from" value={c.saturation[0]} {...span('masks[].color.saturation[]')} defaultValue={8} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { color: { ...c, saturation: [v, c.saturation[1]] } })} {oncommit} />
				<Slider id="range-sat-to" label="to" value={c.saturation[1]} {...span('masks[].color.saturation[]')} defaultValue={60} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { color: { ...c, saturation: [c.saturation[0], v] } })} {oncommit} />
				<Slider id="range-feather" label="Softness" value={c.feather} {...span('masks[].color.feather')} defaultValue={10} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { color: { ...c, feather: v } })} {oncommit} />
				{@render group('Uniformity')}
				<Slider id="range-uniform-hue" label="Hue" value={c.uniformityHue ?? 0} {...span('masks[].color.uniformityHue')} defaultValue={0} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { color: { ...c, uniformityHue: v } })} {oncommit} />
				<Slider id="range-uniform-sat" label="Saturation" value={c.uniformitySaturation ?? 0} {...span('masks[].color.uniformitySaturation')} defaultValue={0} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { color: { ...c, uniformitySaturation: v } })} {oncommit} />
				<Help>Evens out blotches and redness in the range, keeping lightness.</Help>
				<Help>Starts on skin tones. Show the mask to see what it picks. <Info term="hue-chroma-luminance" label="a colour range" /></Help>
			{/if}
			{@render layerExtra?.(layer, i)}

			{@render group('Brush')}
			<!-- Paint and Erase are tools in the hand, switches: the lit one tapped again puts the brush down, so there is no
			     Off (the owner, 2026-12-25: "A second tap turns it off" is for switches; docs/UI.md, "Interaction rules"). -->
			<div class="flex gap-1 text-xs" role="group" aria-label="Brush">
				{#each [['paint', 'Paint'], ['erase', 'Erase']] as [mode, text] (mode)}
					<button type="button" aria-pressed={brush.mode === mode} {disabled} class="{chip(brush.mode === mode)} disabled:opacity-40" onclick={() => onbrush({ mode: brush.mode === mode ? 'off' : (mode as BrushMode) })}>{text}</button>
				{/each}
				{#if layer.strokes?.length}
					<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center ml-auto rounded-control bg-raised px-2.5 py-1 text-fg-2" onclick={() => { onchange(i, { strokes: undefined }); oncommit(); }}>Clear strokes</button>
				{/if}
			</div>
			{#if brush.mode !== 'off'}
				<p class="text-xs text-muted">One finger paints; two pinch and pan.</p>
				<Slider id="brush-size" label="Size" value={brush.size} min={0} max={100} defaultValue={50} format={(v) => decimals(v)} onchange={(v) => onbrush({ size: v })} oncommit={() => {}} />
				<Slider id="brush-feather" label="Feather" value={brush.feather} min={0} max={100} defaultValue={50} format={(v) => `${decimals(v)} %`} onchange={(v) => onbrush({ feather: v })} oncommit={() => {}} />
				<Slider id="brush-flow" label="Flow" value={brush.flow} min={1} max={100} defaultValue={100} format={(v) => `${decimals(v)} %`} onchange={(v) => onbrush({ flow: v })} oncommit={() => {}} />
			{/if}

			{@render group('Light')}
			<Slider id="mask-exposure" label="Exposure" value={layer.exposure} {...span('masks[].exposure')} step={0.01} defaultValue={0} bipolar {disabled} format={(v) => `${signed(v, 2)} EV`} onchange={(v) => onchange(i, { exposure: v })} {oncommit} />
			<Slider id="mask-contrast" label="Contrast" value={layer.contrast} {...span('masks[].contrast')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { contrast: v })} {oncommit} />
			<Slider id="mask-highlights" label="Highlights" value={curvePointOffset(layer.curve ?? [], 'highlights')} min={-100} max={100} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => setCurve(withCurvePoint(layer.curve ?? [], 'highlights', v))} {oncommit} />
			<Slider id="mask-shadows" label="Shadows" value={curvePointOffset(layer.curve ?? [], 'shadows')} min={-100} max={100} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => setCurve(withCurvePoint(layer.curve ?? [], 'shadows', v))} {oncommit} />
			<Slider id="mask-whites" label="Whites" value={layer.whites ?? 0} {...span('masks[].whites')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { whites: v || undefined })} {oncommit} />
			<Slider id="mask-blacks" label="Blacks" value={layer.blacks ?? 0} {...span('masks[].blacks')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { blacks: v || undefined })} {oncommit} />

			{@render group('Colour')}
			<Slider id="mask-temperature" label="Temperature" value={layer.temperature} {...span('masks[].temperature')} defaultValue={0} bipolar trackGradient={TEMP_TRACK} {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { temperature: v })} {oncommit} />
			<Slider id="mask-tint" label="Tint" value={layer.tint} {...span('masks[].tint')} defaultValue={0} bipolar trackGradient={TINT_TRACK} {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { tint: v })} {oncommit} />
			<Slider id="mask-saturation" label="Saturation" value={layer.saturation} {...span('masks[].saturation')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { saturation: v })} {oncommit} />
			<details class="text-xs">
				<summary class="cursor-pointer py-1 text-fg-2">Colour mixer{layer.mixer ? ' · edited' : ''}</summary>
				<div class="pt-2"><ColorMixer mixer={layer.mixer ?? zeroMixer()} onchange={setMixer} {oncommit} /></div>
			</details>
			<details class="text-xs">
				<summary class="cursor-pointer py-1 text-fg-2">Curve{isIdentityCurve(layer.curve) ? '' : ' · edited'}</summary>
				<div class="grid gap-2 pt-2">
					<CurveEditor points={layer.curve ?? [[0, 0], [1, 1]]} lut={curveLut} onchange={setCurve} {oncommit} />
					<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center justify-self-end rounded-control px-2 py-1 text-fg-2 hover:bg-raised" onclick={() => { setCurve([[0, 0], [1, 1]]); oncommit(); }}>Reset curve</button>
				</div>
			</details>

			{@render group('Detail')}
			<p class="text-xs text-muted">Adds to Detail where the mask is; see it in the 1:1 loupe.</p>
			<Slider id="mask-sharpness" label="Sharpness" value={layer.sharpness ?? 0} {...span('masks[].sharpness')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { sharpness: v || undefined })} {oncommit} />
			<Slider id="mask-noise" label="Noise reduction" value={layer.noise ?? 0} {...span('masks[].noise')} defaultValue={0} bipolar {disabled} format={(v) => signed(v)} onchange={(v) => onchange(i, { noise: v || undefined })} {oncommit} />
		</div>
	{/if}
</div>
