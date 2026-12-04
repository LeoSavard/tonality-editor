<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
White balance: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import WhiteBalanceSection from '$lib/ui/sections/WhiteBalanceSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}<WhiteBalanceSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} asShot={ed.asShotWb} picking={ed.fallback || ed.readOnly ? undefined : ed.pickingWhite} onpick={(on) => (ed.pickingWhite = on)} fileProfile={ed.meta?.info.color.profile?.name} />{/if}
