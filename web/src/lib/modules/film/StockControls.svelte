<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Black and white's stock and development (module `film`; DESIGN.md §7, "Stocks" and "Developers"): a stock this
install has imported from its maker's datasheet (docs/STOCKS.md), in place of the film type's class; the
developer; and N+/N− development. Importing, exporting and removing stock files are here too. -->
<script lang="ts">
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import type { SectionProps } from '$lib/ui/sections/section';
	import { CLASSES, fileUrl, importStock, isMissing, list, removeStock, type StockInfo } from './stocks';

	let { edit, onchange, oncommit }: SectionProps = $props();

	/** The developers `tonality_color::developer` knows, and what each does. Generic, as developers are. */
	const DEVELOPERS = [
		{ id: 'standard', label: 'Standard', note: 'A general-purpose developer: the film as its datasheet shows it.' },
		{ id: 'fine-grain', label: 'Fine grain', note: 'A solvent developer: smaller, smoother grain.' },
		{ id: 'acutance', label: 'High acutance', note: 'A dilute sharp developer: crisp edges, grain shown off.' },
		{ id: 'compensating', label: 'Compensating', note: 'Two-bath or stand development: highlights held back, broad halos of local contrast at edges.' },
		{ id: 'staining', label: 'Staining', note: 'A pyro developer: highlights held and their grain hidden by the stain, edges a little sharper.' }
	];

	let stocks = $state<StockInfo[]>([]);
	let listed = $state(false);
	let error = $state('');
	let busy = $state(false);
	let input: HTMLInputElement | undefined = $state();

	$effect(() => {
		list()
			.then((l) => (stocks = l.filter((s) => s.kind === 'black-and-white')))
			.catch(() => (stocks = []))
			.finally(() => (listed = true));
	});

	const mono = $derived(edit.monochrome);
	const named = $derived(mono && !CLASSES.includes(mono.film) ? mono.film : null);
	const chosen = $derived(named ? stocks.find((s) => s.id === named) : undefined);

	function choose(id: string | null) {
		onchange((e) => {
			if (!e.monochrome) return;
			// No stock: back to the class the film type section offers first.
			e.monochrome.film = id ?? 'panchromatic';
		});
		oncommit();
	}

	function setDeveloper(id: string) {
		onchange((e) => {
			if (!e.monochrome) return;
			if (id === 'standard') delete e.monochrome.developer;
			else e.monochrome.developer = id;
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
			stocks = (await list()).filter((s) => s.kind === 'black-and-white');
			if (info.kind === 'black-and-white' && mono) choose(info.id);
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

	const zone = (v: number) => (v === 0 ? 'N (normal)' : `N${v > 0 ? '+' : '−'}${decimals(Math.abs(v), 1)}`);
	/** Black and white printed or made as (`tonality_color::process`). */
	const PROCESSES = [
		{ id: '', label: 'Silver gelatin', note: 'A black-and-white print on paper, as the film renders it.' },
		{ id: 'cyanotype', label: 'Cyanotype', note: 'Prussian blue on cotton paper: the iron process, its blue and its short range of tones computed from the pigment and the paper.' },
		{ id: 'tintype', label: 'Tintype', note: 'Collodion silver on black-japanned iron, a direct positive: warm grey on black, three and a half stops. Collodion saw only blue — pair it with the Blue-sensitive film type.' }
	];
	const choice = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${on ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}`;
</script>

{#if mono}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Stock</p>
	<div class="flex flex-wrap gap-1.5 text-xs" role="radiogroup" aria-label="Stock">
		<button type="button" role="radio" aria-checked={!named} class={choice(!named)} onclick={() => choose(null)}>None</button>
		{#each stocks as s (s.id)}
			<button type="button" role="radio" aria-checked={named === s.id} class={choice(named === s.id)} onclick={() => choose(s.id)}>{s.name}</button>
		{/each}
	</div>
	{#if named && !chosen && (listed || isMissing(named))}
		<p class="text-xs text-warning" role="status">This edit names the stock “{named}”, which this install doesn't have: the photo isn't shown until its file is imported, or the edit goes on without it.</p>
	{:else if chosen}
		<Help>
			{chosen.maker}, from {chosen.sheet.title}{chosen.sheet.publication ? ` (${chosen.sheet.publication})` : ''}, {chosen.sheet.date}: its spectral sensitivity and characteristic curve.
			<a class="underline" href={fileUrl(chosen.id)} download>Export the file</a> ·
			<button type="button" class="underline disabled:opacity-40" disabled={busy} onclick={() => remove(chosen.id)}>Remove from this install</button>
		</Help>
	{:else}
		<Help>A stock is read from its maker's datasheet into a stock file and imported here; Tonalité ships none (<a class="underline" href="/help/stocks">how to make one</a>).</Help>
	{/if}
	<div class="flex items-center gap-2 text-xs">
		<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 disabled:opacity-40" disabled={busy} onclick={() => input?.click()}>Import a stock file…</button>
		<input bind:this={input} type="file" accept=".json,application/json" class="hidden" aria-label="Stock file" onchange={pick} />
	</div>
	{#if error}<p class="text-xs text-danger" role="alert">{error}</p>{/if}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Developer</p>
	<div class="grid gap-1 text-xs" role="radiogroup" aria-label="Developer">
		{#each DEVELOPERS as d (d.id)}
			{@const on = (mono.developer ?? 'standard') === d.id}
			<button type="button" role="radio" aria-checked={on} class="flex min-h-control flex-col items-start justify-center rounded-control px-2 py-1.5 text-left {on ? 'bg-raised text-fg' : 'text-fg-2 hover:bg-raised/60'}" onclick={() => setDeveloper(d.id)}>
				<span class="font-medium">{d.label}</span>
				{#if on}<span class="mt-1.5 block w-full border-t border-line pt-1.5 leading-snug text-muted-raised">{d.note}</span>{/if}
			</button>
		{/each}
	</div>
	<Slider id="mono-development" term="developer" label="Development" value={mono.development ?? 0} min={-2} max={2} step={0.5} defaultValue={0} bipolar format={zone} onchange={(v) => onchange((e) => { if (!e.monochrome) return; if (v === 0) delete e.monochrome.development; else e.monochrome.development = v; })} {oncommit} />
	<Help>Longer development (N+) gives the negative more contrast above the shadows and coarser grain; shorter (N−) less, for a scene too contrasty to hold.</Help>
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Print</p>
	<div class="flex flex-wrap items-center gap-1.5 text-xs" role="radiogroup" aria-label="Print">
		{#each PROCESSES as p (p.id)}
			<button type="button" role="radio" aria-checked={(mono.process ?? '') === p.id} class={choice((mono.process ?? '') === p.id)} onclick={() => { onchange((e) => { if (!e.monochrome) return; if (p.id) e.monochrome.process = p.id; else delete e.monochrome.process; }); oncommit(); }}>{p.label}</button>
		{/each}
	</div>
	<p class="text-xs text-muted">{PROCESSES.find((p) => p.id === (mono.process ?? ''))?.note}</p>
{/if}
