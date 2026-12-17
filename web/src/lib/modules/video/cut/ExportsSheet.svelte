<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline's exports (the ⋯ menu's Exports, the phone's `ExportsSheet`): those made from this device, the latest
first, each played here or downloaded. The export under way shows its progress at the top. -->
<script lang="ts">
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import type { Editor } from './editor.svelte';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();
	let playing = $state<string | null>(null);
	const when = (ms: number) => new Date(ms).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
</script>

<Sheet title="Exports" {onclose}>
	<div class="grid gap-3">
		{#if editor.exportLine}
			<div class="grid gap-1">
				<p class="text-sm text-fg-2 tabular-nums">{editor.exportLine}</p>
				{#if editor.exporting}
					<div class="h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-label="Exporting" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(editor.exportShare * 100)}>
						<div class="h-full bg-pick" style="width: {editor.exportShare * 100}%"></div>
					</div>
				{/if}
			</div>
		{/if}
		{#if !editor.exports.length}
			<p class="text-sm text-fg-2">Nothing exported yet.</p>
		{/if}
		<ul class="grid gap-2">
			{#each editor.exports as x (x.download)}
				<li class="grid gap-2 rounded-card bg-raised p-2">
					<div class="flex items-center gap-2">
						<span class="min-w-0 flex-1">
							<span class="block truncate text-sm text-fg">{x.file}</span>
							<span class="block text-xs text-muted tabular-nums">{when(x.at)} · {x.width} × {x.height} · {(x.bytes / 1e6).toFixed(1)} MB</span>
						</span>
						<Button variant="quiet" onclick={() => (playing = playing === x.download ? null : x.download)}>{playing === x.download ? 'Close' : 'Play'}</Button>
						<a href="{x.download}?download=1" class="inline-flex min-h-control items-center rounded-control px-3 text-sm text-fg-2 hover:bg-panel">Download</a>
					</div>
					{#if playing === x.download}
						<!-- A film of one's own has no captions to give. -->
						<!-- svelte-ignore a11y_media_has_caption -->
						<video class="w-full rounded-photo bg-black" src={x.download} controls playsinline autoplay></video>
					{/if}
				</li>
			{/each}
		</ul>
	</div>
</Sheet>
