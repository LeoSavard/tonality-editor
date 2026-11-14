<!-- SPDX-License-Identifier: Apache-2.0
Home: the photos opened lately, and the folders Sidecar is configured for. -->
<script lang="ts">
	import { api } from '$lib/api';
	import SelectionBar from '$lib/ui/SelectionBar.svelte';
	import FolderBrowser from '$lib/ui/FolderBrowser.svelte';
	import OpenLink from '$lib/modules/immich/OpenLink.svelte';
	import Intake from '$lib/modules/immich/Intake.svelte';

	type Recent = { assetKey: string; fileName: string; openedAt: string };
	let recent = $state<Recent[] | null>(null);
	let error = $state('');

	// ---------- choosing several photos, to give them all one look (`SelectionBar`)
	let selecting = $state(false);
	let selected = $state<string[]>([]);
	/** Bumped per photo a batch changed, so its thumbnail is fetched again. */
	let thumbVersion = $state<Record<string, number>>({});
	function toggleSelect(e: MouseEvent, key: string) {
		if (!selecting) return;
		e.preventDefault();
		selected = selected.includes(key) ? selected.filter((k) => k !== key) : [...selected, key];
	}
	function stopSelecting() {
		(selecting = false), (selected = []);
	}

	$effect(() => {
		api('/api/recent')
			.then((r) => r.json())
			.then((r) => (recent = r))
			.catch((e) => (error = e instanceof Error ? e.message : String(e)));
	});

	const names = $derived(Object.fromEntries((recent ?? []).map((x) => [x.assetKey, x.fileName])));
	/** The photo as its edit renders it. */
	const thumb = (assetKey: string) => `/api/assets/${assetKey}/thumb${thumbVersion[assetKey] ? `?v=${thumbVersion[assetKey]}` : ''}`;
</script>

<svelte:head><title>Sidecar</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-[#161616] px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-[#f4f4f4]">
	<header class="flex items-baseline justify-between">
		<h1 class="text-xl">Sidecar</h1>
		<a href="/settings" class="text-sm text-[#c6c6c6] underline underline-offset-4">Settings</a>
	</header>
	<p class="mt-2 text-sm text-fg-2">Open a photo from one of the folders below. Edits are kept beside each photo, in an XMP sidecar; the photo itself is never changed.</p>
	{#if error}<p class="mt-2 text-sm text-danger">{error}</p>{/if}
	<OpenLink />
	<Intake />

	<div class="mt-8 mb-3 flex items-baseline gap-2">
		<h2 class="text-sm font-medium text-[#c6c6c6]">Recent</h2>
		{#if recent?.length}
			<button type="button" aria-pressed={selecting} class="ml-auto text-xs text-fg-2 underline underline-offset-4" onclick={() => (selecting ? stopSelecting() : (selecting = true))}>{selecting ? 'Cancel' : 'Select'}</button>
		{/if}
	</div>
	{#if recent?.length}
		<ul class="grid grid-cols-2 gap-3 sm:grid-cols-4">
			{#each recent as r (r.assetKey)}
				<li>
					<a href="/edit/{r.assetKey}" class="relative block overflow-hidden rounded bg-[#262626] hover:bg-[#393939] {selected.includes(r.assetKey) ? 'ring-2 ring-fg' : ''}" onclick={(e) => toggleSelect(e, r.assetKey)}>
						{#if selecting}
							<span class="absolute top-1.5 left-1.5 grid size-5 place-items-center rounded-full text-xs {selected.includes(r.assetKey) ? 'bg-fg text-ground' : 'bg-ground/70 text-transparent ring-1 ring-fg-2'}" aria-hidden="true">✓</span>
							<span class="sr-only">{selected.includes(r.assetKey) ? 'Selected:' : 'Not selected:'}</span>
						{/if}
						<img src={thumb(r.assetKey)} alt="" class="aspect-[3/2] w-full bg-[#1f1f1f] object-cover" loading="lazy" />
						<span class="block truncate p-2 text-sm">{r.fileName}</span>
					</a>
				</li>
			{/each}
		</ul>
	{:else if recent}
		<p class="text-sm text-[#8d8d8d]">Photos you open appear here.</p>
	{/if}
	{#if selecting && selected.length}
		<SelectionBar keys={selected} {names} onclear={stopSelecting} ondone={(changed) => (thumbVersion = { ...thumbVersion, ...Object.fromEntries(changed.map((k) => [k, Date.now()])) })} />
	{/if}
	<FolderBrowser />
</main>
