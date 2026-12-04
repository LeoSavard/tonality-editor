<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The keyboard shortcuts, listed (`?`), from the same table the keys are read by (`./keys.ts`). -->
<script lang="ts">
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import { SHORTCUTS } from './keys';

	let { onclose }: { onclose: () => void } = $props();
</script>

<Sheet title="Keyboard shortcuts" {onclose}>
	<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
		{#each SHORTCUTS as [k, what] (k)}<dt class="font-mono whitespace-nowrap text-fg">{k}</dt><dd class="text-fg-2">{what}</dd>{/each}
	</dl>
</Sheet>
