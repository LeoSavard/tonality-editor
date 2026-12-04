<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Black and white, and grain (DESIGN.md §7): the light as a film type sees it, through a filter on the lens, under
the scene's light; and grain, in colour or not. With the `film` module it is the film section too: a scanned
negative's inversion at the top, and colour film as a third look beside colour and black and white. -->
<script lang="ts">
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import { grainMicrons } from '$lib/state/edit-view';
	import type { SectionProps } from './section';
	import type { EditParams } from '$lib/generated/edit/EditParams';
	import type { Snippet } from 'svelte';

	/** What the `film` module adds where it is built in: `negative` above everything — a scanned negative's
	 *  inversion; `film` to black and white — a stock, the developer; `colourFilm`, which starts colour film on an
	 *  edit, offering it as a look, and `colour`, its controls; `layers` to grain. */
	let {
		edit,
		onchange,
		oncommit,
		negative,
		film,
		colourFilm,
		colour,
		layers
	}: SectionProps & { negative?: Snippet; film?: Snippet; colourFilm?: (e: EditParams) => void; colour?: Snippet; layers?: Snippet } = $props();

	/** The look: colour, colour film (an edit's film rendering, module `film`), or black and white. */
	const look = $derived(edit.monochrome ? 'mono' : edit.film ? 'film' : 'colour');

	/** The film types `tonality_color::spectral` knows, and what each does to colours. */
	const FILMS = [
		{ id: 'panchromatic', label: 'Panchromatic', note: 'Classic black-and-white film, as a class: sees every colour, a little more of blue, reds somewhat darker than the eye sees them.' },
		{ id: 'panchromatic-extended', label: 'Extended red', note: 'Modern flat-grain film, as a class: flatter, sees further into the red, so skin and reds come out lighter.' },
		{ id: 'orthochromatic', label: 'Orthochromatic', note: 'Blind to red: reds and lips go dark, skies stay bright, skin shows every freckle.' },
		{ id: 'blue-sensitive', label: 'Blue-sensitive', note: 'Wet collodion and the earliest plates: sees only blue, so warm colours go near black and blue skies blow out. Real plates also saw ultraviolet, which no camera records.' }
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
	function setLook(to: 'colour' | 'film' | 'mono') {
		if (to === look) return;
		onchange((e) => {
			if (to === 'mono') {
				e.monochrome = { film: 'panchromatic', filter: 'none' };
				return;
			}
			delete e.monochrome;
			if (to === 'colour') delete e.film;
			else colourFilm?.(e);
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

	const choice = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${on ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}`;
</script>

<div class="grid gap-2">
	{@render negative?.()}
	<div class="flex flex-wrap items-center gap-1.5 text-xs" role="radiogroup" aria-label="Look">
		<button type="button" role="radio" aria-checked={look === 'colour'} class={choice(look === 'colour')} onclick={() => setLook('colour')}>Colour</button>
		{#if colourFilm || look === 'film'}
			<button type="button" role="radio" aria-checked={look === 'film'} class={choice(look === 'film')} disabled={!colourFilm} onclick={() => setLook('film')}>Colour film</button>
		{/if}
		<button type="button" role="radio" aria-checked={look === 'mono'} class={choice(look === 'mono')} onclick={() => setLook('mono')}>Black &amp; white</button>
	</div>
	{#if edit.monochrome}
		{@const mono = edit.monochrome}
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Film type</p>
		<div class="grid gap-1 text-xs" role="radiogroup" aria-label="Film type">
			{#each FILMS as f (f.id)}
				{@const on = mono.film === f.id}
				<button type="button" role="radio" aria-checked={on} class="flex min-h-control flex-col items-start justify-center rounded-control px-2 py-1.5 text-left {on ? 'bg-raised text-fg' : 'text-fg-2 hover:bg-raised/60'}" onclick={() => setMono('film', f.id)}>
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
		<Help>A filter on the lens lets its own colour through: yellow and orange darken skies a little and a lot, red darkens them to drama and lightens skin, green lightens foliage and darkens lips.</Help>
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Light</p>
		<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Light">
			{#each LIGHTS as l (l.id)}
				<button type="button" role="radio" aria-checked={(mono.light ?? 'daylight') === l.id} class={choice((mono.light ?? 'daylight') === l.id)} onclick={() => setMono('light', l.id)}>{l.label}</button>
			{/each}
		</div>
		<Help>Film has no white balance: under a tungsten bulb it gets plenty of red and little blue, so reds and skin print lighter and blues darker than in daylight. From white balance takes the light the white balance names.</Help>
		<Help>Each colour's spectrum is estimated from the photo, then seen as the film type would: the types are their classes' sensitivities, not any one stock.</Help>
		{@render film?.()}
	{:else}
		{@render colour?.()}
	{/if}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Grain</p>
	<Slider id="grain-amount" term="grain" label="Amount" value={edit.grain?.amount ?? 0} min={0} max={100} defaultValue={0} format={(v) => decimals(v)} onchange={(v) => setGrain('amount', v)} {oncommit} />
	<Slider id="grain-size" label="Size" value={edit.grain?.size ?? 50} min={0} max={100} defaultValue={50} format={(v) => `${Math.round(grainMicrons(v))} µm`} onchange={(v) => setGrain('size', v)} {oncommit} />
	{@render layers?.()}
	<Help>Size is a grain on a 35 mm negative, so it keeps its share of the picture at any size. The preview, smaller than the photo, shows grain softer than the export does; zoom in to see it as exported.</Help>
</div>
