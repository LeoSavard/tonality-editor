<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline page's icons, as the phone's page shows them (its SF Symbols, drawn here in the kit's way: 16 × 16, a 1.5
stroke, round caps), for those the kit's Icon hasn't: play, pause, the gear, ⋯, +, Edit clip's film with its sliders,
Transform's crop and turn, Grade's dial (a circle half filled, the phone's `circle.lefthalf.filled`), the scissors, the sound separated and brought back, the bin, the speed's gauge, the fades'
arrows, Text's "Aa", where media comes from, and full screen and back. -->
<script lang="ts">
	export type CutIconName =
		| 'play' | 'pause' | 'gear' | 'ellipsis' | 'plus' | 'film' | 'film-edit' | 'crop-rotate' | 'grade' | 'scissors' | 'sound-apart' | 'sound-back'
		| 'bin' | 'gauge' | 'fade-in' | 'fade-out' | 'text' | 'server' | 'takes' | 'folder' | 'picture' | 'chevron-back'
		| 'fullscreen' | 'fullscreen-exit';
	let { name, class: extra = 'size-[18px] pointer-fine:size-4' }: { name: CutIconName; class?: string } = $props();
</script>

<svg viewBox="0 0 16 16" class={extra} aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
	{#if name === 'play'}<path d="M4.5 2.75v10.5L13 8Z" fill="currentColor" />
	{:else if name === 'pause'}<path d="M5 3v10M11 3v10" stroke-width="2.5" />
	{:else if name === 'gear'}<circle cx="8" cy="8" r="2.25" /><path d="M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4" /><circle cx="8" cy="8" r="4.5" />
	{:else if name === 'ellipsis'}<circle cx="8" cy="8" r="6.5" /><path d="M5 8h.01M8 8h.01M11 8h.01" stroke-width="2" />
	{:else if name === 'plus'}<path d="M8 2.5v11M2.5 8h11" />
	{:else if name === 'film'}<rect x="2" y="2.75" width="12" height="10.5" rx="1.5" /><path d="M5 2.75v10.5M11 2.75v10.5M2 6h3M2 10h3M11 6h3M11 10h3" stroke-width="1" />
	{:else if name === 'film-edit'}<rect x="1.5" y="2" width="10" height="9" rx="1.5" /><path d="M4 2v9M9 2v9" stroke-width="1" /><circle cx="12" cy="12" r="3.5" fill="var(--color-raised)" stroke="none" /><path d="M10 11h4M10 13.25h4" stroke-width="1" /><path d="M11.25 10.25v1.5M12.75 12.5v1.5" stroke-width="1.25" />
	{:else if name === 'crop-rotate'}<path d="M4.5 1.5V11.5h10" /><path d="M1.5 4.5h10v7" /><path d="M9 1.5a5 5 0 0 1 4.5 3.5M13.5 2.5V5H11" stroke-width="1.25" />
	{:else if name === 'grade'}<circle cx="8" cy="8" r="6" /><path d="M8 2a6 6 0 0 0 0 12Z" fill="currentColor" stroke="none" />
	{:else if name === 'scissors'}<circle cx="4" cy="12" r="2" /><circle cx="12" cy="12" r="2" /><path d="M5.4 10.6 12 2M10.6 10.6 4 2" />
	{:else if name === 'sound-apart'}<path d="M1.5 7v2M4 4.5v7M6.5 6v4M9 3v10" /><circle cx="12.5" cy="12" r="3" fill="var(--color-raised)" stroke="none" /><path d="M11 12h3" />
	{:else if name === 'sound-back'}<path d="M1.5 7v2M4 4.5v7M6.5 6v4M9 3v10" /><circle cx="12.5" cy="12" r="3" fill="var(--color-raised)" stroke="none" /><path d="M11 12h3M12.5 10.5v3" />
	{:else if name === 'bin'}<path d="M2.5 4h11M6 4V2.5h4V4M4 4l.75 9.5h6.5L12 4" /><path d="M6.75 6.5v4.5M9.25 6.5v4.5" stroke-width="1" />
	{:else if name === 'gauge'}<path d="M2.5 11.5a5.5 5.5 0 1 1 11 0" /><path d="m8 11.5 3-4" /><circle cx="8" cy="11.5" r="1" fill="currentColor" />
	{:else if name === 'fade-in'}<path d="M3.5 12.5 12.5 3.5M6 3.5h6.5V10" />
	{:else if name === 'fade-out'}<path d="M3.5 3.5l9 9M12.5 6v6.5H6" />
	{:else if name === 'text'}<path d="M1.5 13 5 3l3.5 10M2.75 9.5h4.5" /><circle cx="12" cy="10.75" r="2.25" /><path d="M14.25 8.5V13" />
	{:else if name === 'server'}<rect x="2" y="2.5" width="12" height="4.5" rx="1" /><rect x="2" y="9" width="12" height="4.5" rx="1" /><path d="M4.5 4.75h.01M4.5 11.25h.01" stroke-width="2" />
	{:else if name === 'takes'}<rect x="1.5" y="5" width="10" height="8.5" rx="1.25" /><path d="M3.5 3h10v8" stroke-width="1.25" /><path d="M4.75 5v8.5M8.25 5v8.5" stroke-width="1" />
	{:else if name === 'folder'}<path d="M1.75 4V12.5a1 1 0 0 0 1 1h10.5a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1H8L6.5 3H2.75a1 1 0 0 0-1 1Z" />
	{:else if name === 'picture'}<rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5" /><path d="m1.75 11.5 4-4 3 3 2-2 3.5 3.5" /><circle cx="11" cy="5.75" r="1.25" />
	{:else if name === 'chevron-back'}<path d="M10 2.5 4.5 8l5.5 5.5" stroke-width="2" />
	{:else if name === 'fullscreen'}<path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4" />
	{:else if name === 'fullscreen-exit'}<path d="M6 2v4H2M14 6h-4V2M10 14v-4h4M2 10h4v4" />
	{/if}
</svg>
