<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Colour film rendering (module `film`; DESIGN.md §7, "Film" and "Colour film, spectrally"): each colour channel
through its own curve, as a colour film's layers each have theirs, with interlayer effects and halation; or a
colour stock this install has imported (docs/STOCKS.md), rendered from its datasheet end to end. The controls of
the Colour film look (`MonoSection`), for a RAW; `startColourFilm` turns it on. -->
<script lang="ts">
	import More from '$lib/ui/kit/More.svelte';
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import type { SectionProps } from '$lib/ui/sections/section';
	import { fileUrl, importStock, inHand, isUnmeasured, list, removeStock, type StockInfo } from './stocks';

	let { edit, onchange, oncommit, developed }: SectionProps & { developed: boolean } = $props();

	/** The scene's light, as `tonality_color::spectral::light` knows it. */
	const LIGHTS = [
		{ id: 'daylight', label: 'Daylight' },
		{ id: 'tungsten', label: 'Tungsten' },
		{ id: 'white-balance', label: 'From white balance' }
	];

	let stocks = $state<StockInfo[]>([]);
	let listed = $state(false);
	let error = $state('');
	let busy = $state(false);
	let input: HTMLInputElement | undefined = $state();

	const colour = (l: StockInfo[]) => l.filter((s) => s.kind === 'colour');
	$effect(() => {
		list()
			.then((l) => (stocks = colour(l)))
			.catch(() => (stocks = []))
			.finally(() => (listed = true));
	});

	const film = $derived(edit.film);
	const named = $derived(film?.stock || null);
	const chosen = $derived(named ? stocks.find((s) => s.id === named) : undefined);
	/** Bumped when the named stock lands or is known not to render: the stock cache is not reactive itself. */
	let landed = $state(0);
	const unmeasured = $derived.by(() => {
		void landed;
		void stocks;
		if (!named) return false;
		inHand(named, () => landed++);
		return isUnmeasured(named);
	});

	/** The stock the rendering names, or none for the per-channel curves. */
	function choose(id: string | null) {
		onchange((e) => {
			if (!e.film) return;
			if (id) e.film.stock = id;
			else delete e.film.stock;
		});
		oncommit();
	}

	/** Daylight, the default, is left out of the edit, as the sidecar leaves it out. */
	function setLight(id: string) {
		onchange((e) => {
			if (!e.film) return;
			if (id === 'daylight') delete e.film.light;
			else e.film.light = id;
		});
		oncommit();
	}

	async function pick(e: Event) {
		const file = (e.currentTarget as HTMLInputElement).files?.[0];
		if (!file) return;
		busy = true;
		error = '';
		try {
			const info = await importStock(file);
			stocks = colour(await list());
			if (info.kind === 'colour' && film) choose(info.id);
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
		} finally {
			busy = false;
			if (input) input.value = '';
		}
	}

	async function remove(id: string) {
		busy = true;
		await removeStock(id);
		stocks = stocks.filter((s) => s.id !== id);
		busy = false;
	}

	const choice = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${on ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}`;
</script>

{#if developed}
	{#if film}<Help>Film rendering works on a RAW's light; this photo is a developed file, so it is shown without.</Help>{/if}
{:else}
	{#if film}
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Colour stock</p>
		<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Colour stock">
			<button type="button" role="radio" aria-checked={!named} class={choice(!named)} onclick={() => choose(null)}>None</button>
			{#each stocks as s (s.id)}
				<button type="button" role="radio" aria-checked={named === s.id} class={choice(named === s.id)} onclick={() => choose(s.id)}>{s.name}</button>
			{/each}
		</div>
		{#if unmeasured}
			<p class="text-xs text-warning" role="status">This install has the file for “{chosen?.name ?? named}” but can't render it: a colour stock is measured through two published standards its operator supplies (<a class="underline" href="/help/stocks">how</a>), and none are configured. The photo isn't shown until they are, or the edit goes on without the stock.</p>
		{:else if named && !chosen && listed}
			<p class="text-xs text-warning" role="status">This edit names the stock “{named}”, which this install doesn't have: the photo isn't shown until its file is imported, or the edit goes on without it.</p>
		{:else if chosen}
			<Help>
				{chosen.maker}, from {chosen.sheet.title}{chosen.sheet.publication ? ` (${chosen.sheet.publication})` : ''}, {chosen.sheet.date}: each layer's spectral sensitivity and characteristic curve, the dyes those densities call for, and the slide seen on a light table. It keeps a slide's density, so it reads darker than the neutral rendering.
				<a class="underline" href={fileUrl(chosen.id)} download>Export the file</a> ·
				<button type="button" class="underline disabled:opacity-40" disabled={busy} onclick={() => remove(chosen.id)}>Remove from this install</button>
			</Help>
		{:else}
			<Help>Without a stock, film's way with light and not any one film: each channel through its own curve. A stock is read from its maker's datasheet into a stock file and imported here; Tonalité ships none (<a class="underline" href="/help/stocks">how to make one</a>).</Help>
		{/if}
		<div class="flex items-center gap-2 text-xs">
			<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 disabled:opacity-40" disabled={busy} onclick={() => input?.click()}>Import a stock file…</button>
			<input bind:this={input} type="file" accept=".json,application/json" class="hidden" aria-label="Colour stock file" onchange={pick} />
		</div>
		{#if error}<p class="text-xs text-danger" role="alert">{error}</p>{/if}
		<Slider id="film-amount" term="characteristic-curve" label="Amount" value={film.amount} min={0} max={100} defaultValue={100} format={(v) => `${decimals(v)} %`} onchange={(v) => onchange((e) => { if (e.film) e.film.amount = v; })} {oncommit} />
		{#if named}
			<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">The scene's light</p>
			<div class="flex flex-wrap items-center gap-1.5 text-xs" role="radiogroup" aria-label="The scene's light">
				{#each LIGHTS as l (l.id)}
					{@const on = (film.light ?? 'daylight') === l.id}
					<button type="button" role="radio" aria-checked={on} class={choice(on)} onclick={() => setLight(l.id)}>{l.label}</button>
				{/each}
			</div>
			<Help>Colour film is not white balanced: it sees the surface's own colour times the light. The stock's own curves set the tones; Blacks and Whites then place what comes out, as you would a scanned slide.</Help>
		{:else}
			<More name="film" label="Interlayer effects, halation">
				<Slider id="film-interlayer" term="interlayer-effects" label="Interlayer effects" value={film.interlayer} min={0} max={100} defaultValue={45} format={(v) => decimals(v)} onchange={(v) => onchange((e) => { if (e.film) e.film.interlayer = v; })} {oncommit} />
				<Slider id="film-halation" term="halation" label="Halation" value={film.halation ?? 0} min={0} max={100} defaultValue={0} format={(v) => decimals(v)} onchange={(v) => onchange((e) => { if (!e.film) return; if (v === 0) delete e.film.halation; else e.film.halation = v; })} {oncommit} />
			</More>
			<Help>Each colour gets its own tone curve, so highlights fade to white and midtones gain colour. Interlayer effects spread colours apart as film's layers hold each other back; greys stay grey. Halation is light that crossed the film, reflected off the back of its base and exposed the red layer again: a red glow just beside bright things. 100 is a film with no anti-halation backing.</Help>
		{/if}
	{/if}
{/if}
