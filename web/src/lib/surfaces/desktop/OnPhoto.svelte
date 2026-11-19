<!-- SPDX-License-Identifier: Apache-2.0
What sits on the photo on a desktop (the owner's call, 2026-11-19): the histogram with its measures and the viewing aids
in a corner, where they stay within reach however many tools are open in the panel. The aids fold away to leave the
histogram alone, remembered per device. A phone keeps its photo clear instead (`../phone/OnPhoto.svelte`). -->
<script lang="ts">
	import Histogram from '$lib/ui/Histogram.svelte';
	import Readout from '$lib/ui/Readout.svelte';
	import ViewControls from '$lib/editor/ViewControls.svelte';
	import { SPACE_LABELS } from '$lib/settings';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const KEY = 'sidecar.viewAids';
	let aids = $state(
		(() => {
			try {
				return localStorage.getItem(KEY) !== '0';
			} catch {
				return true;
			}
		})()
	);
	function toggle() {
		aids = !aids;
		try {
			localStorage.setItem(KEY, aids ? '1' : '0');
		} catch {
			// Remembered for this page only.
		}
	}
</script>

<div class="absolute top-3 right-3 grid w-72 max-h-[calc(100%-1.5rem)] gap-2 overflow-y-auto rounded-lg bg-ground p-2 shadow-lg" aria-label="Histogram and viewing aids" role="group">
	<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
		<!-- Without WebGPU the server counts the histogram and paints the overlays into its preview. -->
		<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
	</div>
	<button type="button" class="flex min-h-7 items-center gap-1.5 text-left text-xs text-fg-2 before:inline-block before:w-3 before:transition-transform before:content-['›'] {aids ? 'before:rotate-90' : ''}" aria-expanded={aids} onclick={toggle}>Measure and view</button>
	{#if aids}
		{#if !ed.fallback}
			<details>
				<summary class="flex min-h-7 cursor-pointer items-center text-xs text-fg-2">Measure</summary>
				<Readout readings={ed.readings} probing={ed.probing} onprobe={(on) => (ed.probing = on)} probed={!!ed.probePoint} onclear={ed.clearProbe} title="{ed.meta?.fileName ?? 'photo'} · {SPACE_LABELS[ed.displaySpace]}" />
			</details>
		{/if}
		<ViewControls {ed} withLoupe />
	{/if}
</div>
