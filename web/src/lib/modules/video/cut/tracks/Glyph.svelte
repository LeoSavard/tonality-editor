<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The small signs of a block's title on the timeline (`Tracks.svelte`), drawn here as the kit's icons are (16 × 16, a 1.5
stroke, round caps): the film, a picture, a video over the storyline, a title, a sound, the clip's own edit changed,
its sound separated, and a bracket's arrow. -->
<script lang="ts">
	export type GlyphName = 'film' | 'picture' | 'over' | 'title' | 'sound' | 'edited' | 'silent' | 'start' | 'end';
	let { name, class: extra = 'size-3' }: { name: GlyphName; class?: string } = $props();
</script>

<svg viewBox="0 0 16 16" class="shrink-0 {extra}" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
	{#if name === 'film'}<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5" /><path d="M5 2.75v10.5M11 2.75v10.5M1.75 8h3.25M11 8h3.25" />
	{:else if name === 'picture'}<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5" /><path d="m2 11.5 3.5-3.5 3 3 2-2 3.5 3.5" /><circle cx="10.75" cy="5.75" r="1" />
	{:else if name === 'over'}<rect x="1.75" y="1.75" width="9" height="9" rx="1.5" /><path d="M13.5 5.5h.75v8.75H5.5v-.75" />
	{:else if name === 'title'}<path d="M3 4.5v-1.5h10v1.5M8 3v10M6 13h4" />
	{:else if name === 'sound'}<path d="M2 7v2M5 4.5v7M8 2.5v11M11 5v6M14 7v2" />
	{:else if name === 'edited'}<path d="M2 4h5M11 4h3M2 8h2M8 8h6M2 12h7M13 12h1" /><circle cx="9" cy="4" r="1.5" /><circle cx="6" cy="8" r="1.5" /><circle cx="11" cy="12" r="1.5" />
	{:else if name === 'silent'}<path d="M2 6.25h2.5L8 3.5v9L4.5 9.75H2ZM10.5 6l4 4M14.5 6l-4 4" />
	{:else if name === 'start'}<path d="M10 2.5 6 8l4 5.5" stroke-width="2.25" />
	{:else if name === 'end'}<path d="M6 2.5 10 8l-4 5.5" stroke-width="2.25" />
	{/if}
</svg>
