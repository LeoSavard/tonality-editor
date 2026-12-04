<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
One tool's panel, loaded the first time it is opened (`$lib/tools/registry`), with the ⓘ for the terms it uses. -->
<script lang="ts">
	import { panel } from '$lib/tools/registry';
	import type { ToolId } from './catalog';
	import type { Editor } from './editor.svelte';

	let { ed, id }: { ed: Editor; id: ToolId } = $props();
</script>

{#await panel(id)}
	<p class="py-2 text-sm text-fg-2" role="status">Loading…</p>
{:then m}
	<m.default {ed} />
{:catch e}
	<p class="py-2 text-sm text-danger" role="alert">This tool didn't load ({e instanceof Error ? e.message : e}). Reload to try again.</p>
{/await}
