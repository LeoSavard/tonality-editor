<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
One glossary entry: the term, what it does to the photo, its formulas — MathML made from the entry's TeX when the site
is built (`npm run glossary`), which every browser draws without a script — with every symbol said in words, where the
code computes it, and where the method comes from. -->
<script lang="ts">
	import { page } from '$app/state';
	import { entry } from '$lib/glossary/entries';
	import mathml from '$lib/glossary/mathml.json';

	const e = $derived(entry(page.params.term ?? ''));
	const math = $derived((mathml as Record<string, string[]>)[page.params.term ?? ''] ?? []);
</script>

<svelte:head><title>{e?.term ?? 'Glossary'} — Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-2xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(2rem,env(safe-area-inset-bottom))] text-fg">
	<a href="/help/glossary" class="inline-flex min-h-control items-center text-sm text-fg-2">← Glossary</a>
	{#if e}
		<article class="mt-2 grid gap-4 text-base leading-relaxed">
			<header>
				<h1 class="text-2xl">{e.term}</h1>
				<p class="mt-1 max-w-prose text-fg-2">{e.short}</p>
			</header>
			{#each e.body as p, i (i)}<p class="max-w-prose">{p}</p>{/each}
			{#if e.formulas?.length}
				<section aria-label="Formulas" class="grid gap-4">
					<h2 class="text-sm font-semibold tracking-wide text-fg-2 uppercase">How it is computed</h2>
					{#each e.formulas as f, i (i)}
						<figure class="grid gap-2 rounded bg-panel p-3">
							<!-- MathML Temml made from the entry's TeX at build time (`scripts/glossary.mjs`); it is ours, not input. -->
							<div class="overflow-x-auto text-lg">{@html math[i] ?? ''}</div>
							<figcaption class="text-sm text-fg-2">{f.says}</figcaption>
						</figure>
					{/each}
				</section>
			{/if}
			{#if e.units}<p class="text-sm text-fg-2"><span class="text-fg">Units:</span> {e.units}</p>{/if}
			<section class="grid gap-1 text-sm text-fg-2">
				<h2 class="text-sm font-semibold tracking-wide uppercase">Where the code computes it</h2>
				<ul class="grid gap-0.5">
					{#each e.code as c (c.file + c.symbol)}<li><code class="text-fg">{c.file}</code> · <code>{c.symbol}</code></li>{/each}
				</ul>
			</section>
			{#if e.sources?.length}
				<section class="grid gap-1 text-sm text-fg-2">
					<h2 class="text-sm font-semibold tracking-wide uppercase">Sources</h2>
					<ul class="grid gap-0.5">
						{#each e.sources as s (s.title)}<li>{#if s.url}<a class="underline" href={s.url}>{s.title}</a>{:else}{s.title}{/if}</li>{/each}
					</ul>
				</section>
			{/if}
			{#if e.related?.length}
				<p class="text-sm text-fg-2">
					See also:
					{#each e.related as r, i (r)}{#if i}{', '}{/if}<a class="underline" href="/help/glossary/{r}">{entry(r)?.term ?? r}</a>{/each}
				</p>
			{/if}
		</article>
	{:else}
		<p class="mt-4">There is no entry “{page.params.term}”. <a class="underline" href="/help/glossary">All the entries</a>.</p>
	{/if}
</main>
