<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Browsing folders (DESIGN.md §3, "Browsing folders"): the folders Tonalité is configured for
(`TONALITY_ROOTS`), listed one level at a time, and a photo opened by choosing it.
Names only: nothing is decoded or written by looking. A lone root opens itself, as the clip browser's does, and the
folder last looked in is opened again on coming back (remembered per device); the editor's way back returns to it
(`#folders`), and the folder's photos are its previous and next (`$lib/editor/photo-list`). -->
<script lang="ts">
	import { chipLook } from '$lib/ui/kit/look';
	import { tick } from 'svelte';
	import { api } from '$lib/api';
	import { sentence } from '$lib/errors';
	import { keepList, pathIn } from '$lib/editor/photo-list';

	/** The page these folders are on (`/`, or `/photos` with module `video`): where the editor's way back returns. */
	let { here = '/' }: { here?: string } = $props();

	type Root = { index: number; name: string };
	type Listing = { root: string; dir: string; folders: string[]; files: { name: string; size: number; modified: number; edited: boolean }[]; truncated: boolean };

	let roots = $state<Root[]>([]);
	let root = $state<number | null>(null);
	let listing = $state<Listing | null>(null);
	let busy = $state('');
	let error = $state('');

	let section = $state<HTMLElement>();

	// ---------- the folder last looked in, per device
	const LAST_KEY = 'tonality.lastFolder';
	function lastFolder(): { root: number; dir: string } | null {
		try {
			const v = JSON.parse(localStorage.getItem(LAST_KEY) ?? 'null');
			return v && typeof v.root === 'number' && typeof v.dir === 'string' ? v : null;
		} catch {
			return null;
		}
	}
	function rememberFolder(index: number, dir: string) {
		try {
			localStorage.setItem(LAST_KEY, JSON.stringify({ root: index, dir }));
		} catch {
			// Remembered for this visit only.
		}
	}

	/** The clips' stills (module `video`): a root of the server's own (`STILLS` in crates/api/src/video.rs), not a library. */
	const STILLS = 'Video stills';

	$effect(() => {
		api('/api/folders')
			.then((r) => r.json())
			.then(async (r: Root[]) => {
				roots = r;
				const last = lastFolder();
				// The folder last looked in, or the only library there is; a folder gone since opens its root.
				const libraries = r.filter((x) => x.name !== STILLS);
				if (last && r.some((x) => x.index === last.root)) {
					if (!(await show(last.root, last.dir)) && last.dir) await show(last.root);
				} else if (libraries.length === 1) await show(libraries[0].index);
				// Back from a photo chosen here: the folder in view again, where it was chosen.
				if (listing && location.hash === '#folders') {
					await tick();
					section?.scrollIntoView({ block: 'start' });
				}
			})
			.catch(() => (roots = []));
	});

	/** List a folder: true when it could be. */
	async function show(index: number, dir = ''): Promise<boolean> {
		(error = ''), (root = index);
		try {
			listing = await (await api(`/api/folders/${index}/list?dir=${encodeURIComponent(dir)}`)).json();
			rememberFolder(index, dir);
			return true;
		} catch (e) {
			error = sentence(e);
			return false;
		}
	}

	async function open(name: string) {
		if (root === null || !listing) return;
		busy = name;
		try {
			const { key } = await (await api(`/api/folders/${root}/open`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ path: pathIn(listing, name) }) })).json();
			// The folder's photos, for the editor's previous and next; each is opened by its path as it is reached.
			keepList({ folder: { root, dir: listing.dir }, items: listing.files.map((f) => (f.name === name ? { name, key } : { name: f.name })) });
			location.href = `/edit/${key}?back=${encodeURIComponent(`${here}#folders`)}`;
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
	<section bind:this={section} id="folders" class="mt-8 scroll-mt-4" aria-label="Folders">
		<h2 class="mb-3 text-sm font-medium text-fg-2">{root === null ? 'Choose a folder to start' : 'Folders'}</h2>
		<div class="grid gap-2 sm:grid-cols-2">
			{#each roots as r (r.index)}
				<button
					type="button"
					aria-pressed={root === r.index}
					aria-label={r.name}
					class="flex min-h-14 items-center gap-3 rounded-lg px-4 text-left text-base {chipLook(root === r.index, 'border border-transparent bg-panel text-fg hover:bg-raised')}"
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
			<!-- One column no wider than the page: a long name (a video still's folder is named by its clip's key) is cut
			     short, never pushing the page sideways on a phone. -->
			<ul class="grid grid-cols-[minmax(0,1fr)] gap-1 text-sm">
				{#each listing.folders as f (f)}
					<li><button type="button" class="flex min-h-control w-full items-center rounded-control bg-panel px-3 text-left hover:bg-raised" onclick={() => show(root!, listing!.dir ? `${listing!.dir}/${f}` : f)}><span class="min-w-0 truncate">📁 {f}</span></button></li>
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
