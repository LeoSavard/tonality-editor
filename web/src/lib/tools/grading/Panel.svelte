<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Colour grading: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import GradingSection from '$lib/ui/sections/GradingSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}<GradingSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} />{/if}
