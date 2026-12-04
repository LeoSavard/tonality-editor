<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The tone curve: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called
and what it needs are in `$lib/editor/catalog.ts`. On an upright phone it fills the tool sheet, and its way back is
the arrow in its top-left corner. -->
<script lang="ts">
	import CurveSection from '$lib/ui/sections/CurveSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const whole = $derived(ed.layout === 'phone');
	/** Back to the tool open before, when it is in the same group; else the group's first. */
	function back() {
		const g = ed.groupOf('curve');
		const before = ed.previousSection;
		ed.section = before !== 'curve' && (g.tools as string[]).includes(before) ? before : g.tools[0];
	}
</script>

{#if ed.edit}<CurveSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} lut={ed.lut} fill={whole} onback={whole ? back : undefined} />{/if}
