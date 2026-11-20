<!-- SPDX-License-Identifier: Apache-2.0
What sits on the photo on a phone: the histogram and the loupe (the owner's call, 2026-11-18), and one View button for
the rest (docs/UX-PLAN.md, A3) — three 44 × 44 buttons in a corner instead of seven toggles down the side. They let the
photo through, and step aside while cropping, where they would cover the frame's corner (the owner, 2026-11-19). -->
<script lang="ts">
	import Histogram from '$lib/ui/Histogram.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import ViewControls from '$lib/editor/ViewControls.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	let viewing = $state(false);
</script>

{#if !ed.cropping}
<div class="absolute top-2 right-2 grid justify-items-end gap-2">
	{#if ed.showPhoneHistogram}
		<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
			<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} compact ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
		</div>
	{/if}
	<div class="flex gap-2">
		<IconButton icon="histogram" label="Histogram" tone="over-photo" pressed={ed.showPhoneHistogram} onclick={() => (ed.showPhoneHistogram = !ed.showPhoneHistogram)} />
		{#if !ed.fallback}<IconButton icon="loupe" label="Loupe" tone="over-photo" pressed={ed.loupeOver} onclick={() => (ed.loupeOver = !ed.loupeOver)} />{/if}
		<IconButton icon="view" label="View" tone="over-photo" pressed={viewing} onclick={() => (viewing = true)} />
	</div>
</div>
{/if}

{#if viewing}
	<Sheet title="View" onclose={() => (viewing = false)}>
		<ViewControls {ed} />
	</Sheet>
{/if}
