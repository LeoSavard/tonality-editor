<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Black and white, and grain (DESIGN.md §7): the light as an emulsion sees it, through a filter on the lens, under
the scene's light; and grain, in colour or not. With the `film` module it is the film section too: colour film as a
look beside black and white, and a scanned negative's inversion. One menu, Medium, chooses among them (the owner,
2026-12-21, from the phone: docs/PEER.md P-32): No film, Colour film, Black & white, Film negative. A negative is
apart from the look in the edit, so it keeps one: under Film negative, its own controls and what it is rendered as. -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { CHOSEN, IDLE, QUIET, chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import { grainMicrons } from '$lib/state/edit-view';
	import type { SectionProps } from './section';
	import type { EditParams } from '$lib/generated/edit/EditParams';
	import type { Snippet } from 'svelte';

	/** What the `film` module adds where it is built in: `negative`, a scanned negative's own controls (its base, its
	 *  contrast), shown under Film negative; `onnegative`, which makes the photo a negative (its base and balance read
	 *  from the photo), offering Film negative, and `negativeOff`, which takes one off an edit (its balance back to as
	 *  shot); `film` to black and white — a stock, the developer; `colourFilm`, which starts colour film on an edit,
	 *  offering it as a look, and `colour`, its controls; `layers` to grain. */
	let {
		edit,
		onchange,
		oncommit,
		negative,
		onnegative,
		negativeOff,
		film,
		colourFilm,
		colour,
		layers
	}: SectionProps & {
		negative?: Snippet;
		onnegative?: () => void;
		negativeOff?: (e: EditParams) => void;
		film?: Snippet;
		colourFilm?: (e: EditParams) => void;
		colour?: Snippet;
		layers?: Snippet;
	} = $props();

	type Look = 'colour' | 'film' | 'mono';
	type Medium = 'none' | 'film' | 'mono' | 'negative';
	/** The look: colour, colour film (an edit's film rendering, module `film`), or black and white. */
	const look = $derived<Look>(edit.monochrome ? 'mono' : edit.film ? 'film' : 'colour');
	/** What the Medium menu shows chosen: a negative whatever its look, else the look. */
	const medium = $derived<Medium>(edit.negative ? 'negative' : look === 'colour' ? 'none' : look);
	const MEDIA: { id: Medium; label: string }[] = [
		{ id: 'none', label: 'No film' },
		{ id: 'film', label: 'Colour film' },
		{ id: 'mono', label: 'Black & white' },
		{ id: 'negative', label: 'Film negative' }
	];
	/** The options offered: Colour film and Film negative where the `film` module can make them (a RAW), and shown,
	 *  not to be chosen, where the edit already has one it can't. */
	const offered = $derived(MEDIA.filter((m) => (m.id === 'film' ? !!colourFilm || look === 'film' : m.id === 'negative' ? !!onnegative || !!edit.negative : true)));
	const can = (m: Medium) => (m === 'film' ? !!colourFilm : m === 'negative' ? !!onnegative : true);
	let choosing = $state(false);

	/** The film types `tonality_color::spectral` knows, and what each does to colours. */
	const FILMS = [
		{ id: 'panchromatic', label: 'Panchromatic', note: 'Sees every colour, reds a little dark.' },
		{ id: 'panchromatic-extended', label: 'Extended red', note: 'Sees further into red: skin lighter.' },
		{ id: 'orthochromatic', label: 'Orthochromatic', note: 'Blind to red: reds and lips go dark, skies stay bright, skin shows every freckle.' },
		{ id: 'blue-sensitive', label: 'Blue-sensitive', note: 'Blue only: warm colours go black.' }
	];
	const FILTERS = [
		{ id: 'none', label: 'None' },
		{ id: 'yellow', label: 'Yellow' },
		{ id: 'orange', label: 'Orange' },
		{ id: 'red', label: 'Red' },
		{ id: 'green', label: 'Green' }
	];
	/** The scene's light, as `tonality_color::spectral::light` knows it. */
	const LIGHTS = [
		{ id: 'daylight', label: 'Daylight' },
		{ id: 'tungsten', label: 'Tungsten' },
		{ id: 'white-balance', label: 'From white balance' }
	];

	/** Black and white keeps a colour film's settings for the way back, as it always has; Colour drops both. */
	function applyLook(e: EditParams, to: Look) {
		if (to === 'mono') {
			e.monochrome ??= { film: 'panchromatic', filter: 'none' };
			return;
		}
		delete e.monochrome;
		if (to === 'colour') delete e.film;
		else colourFilm?.(e);
	}
	function setLook(to: Look) {
		if (to === look) return;
		onchange((e) => applyLook(e, to));
		oncommit();
	}

	/** One of the Medium menu's options, one change and one undo step; the ticked one chosen again stays, No film being
	 *  one of them (the owner, 2026-12-25). Film negative makes the photo a negative over the look as it is; the others
	 *  take a negative off and set the look. */
	function setMedium(to: Medium) {
		choosing = false;
		if (to === medium || !can(to)) return;
		if (to === 'negative') return onnegative?.();
		onchange((e) => {
			if (e.negative) negativeOff?.(e);
			applyLook(e, to === 'none' ? 'colour' : to);
		});
		oncommit();
	}

	/** Daylight, the default, is left out of the edit, as the sidecar leaves it out. */
	function setMono(field: 'film' | 'filter' | 'light', value: string) {
		onchange((e) => {
			if (!e.monochrome) return;
			if (field === 'light' && value === 'daylight') delete e.monochrome.light;
			else e.monochrome[field] = value;
		});
		oncommit();
	}

	/** Grain, kept while its size is set even at amount 0, so the size isn't lost on the way back up. */
	function setGrain(field: 'amount' | 'size', v: number) {
		onchange((e) => {
			const g = { ...e.grain, amount: e.grain?.amount ?? 0, size: e.grain?.size ?? 50, [field]: v };
			if (g.amount === 0 && g.size === 50) delete e.grain;
			else e.grain = g;
		});
	}

	const choice = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${chipLook(on)}`;
</script>

<div class="grid gap-2">
	<!-- The menu: opened with a tap and closed with a second or a choice, the chosen option on its label. -->
	<div class="flex items-center gap-1 text-xs">
		<button type="button" aria-expanded={choosing} aria-controls="medium-options" class="inline-flex min-h-control min-w-0 flex-1 items-center gap-2 rounded-control px-2.5 py-1 text-left {choosing ? CHOSEN : IDLE}" onclick={() => (choosing = !choosing)} onkeydown={(e) => { if (e.key === 'Escape' && choosing) { e.stopPropagation(); choosing = false; } }}>
			<span class={choosing ? '' : 'text-fg-2'}>Medium</span>
			<span class="min-w-0 truncate font-medium" data-medium={medium}>{MEDIA.find((m) => m.id === medium)?.label}</span>
			<svg viewBox="0 0 16 16" class="ml-auto size-3.5 shrink-0" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M5 6l3-3 3 3M5 10l3 3 3-3" /></svg>
		</button>
		<Info term={medium === 'negative' ? 'negative' : look === 'film' ? 'characteristic-curve' : 'black-and-white'} label="Medium" />
	</div>
	{#if choosing}
		<div id="medium-options" class="grid gap-1 text-xs" role="radiogroup" aria-label="Medium">
			{#each offered as m (m.id)}
				{@const on = medium === m.id}
				<button type="button" role="radio" aria-checked={on} disabled={!can(m.id)} class="flex min-h-control items-center gap-2 rounded-control px-2.5 py-1 text-left disabled:opacity-40 {chipLook(on, QUIET)}" onclick={() => setMedium(m.id)}>
					<span class="inline-block w-3 text-center" aria-hidden="true">{on ? '✓' : ''}</span>{m.label}
				</button>
			{/each}
		</div>
	{/if}
	{#if medium === 'negative'}
		{@render negative?.()}
		<!-- One of three, Colour first and by its name; the lit one tapped again stays (the owner, 2026-12-25). -->
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Rendered as</p>
		<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Rendered as">
			<button type="button" role="radio" aria-checked={look === 'colour'} class={choice(look === 'colour')} onclick={() => setLook('colour')}>Colour</button>
			{#if colourFilm || look === 'film'}
				<button type="button" role="radio" aria-checked={look === 'film'} disabled={!colourFilm} class="{choice(look === 'film')} disabled:opacity-40" onclick={() => setLook('film')}>Colour film</button>
			{/if}
			<button type="button" role="radio" aria-checked={look === 'mono'} class={choice(look === 'mono')} onclick={() => setLook('mono')}>Black &amp; white</button>
		</div>
	{/if}
	{#if edit.monochrome}
		{@const mono = edit.monochrome}
		<!-- The ⓘ beside the heading, not in it: its sheet would take the heading's capitals. -->
		<div class="flex items-center pt-1"><p class="text-xs font-medium tracking-wide text-muted uppercase">Emulsion</p><Info term="spectral-sensitivity" label="an emulsion" /></div>
		<div class="grid gap-1 text-xs" role="radiogroup" aria-label="Emulsion">
			{#each FILMS as f (f.id)}
				{@const on = mono.film === f.id}
				<button type="button" role="radio" aria-checked={on} class="flex min-h-control flex-col items-start justify-center rounded-control px-2 py-1.5 text-left {chipLook(on, QUIET)}" onclick={() => setMono('film', f.id)}>
					<span class="font-medium">{f.label}</span>
					{#if on}<span class="mt-1.5 block w-full border-t border-line pt-1.5 leading-snug text-muted-raised">{f.note}</span>{/if}
				</button>
			{/each}
		</div>
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Filter</p>
		<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Filter">
			{#each FILTERS as f (f.id)}
				<button type="button" role="radio" aria-checked={mono.filter === f.id} class={choice(mono.filter === f.id)} onclick={() => setMono('filter', f.id)}>{f.label}</button>
			{/each}
		</div>
		<Help>Yellow to red darken skies; green lightens foliage. <Info term="black-and-white" label="a filter" /></Help>
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Light</p>
		<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Light">
			{#each LIGHTS as l (l.id)}
				<button type="button" role="radio" aria-checked={(mono.light ?? 'daylight') === l.id} class={choice((mono.light ?? 'daylight') === l.id)} onclick={() => setMono('light', l.id)}>{l.label}</button>
			{/each}
		</div>
		<Help>Film has no white balance: pick the scene's light, or use the photo's white balance.</Help>
		{@render film?.()}
	{:else}
		{@render colour?.()}
	{/if}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Grain</p>
	<Slider id="grain-amount" term="grain" label="Amount" value={edit.grain?.amount ?? 0} {...span('grain.amount')} defaultValue={0} format={(v) => decimals(v)} onchange={(v) => setGrain('amount', v)} {oncommit} />
	<Slider id="grain-size" label="Size" value={edit.grain?.size ?? 50} {...span('grain.size')} defaultValue={50} format={(v) => `${Math.round(grainMicrons(v))} µm`} onchange={(v) => setGrain('size', v)} {oncommit} />
	{@render layers?.()}
	<Help>Zoom in to see grain as exported; the preview softens it.</Help>
</div>
