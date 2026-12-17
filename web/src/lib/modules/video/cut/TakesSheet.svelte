<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The + menu's Import from takes: the takes the phone sent (`/api/video/takes`), each film this server has read as a
clip offered with +, as the phone's `ClipPicker` offers its takes. A film added goes to the waiting area, its + a check
for a moment; the row says how often its clip is waiting or in the timeline already. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import CutIcon from './CutIcon.svelte';
	import { clip as loadClip, takes as loadTakes, type Take } from '../video';
	import type { Editor } from './editor.svelte';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();
	let takes = $state<Take[] | null>(null);
	let failed = $state('');
	let added = $state<string | null>(null);

	onMount(async () => {
		try {
			takes = (await loadTakes()) ?? [];
		} catch (e) {
			failed = e instanceof Error ? e.message : String(e);
		}
	});
	/** How often clip `key` is waiting or in the timeline. */
	function used(key: string): number {
		const t = editor.timeline;
		return editor.waiting.filter((w) => w.key === key).length + (t ? t.items.filter((i) => i.key === key).length + (t.overlays ?? []).filter((o) => o.key === key).length : 0);
	}
	async function add(key: string) {
		try {
			const r = await loadClip(key);
			editor.waitClip(r.clip);
			added = key;
			setTimeout(() => added === key && (added = null), 1000);
		} catch (e) {
			failed = e instanceof Error ? e.message : String(e);
		}
	}
	const films = $derived((takes ?? []).flatMap((t) => t.films.filter((f) => f.key).map((f) => ({ take: t.path.split('/').slice(-2).join(' / '), file: f.file, key: f.key! }))));
</script>

<Sheet title="Import from takes" {onclose}>
	{#if failed}<p class="mb-2 text-sm text-danger" role="alert">{failed}</p>{/if}
	{#if !takes}
		<p class="text-sm text-fg-2">Looking for takes…</p>
	{:else if !films.length}
		<p class="text-sm text-fg-2">No developed takes yet: send a take from the phone, and develop it on the Videos page.</p>
	{:else}
		<ul class="grid gap-2">
			{#each films as f (f.key)}
				{@const n = used(f.key)}
				<li class="flex items-center gap-3 rounded-card bg-raised p-2">
					{#if editor.thumb(f.key, 0, 192)}
						<img src={editor.thumb(f.key, 0, 192)} alt="" class="aspect-video w-24 shrink-0 rounded-photo bg-panel object-cover" loading="lazy" />
					{:else}
						<span class="grid aspect-video w-24 shrink-0 place-items-center rounded-photo bg-panel"><CutIcon name="takes" /></span>
					{/if}
					<span class="min-w-0 flex-1">
						<span class="block truncate text-sm text-fg">{f.take}</span>
						<span class="block truncate text-xs text-fg-2">{f.file}</span>
						{#if n}<span class="block text-xs text-pick">{n === 1 ? 'On the timeline or waiting' : `On the timeline or waiting ×${n}`}</span>{/if}
					</span>
					<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control border border-line bg-raised text-fg" aria-label="Add {f.take} to the waiting area" onclick={() => add(f.key)}>
						{#if added === f.key}✓{:else}<CutIcon name="plus" />{/if}
					</button>
				</li>
			{/each}
		</ul>
	{/if}
</Sheet>
