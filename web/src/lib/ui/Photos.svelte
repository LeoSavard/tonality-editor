<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The photos: those opened lately, and the folders Tonalité is configured for. Home with the core; with module
`video`, the Photos page Home opens (`/photos`), with `back` to return. -->
<script lang="ts">
	import { api } from '$lib/api';
	import SelectionBar from '$lib/ui/SelectionBar.svelte';
	import FolderBrowser from '$lib/ui/FolderBrowser.svelte';
	import OpenLink from '$lib/modules/immich/OpenLink.svelte';
	import Intake from '$lib/modules/intake/Intake.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { keepList } from '$lib/editor/photo-list';

	/** Set: this is the Photos page, under a Home of its own, and this is the way back to it. */
	let { back }: { back?: string } = $props();
	/** This page, where the editor's way back returns. */
	const here = $derived(back ? '/photos' : '/');

	type Recent = { assetKey: string; fileName: string; openedAt: string };
	let recent = $state<Recent[] | null>(null);
	let error = $state('');

	// ---------- choosing several photos, to give them all one look (`SelectionBar`)
	let selecting = $state(false);
	let selected = $state<string[]>([]);
	/** Bumped per photo a batch changed, so its thumbnail is fetched again. */
	let thumbVersion = $state<Record<string, number>>({});
	function toggleSelect(e: MouseEvent, key: string) {
		// Opened: the recent photos as shown are its previous and next (Recent reorders itself as each is opened).
		if (!selecting) return keepList({ items: (recent ?? []).map((r) => ({ key: r.assetKey, name: r.fileName })) });
		e.preventDefault();
		selected = selected.includes(key) ? selected.filter((k) => k !== key) : [...selected, key];
	}
	function stopSelecting() {
		(selecting = false), (selected = []);
	}
	/** The chosen photos taken off Recent (the files and their edits stay). */
	async function removeFromRecent() {
		try {
			const r = await api('/api/recent/remove', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ keys: selected }) });
			recent = await r.json();
			stopSelecting();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	$effect(() => {
		api('/api/recent')
			.then((r) => r.json())
			.then((r) => (recent = r))
			.catch((e) => (error = e instanceof Error ? e.message : String(e)));
	});

	const names = $derived(Object.fromEntries((recent ?? []).map((x) => [x.assetKey, x.fileName])));
	/** The photo as its edit renders it. */
	/** Thumbnails that have arrived: until then a shimmer stands in (docs/UX-PLAN.md, B3). */
	let shown = $state<Record<string, boolean>>({});
	const thumb = (assetKey: string) => `/api/assets/${assetKey}/thumb${thumbVersion[assetKey] ? `?v=${thumbVersion[assetKey]}` : ''}`;
</script>

<svelte:head><title>{back ? 'Photos · Tonalité' : 'Tonalité'}</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	{#if back}<a href={back} class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>{/if}
	<header class="flex items-center justify-between gap-2">
		<h1 class="text-xl">{back ? 'Photos' : 'Tonalité'}</h1>
		<nav class="flex gap-1" aria-label="Tonalité">
			<a href="/help/glossary" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Glossary</a>
			<a href="/settings" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Settings</a>
		</nav>
	</header>
	<p class="mt-2 max-w-prose text-sm text-fg-2">
		Open a photo from a folder to edit it.
		<Info term="xmp-sidecar" label="an XMP sidecar" />
	</p>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}
	<OpenLink />
	<Intake />

	{#if recent && !recent.length}
		<!-- A first visit: nothing opened yet, so the folders are the way in. -->
		<FolderBrowser {here} />
	{/if}
	{#if recent?.length}
		<div class="mt-8 mb-3 flex items-center gap-2">
			<h2 class="text-sm font-medium text-fg-2">Recent</h2>
			<button type="button" aria-pressed={selecting} class="ml-auto inline-flex min-h-control items-center px-2 text-sm text-fg-2 underline underline-offset-4" onclick={() => (selecting ? stopSelecting() : (selecting = true))}>{selecting ? 'Cancel' : 'Select'}</button>
		</div>
		<ul class="grid grid-cols-2 gap-3 sm:grid-cols-4">
			{#each recent as r (r.assetKey)}
				<li>
					<a href="/edit/{r.assetKey}{back ? `?back=${encodeURIComponent(here)}` : ''}" class="relative block overflow-hidden rounded bg-panel hover:bg-raised {selected.includes(r.assetKey) ? 'ring-2 ring-pick' : ''}" onclick={(e) => toggleSelect(e, r.assetKey)}>
						{#if selecting}
							<span class="absolute top-1.5 left-1.5 grid size-6 place-items-center rounded-full text-xs {selected.includes(r.assetKey) ? 'bg-pick text-ground' : 'bg-ground text-transparent ring-1 ring-fg-2'}" aria-hidden="true">✓</span>
							<span class="sr-only">{selected.includes(r.assetKey) ? 'Selected:' : 'Not selected:'}</span>
						{/if}
						<img src={thumb(r.assetKey)} alt="" class="aspect-[3/2] w-full object-cover {shown[r.assetKey] ? 'bg-raised' : 'animate-pulse bg-raised'}" loading="lazy" onload={() => (shown = { ...shown, [r.assetKey]: true })} />
						<span class="block truncate p-2 text-sm">{r.fileName}</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
	{#if selecting && selected.length}
		<SelectionBar keys={selected} {names} onclear={stopSelecting} onremove={removeFromRecent} ondone={(changed) => (thumbVersion = { ...thumbVersion, ...Object.fromEntries(changed.map((k) => [k, Date.now()])) })} />
	{/if}
	{#if !recent || recent.length}<FolderBrowser {here} />{/if}
</main>
