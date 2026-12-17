<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Crop and straighten: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import CropSection from '$lib/ui/sections/CropSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit && ed.meta}<CropSection edit={ed.edit} readOnly={ed.readOnly} originalRatio={ed.originalRatio()} ongeometry={ed.setGeometry} onturn={ed.turn} onreset={ed.resetGeometry} oncommit={ed.committed} roomy={ed.wide} onupright={ed.fallback ? undefined : ed.upright} />{/if}
