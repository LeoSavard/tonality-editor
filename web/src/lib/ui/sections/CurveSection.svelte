<!-- SPDX-License-Identifier: Apache-2.0
The tone curve (DESIGN.md §7, module 4): the hand-drawn curve. -->
<script lang="ts">
	import CurveEditor from '$lib/ui/CurveEditor.svelte';
	import type { SectionProps } from './section';

	type Props = SectionProps & {
		/** The curve as it renders: the LUT the shader uses. */
		lut: Float32Array | null;
	};
	let { edit, onchange, oncommit, lut }: Props = $props();
</script>

<div class="grid gap-2">
	<CurveEditor points={edit.tone.curve} {lut} onchange={(p) => onchange((e) => { e.tone.curve = p; })} {oncommit} />
	<button type="button" class="inline-flex min-h-11 min-w-11 items-center justify-center pointer-fine:min-h-7 pointer-fine:min-w-7 justify-self-end rounded px-2 py-1 text-xs text-fg-2 hover:bg-raised" onclick={() => { onchange((e) => { e.tone.curve = [[0, 0], [1, 1]]; }); oncommit(); }}>Reset curve</button>
</div>
