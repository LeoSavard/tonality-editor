<!-- SPDX-License-Identifier: Apache-2.0
The tone curve: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import CurveSection from '$lib/ui/sections/CurveSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}<CurveSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} lut={ed.lut} />{/if}
