<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
One export of a timeline, as History and Exports show it: "Exported · AV1 · 0:26" (with its frame and, in Exports,
when), then Play and Download while the server has its film; "Exporting, 40 %" while it is made, with Cancel; why it
failed; that it was cancelled; or that its film is gone, with nothing to play. -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import type { Exported } from '../timeline';

	let { export: x, dated = false, oncancel }: { export: Exported; dated?: boolean; oncancel?: (job: string) => void } = $props();
	let playing = $state(false);

	/** A length as minutes and seconds: "0:26". */
	const length = (s: number) => `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, '0')}`;
	const codec = (c: string) => (c === 'hevc' ? 'HEVC' : c === 'av1' ? 'AV1' : c.toUpperCase());
	const when = (ms: number) => new Date(ms).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
	const name = $derived(`${x.state === 'exporting' ? 'Exporting' : x.state === 'cancelled' ? 'Cancelled' : 'Exported'} · ${codec(x.codec)} · ${length(x.duration)}`);
</script>

<div class="grid gap-2" data-export={x.id}>
	<div class="flex items-center gap-2">
		<span class="min-w-0 flex-1">
			<span class="block truncate text-sm text-fg">{name}</span>
			<span class="block truncate text-xs text-muted tabular-nums">
				{#if dated}{when(x.created)} · {/if}{x.width} × {x.height}{x.bytes ? ` · ${(x.bytes / 1e6).toFixed(1)} MB` : ''}
				{#if x.state === 'exporting'} · {Math.round((x.progress ?? 0) * 100)} %{/if}
				{#if x.state === 'gone'} · gone from the server: export this version again{/if}
			</span>
			{#if x.state === 'failed'}<span class="block text-xs text-danger">Failed: {x.message}</span>{/if}
		</span>
		{#if x.state === 'exporting' && oncancel}
			<Button variant="quiet" onclick={() => oncancel(x.id)}>Cancel</Button>
		{/if}
		{#if x.state === 'ready' && x.download}
			<Button variant="quiet" onclick={() => (playing = !playing)}>{playing ? 'Close' : 'Play'}</Button>
			<a href="{x.download}?download=1" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Download</a>
		{/if}
	</div>
	{#if playing && x.state === 'ready' && x.download}
		<!-- A film of one's own has no captions to give. -->
		<!-- svelte-ignore a11y_media_has_caption -->
		<video class="w-full rounded-photo bg-black" src={x.download} controls playsinline autoplay></video>
	{/if}
</div>
