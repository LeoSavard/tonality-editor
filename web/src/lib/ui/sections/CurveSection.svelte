<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The tone curve (DESIGN.md §7, module 4): the hand-drawn curve. -->
<script lang="ts">
	import CurveEditor from '$lib/ui/CurveEditor.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import type { SectionProps } from './section';

	type Props = SectionProps & {
		/** The curve as it renders: the LUT the shader uses. */
		lut: Float32Array | null;
		/** Fill the space it is given (the phone's whole tool sheet) rather than stand square. */
		fill?: boolean;
		/** With `fill`: the way out, an arrow in the top-left corner. */
		onback?: () => void;
	};
	let { edit, onchange, oncommit, lut, fill = false, onback }: Props = $props();
	const reset = () => {
		onchange((e) => {
			e.tone.curve = [[0, 0], [1, 1]];
		});
		oncommit();
	};
</script>

{#if fill}
	<!-- The two corners a curve's points almost never reach: top left (the darkest tones made white) holds the way
	     back, bottom right (the brightest made black) the reset. -->
	<div class="relative min-h-0 flex-1">
		<CurveEditor points={edit.tone.curve} {lut} fill onchange={(p) => onchange((e) => { e.tone.curve = p; })} {oncommit} />
		{#if onback}
			<button type="button" class="absolute top-1 left-1 grid size-control place-items-center rounded-control bg-raised/80 text-fg backdrop-blur-sm" aria-label="Back" title="Back" onclick={onback}><Icon name="back" /></button>
		{/if}
		<button type="button" class="absolute right-1 bottom-1 min-h-control rounded-control bg-raised/80 px-3 text-xs text-fg-2 backdrop-blur-sm" onclick={reset}>Reset curve</button>
	</div>
{:else}
	<div class="grid gap-2">
		<CurveEditor points={edit.tone.curve} {lut} onchange={(p) => onchange((e) => { e.tone.curve = p; })} {oncommit} />
		<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center justify-self-end rounded-control px-2 py-1 text-xs text-fg-2 hover:bg-raised" onclick={reset}>Reset curve</button>
	</div>
{/if}
