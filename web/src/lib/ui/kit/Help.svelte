<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A control's help: one line, and the rest a tap away (docs/UX-PLAN.md, B4). What a term means is the glossary's, behind
the ⓘ beside the control; this is how to use the tool. With `more`, the line is shown whole and `more` is the rest,
said in full behind "More about this", where a short line alone would be too vague (Retouch's steps). A link or ⓘ past
the line shown is out of the tab order while the help is folded (`inert`), and back once it is open: the keyboard
reaches only what the eye can. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let { children, more }: { children: Snippet; more?: Snippet } = $props();
	let open = $state(false);
	let text: HTMLParagraphElement;
	/** Whether there is more than the one line shown: no toggle for help that fits. */
	let clipped = $state(false);
	const FOCUSABLE = 'a[href], button, input, select, textarea, [tabindex]';
	/** What is folded away, measured again: whether there is more, and each focusable thing below the line shown made
	 *  inert (a link that starts on the line shown stays reachable). */
	function fold() {
		if (!text) return;
		const folded = !more && !open;
		clipped = folded && text.scrollHeight > text.clientHeight + 1;
		const shownTo = text.getBoundingClientRect().top + text.clientHeight;
		for (const el of text.querySelectorAll<HTMLElement>(FOCUSABLE)) {
			const first = el.getClientRects()[0];
			el.inert = folded && !!first && first.top >= shownTo - 1;
		}
	}
	$effect(() => {
		void open;
		fold();
		// The line holds more or less as the panel's width changes.
		const watch = new ResizeObserver(fold);
		watch.observe(text);
		return () => watch.disconnect();
	});
</script>

<div class="grid justify-items-start text-xs text-muted pointer-coarse:text-sm">
	<p bind:this={text} class={open || more ? '' : 'line-clamp-1'}>{@render children()}</p>
	{#if more && open}<div class="grid w-full gap-1.5 pt-1">{@render more()}</div>{/if}
	{#if more || clipped || open}
		<button type="button" class="-my-1 min-h-control text-fg-2 underline underline-offset-2" aria-expanded={open} onclick={() => (open = !open)}>{open ? 'Less' : 'More about this'}</button>
	{/if}
</div>
