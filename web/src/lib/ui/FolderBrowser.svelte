<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Browsing folders (DESIGN.md §3, "Browsing folders"): the folders Tonalité is configured for
(`TONALITY_ROOTS`), listed one level at a time, and a photo opened by choosing it.
Names only: nothing is decoded or written by looking. -->
<script lang="ts">
	import { api } from '$lib/api';
	import { sentence } from '$lib/errors';

	type Root = { index: number; name: string };
	type Listing = { root: string; dir: string; folders: string[]; files: { name: string; size: number; modified: number; edited: boolean }[]; truncated: boolean };

	let roots = $state<Root[]>([]);
	let root = $state<number | null>(null);
	let listing = $state<Listing | null>(null);
	let busy = $state('');
	let error = $state('');

	$effect(() => {
		api('/api/folders')
			.then((r) => r.json())
			.then((r: Root[]) => (roots = r))
			.catch(() => (roots = []));
	});

	async function show(index: number, dir = '') {
		(error = ''), (root = index);
		try {
			listing = await (await api(`/api/folders/${index}/list?dir=${encodeURIComponent(dir)}`)).json();
		} catch (e) {
			error = sentence(e);
		}
	}

	async function open(name: string) {
		if (root === null || !listing) return;
		busy = name;
		try {
			const path = listing.dir ? `${listing.dir}/${name}` : name;
			const { key } = await (await api(`/api/folders/${root}/open`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ path }) })).json();
			location.href = `/edit/${key}`;
		} catch (e) {
			error = sentence(e);
			busy = '';
		}
	}

	const crumbs = $derived(listing?.dir ? listing.dir.split('/') : []);
	const mb = (b: number) => `${(b / 1e6).toFixed(1)} MB`;
</script>

{#if roots.length}
	<!-- The folders as tiles (docs/UX-PLAN.md, A4): the way in, large enough to see as one and to tap. -->
	<section class="mt-8" aria-label="Folders">
		<h2 class="mb-3 text-sm font-medium text-fg-2">{root === null ? 'Choose a folder to start' : 'Folders'}</h2>
		<div class="grid gap-2 sm:grid-cols-2">
			{#each roots as r (r.index)}
				<button
					type="button"
					aria-pressed={root === r.index}
					aria-label={r.name}
					class="flex min-h-14 items-center gap-3 rounded-lg px-4 text-left text-base {root === r.index ? 'bg-fg text-ground' : 'bg-panel text-fg hover:bg-raised'}"
					onclick={() => show(r.index)}
				>
					<span aria-hidden="true" class="text-xl">📁</span>
					<span class="min-w-0 flex-1 truncate">{r.name}</span>
				</button>
			{/each}
		</div>
		{#if listing && root !== null}
			<nav class="mt-4 mb-2 flex flex-wrap items-center gap-x-1 text-sm text-fg-2" aria-label="Folder">
				<button type="button" class="min-h-control underline underline-offset-4" onclick={() => show(root!)}>{listing.root}</button>
				{#each crumbs as c, i (i)}
					<span aria-hidden="true">/</span>
					<button type="button" class="min-h-control underline underline-offset-4" onclick={() => show(root!, crumbs.slice(0, i + 1).join('/'))}>{c}</button>
				{/each}
			</nav>
			<ul class="grid gap-1 text-sm">
				{#each listing.folders as f (f)}
					<li><button type="button" class="flex min-h-control w-full items-center truncate rounded-control bg-panel px-3 text-left hover:bg-raised" onclick={() => show(root!, listing!.dir ? `${listing!.dir}/${f}` : f)}>📁 {f}</button></li>
				{/each}
				{#each listing.files as f (f.name)}
					<li>
						<button type="button" class="flex min-h-control w-full items-center gap-2 rounded-control bg-raised px-3 text-left hover:bg-raised disabled:opacity-50" disabled={!!busy} onclick={() => open(f.name)}>
							<span class="min-w-0 flex-1 truncate">{f.name}</span>
							{#if f.edited}<span class="rounded-full bg-raised px-2 py-0.5 text-xs text-fg-2" title="Its edit is in an XMP sidecar beside it">edited</span>{/if}
							<span class="text-xs text-fg-2">{busy === f.name ? 'Opening…' : mb(f.size)}</span>
						</button>
					</li>
				{/each}
			</ul>
			{#if !listing.folders.length && !listing.files.length}<p class="text-sm text-fg-2">Nothing to open here.</p>{/if}
			{#if listing.truncated}<p class="mt-2 text-xs text-fg-2">This folder holds more than can be listed; the first 5,000 are shown.</p>{/if}
		{/if}
		{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}
	</section>
{/if}
