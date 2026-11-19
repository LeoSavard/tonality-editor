<!-- SPDX-License-Identifier: Apache-2.0
The ⓘ beside a control: a term's one-line definition, a tap away (a sheet on a phone, a dialog on a desktop — never
hover-only), and the way to its whole glossary entry with the formulas (`/help/glossary/<term>`). The owner's call:
precise terms stay in the interface, and each is explained here (docs/UX-PLAN.md, B5). -->
<script lang="ts">
	import { entry } from '$lib/glossary/entries';
	import Icon from './Icon.svelte';
	import Sheet from './Sheet.svelte';

	let { term, label }: { term: string; label?: string } = $props();
	const e = $derived(entry(term));
	let open = $state(false);
</script>

{#if e}
	<button type="button" class="-my-2 inline-grid min-h-11 min-w-11 place-items-center rounded-full text-fg-2 hover:text-fg pointer-fine:-my-1 pointer-fine:min-h-6 pointer-fine:min-w-6" aria-label="What is {label ?? e.term}?" title="What is {label ?? e.term}?" onclick={() => (open = true)}>
		<Icon name="info" class="size-4 pointer-fine:size-3.5" />
	</button>
	{#if open}
		<Sheet title={e.term} onclose={() => (open = false)}>
			<p class="text-fg">{e.short}</p>
			<a class="mt-3 inline-flex min-h-11 items-center text-fg underline underline-offset-4 pointer-fine:min-h-8" href="/help/glossary/{e.id}">The whole entry, with its formulas</a>
		</Sheet>
	{/if}
{/if}
