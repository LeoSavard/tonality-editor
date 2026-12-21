<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Light: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import LightSection from '$lib/ui/sections/LightSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}<LightSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} cameraToneMap={ed.cameraToneMap} readOnly={ed.readOnly} />{/if}
