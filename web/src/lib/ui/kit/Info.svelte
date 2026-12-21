<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The ⓘ beside a control: a term's one-line definition, a tap away (a sheet on a phone, a dialog on a desktop — never
hover-only; on a desktop it opens beside the ⓘ), and the way to its whole glossary entry with the formulas (`/help/glossary/<term>`). The owner's call:
precise terms stay in the interface, and each is explained here (docs/UX-PLAN.md, B5). -->
<script lang="ts">
	import { entry } from '$lib/glossary/entries';
	import Icon from './Icon.svelte';
	import Sheet from './Sheet.svelte';

	let { term, label }: { term: string; label?: string } = $props();
	const e = $derived(entry(term));
	let open = $state(false);
	let button = $state<HTMLButtonElement>();
</script>

{#if e}
	<!-- Drawn at 20 px, so it never makes the line it sits on taller (docs/STYLE.md, "slider"), and answering 12 px
	     beyond that on touch: a 44 px target. -->
	<button bind:this={button} type="button" class="relative ml-1 inline-grid size-5 shrink-0 place-items-center rounded-control align-[-4px] text-fg-2 after:absolute after:-inset-1 after:content-[''] hover:text-fg pointer-coarse:after:-inset-3" aria-label="What is {label ?? e.term}?" title="What is {label ?? e.term}?" onclick={() => (open = true)}>
		<Icon name="info" class="size-4 pointer-fine:size-3.5" />
	</button>
	{#if open}
		<Sheet title={e.term} anchor={button} onclose={() => (open = false)}>
			<p class="text-fg">{e.short}</p>
			<a class="mt-3 inline-flex min-h-control items-center text-fg underline underline-offset-4" href="/help/glossary/{e.id}">{e.formulas ? 'The whole entry, with its formulas' : 'The whole entry'}</a>
		</Sheet>
	{/if}
{/if}
