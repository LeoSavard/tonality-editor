<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What sits on the photo on a phone (docs/STYLE.md, "The phone, upright"): one column of buttons down its right edge —
everything hidden in one tap, the histogram, the loupe (the owner's call, 2026-11-18), focus peaking (checked on most
photos, so a tap away rather than in View; docs/UX-REVIEW-2.md) and View for the rest — with the histogram opening to
the column's left. Each of them is turned off by a second tap. They let the photo through, and step aside while cropping, where they would
cover the frame's corner (the owner, 2026-11-19). With everything hidden, one faint button in the same corner brings it
all back. -->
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
	{#if ed.clean}
		<div class="absolute top-2 right-2">
			<IconButton icon="clean" label="Show the tools and what was on the photo (F)" tone="over-photo" class="opacity-50" onclick={() => ed.setClean(false)} />
		</div>
	{:else}
		{#if ed.showPhoneHistogram}
			<div class="absolute top-2 transition-opacity {ed.painting ? 'opacity-30' : ''}" style="right: calc(var(--control) + 1rem)" title={ed.painting ? 'Paused while painting' : undefined}>
				<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} compact ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
			</div>
		{/if}
		<div class="absolute top-2 right-2 flex flex-col gap-2">
			<IconButton icon="clean" label="The photo alone: hide everything on it and the tools (F)" tone="over-photo" onclick={() => ed.setClean(true)} />
			<IconButton icon="histogram" label="Histogram" tone="over-photo" pressed={ed.showPhoneHistogram} onclick={() => (ed.showPhoneHistogram = !ed.showPhoneHistogram)} />
			{#if !ed.fallback}<IconButton icon="loupe" label="Loupe" tone="over-photo" pressed={ed.loupeOver} onclick={() => (ed.loupeOver = !ed.loupeOver)} />{/if}
			<IconButton icon="peaking" label="Focus peaking" tone="over-photo" pressed={ed.peaking} onclick={() => { ed.peaking = !ed.peaking; ed.schedule(); }} />
			<IconButton icon="view" label="View" tone="over-photo" pressed={viewing} onclick={() => (viewing = true)} />
		</div>
	{/if}
{/if}

{#if viewing}
	<Sheet title="View" onclose={() => (viewing = false)}>
		<ViewControls {ed} withPeaking={false} />
	</Sheet>
{/if}
