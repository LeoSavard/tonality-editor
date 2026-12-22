<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The glossary (docs/UX-PLAN.md, B5): every concept the editor names, each with what it does and the formulas the code
computes it by. -->
<script lang="ts">
	import { ENTRIES } from '$lib/glossary/entries';

	const sorted = [...ENTRIES].sort((a, b) => a.term.localeCompare(b.term));
</script>

<svelte:head><title>Glossary — Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-2xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/" class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="mt-2 text-2xl">Glossary</h1>
	<p class="mt-2 max-w-prose text-sm text-fg-2">What each control does to the photo, in the editor’s own terms, with the formulas it is computed by.</p>
	<ul class="mt-6 grid gap-1">
		{#each sorted as e (e.id)}
			<li>
				<a href="/help/glossary/{e.id}" class="block min-h-control rounded-control px-3 py-2 hover:bg-panel">
					<span class="text-base text-fg">{e.term}</span>
					<span class="block max-w-prose text-sm text-fg-2">{e.short}</span>
				</a>
			</li>
		{/each}
	</ul>
	<p class="mt-8 text-sm text-fg-2"><a href="/credits" class="underline underline-offset-2">Credits</a>: the projects Tonalité is built on, and their licences.</p>
</main>
