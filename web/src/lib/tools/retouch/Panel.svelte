<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Heal, clone and red eye: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import { settings } from '$lib/settings';
	import RetouchSection from '$lib/ui/sections/RetouchSection.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}
	<RetouchSection
		edit={ed.edit}
		onchange={ed.update}
		oncommit={ed.committed}
		tool={ed.retouchTool}
		selected={ed.spotSelected}
		settings={ed.spotSettings}
		readOnly={ed.readOnly || ed.fallback}
		ontool={(t) => {
			ed.retouchTool = t;
			ed.schedule();
		}}
		onselect={(i) => (ed.spotSelected = i)}
		onsettings={(p) => (ed.spotSettings = { ...ed.spotSettings, ...p })}
	/>
{/if}
