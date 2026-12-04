<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Lens blur and haze by distance (module `depth`): this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import DepthSection from '$lib/modules/depth/DepthSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}<DepthSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} available={ed.fallback ? true : ed.maskSet ? ed.maskSet.available && !!ed.maskSet.airlight : null} asked={ed.fallback || ed.maskSetAsked || !!ed.edit.haze || !!ed.edit.lensBlur} onask={ed.askMaskSet} madeBy={ed.maskSet?.madeBy?.depth} picking={ed.fallback || ed.readOnly ? undefined : ed.pickingFocus} onpick={(on) => (ed.pickingFocus = on)} />{/if}
