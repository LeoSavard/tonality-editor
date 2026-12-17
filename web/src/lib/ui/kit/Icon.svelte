<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The kit's icons, drawn here (16 × 16, a 1.5 stroke, round caps) so none comes from an icon font or a package. -->
<script lang="ts">
	export type IconName =
		| 'back' | 'undo' | 'redo' | 'export' | 'view' | 'histogram' | 'loupe' | 'info' | 'close' | 'more' | 'panel'
		| 'crop' | 'rendering' | 'light' | 'colour' | 'effects' | 'detail' | 'lens' | 'masks' | 'history' | 'check' | 'alert' | 'clean' | 'grip'
		| 'previous' | 'next' | 'peaking' | 'paste';
	let { name, class: extra = 'size-4' }: { name: IconName; class?: string } = $props();
</script>

<svg viewBox="0 0 16 16" class={extra} aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
	{#if name === 'back'}<path d="M9.5 3.5 5 8l4.5 4.5" />
	{:else if name === 'undo'}<path d="M6 3 2 7l4 4M2.5 7H10a4 4 0 0 1 0 8H8" />
	{:else if name === 'redo'}<path d="M10 3l4 4-4 4M13.5 7H6a4 4 0 0 0 0 8h2" />
	{:else if name === 'export'}<path d="M8 10V2.5M5 5.5l3-3 3 3M3 9v4.5h10V9" />
	{:else if name === 'view'}<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8Z" /><circle cx="8" cy="8" r="2" />
	{:else if name === 'histogram'}<path d="M2 13.5h12M3.5 13V9M6 13V5M8.5 13V7M11 13V3.5M13 13v-3" />
	{:else if name === 'loupe'}<circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3.5 3.5" />
	{:else if name === 'info'}<circle cx="8" cy="8" r="6.5" /><path d="M8 7v4.5M8 4.75v.01" />
	{:else if name === 'close'}<path d="m4 4 8 8M12 4l-8 8" />
	{:else if name === 'more'}<path d="M3.5 8h.01M8 8h.01M12.5 8h.01" stroke-width="2.5" />
	{:else if name === 'panel'}<rect x="1.75" y="2.25" width="12.5" height="11.5" rx="1.75" /><path d="M2 10h12" />
	{:else if name === 'crop'}<path d="M4 1.5V12h10.5M1.5 4H12v10.5" />
	{:else if name === 'light'}<circle cx="8" cy="8" r="3" /><path d="M8 1v1.5M8 13.5V15M1 8h1.5M13.5 8H15M3 3l1 1M12 12l1 1M3 13l1-1M12 4l1-1" />
	{:else if name === 'colour'}<circle cx="6" cy="6" r="4" /><circle cx="10" cy="6" r="4" /><circle cx="8" cy="10" r="4" />
	{:else if name === 'effects'}<path d="M8 1.5 9.5 6.5 14.5 8 9.5 9.5 8 14.5 6.5 9.5 1.5 8 6.5 6.5Z" />
	{:else if name === 'detail'}<path d="M2 14 14 2M5 14l9-9M2 11l9-9M8 14l6-6M2 8l6-6" stroke-width="1" />
	{:else if name === 'lens'}<circle cx="8" cy="8" r="6.5" /><circle cx="8" cy="8" r="3" />
	{:else if name === 'masks'}<rect x="1.75" y="1.75" width="12.5" height="12.5" rx="2" /><path d="M8 1.75v12.5" /><path d="M8 4h6M8 7h6M8 10h6" stroke-width="1" />
	{:else if name === 'rendering'}<rect x="1.75" y="1.75" width="12.5" height="12.5" rx="2" /><path d="M8 1.75v12.5M1.75 8h12.5" stroke-width="1" /><circle cx="11" cy="5" r="1.75" fill="currentColor" />
	{:else if name === 'history'}<circle cx="8" cy="8" r="6.5" /><path d="M8 4.5V8l2.5 1.5" />
	{:else if name === 'check'}<path d="m3 8.5 3 3 7-7" />
	{:else if name === 'alert'}<path d="M8 2 15 14H1Z" /><path d="M8 6.5V10M8 12v.01" />
	{:else if name === 'paste'}<rect x="3" y="2.75" width="10" height="11.5" rx="1.5" /><path d="M6 1.75h4v2H6ZM5.75 7.5h4.5M5.75 10.5h3" />
	{:else if name === 'clean'}<path d="M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5" />
	{:else if name === 'grip'}<path d="M6 3.5h.01M10 3.5h.01M6 8h.01M10 8h.01M6 12.5h.01M10 12.5h.01" stroke-width="2.5" />
	{:else if name === 'previous'}<rect x="7.5" y="3" width="7" height="10" rx="1.5" /><path d="M4.5 5 1.5 8l3 3" />
	{:else if name === 'next'}<rect x="1.5" y="3" width="7" height="10" rx="1.5" /><path d="m11.5 5 3 3-3 3" />
	{:else if name === 'peaking'}<path d="M1.5 12.5 5.5 5l3 4.5 2-2.5 4 5.5" /><path d="M1.5 14.5h13" stroke-width="1" />
	{/if}
</svg>
