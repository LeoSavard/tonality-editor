<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
A control's help: one line, and the rest a tap away (docs/UX-PLAN.md, B4). What a term means is the glossary's, behind
the ⓘ beside the control; this is how to use the tool. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let { children }: { children: Snippet } = $props();
	let open = $state(false);
	let text: HTMLParagraphElement;
	/** Whether there is more than the one line shown: no toggle for help that fits. */
	let clipped = $state(false);
	$effect(() => {
		void open;
		clipped = !open && text.scrollHeight > text.clientHeight + 1;
	});
</script>

<div class="grid justify-items-start text-xs text-muted pointer-coarse:text-sm">
	<p bind:this={text} class={open ? '' : 'line-clamp-1'}>{@render children()}</p>
	{#if clipped || open}
		<button type="button" class="-my-1 min-h-control text-fg-2 underline underline-offset-2" aria-expanded={open} onclick={() => (open = !open)}>{open ? 'Less' : 'More about this'}</button>
	{/if}
</div>
