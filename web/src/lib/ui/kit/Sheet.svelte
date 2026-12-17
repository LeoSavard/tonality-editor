<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A sheet: a bottom sheet on a touch screen, a dialog beside the pointer's reach on a desktop (`wide`: one that lists
pictures, wider still on a wide screen). Modal; Escape, the close button and a tap outside close it; focus moves into
it on opening and back where it was on closing. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { onMount, tick } from 'svelte';
	import Icon from './Icon.svelte';

	type Props = { title: string; onclose: () => void; children: Snippet; wide?: boolean };
	let { title, onclose, children, wide = false }: Props = $props();
	let box: HTMLDivElement;
	const id = `sheet-${Math.random().toString(36).slice(2, 8)}`;

	onMount(() => {
		const before = document.activeElement as HTMLElement | null;
		tick().then(() => (box.querySelector('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])') as HTMLElement | null)?.focus());
		return () => before?.focus?.();
	});

	function key(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			onclose();
		}
		if (e.key !== 'Tab') return;
		// Focus stays inside while the sheet is open.
		const f = [...box.querySelectorAll<HTMLElement>('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')].filter((el) => !el.hasAttribute('disabled'));
		if (!f.length) return;
		if (e.shiftKey && document.activeElement === f[0]) (e.preventDefault(), f.at(-1)!.focus());
		else if (!e.shiftKey && document.activeElement === f.at(-1)) (e.preventDefault(), f[0].focus());
	}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="fixed inset-0 z-50 flex items-end justify-center bg-ground/60 pointer-fine:items-center" onclick={onclose}>
	<div
		bind:this={box}
		role="dialog"
		aria-modal="true"
		aria-labelledby={id}
		tabindex="-1"
		class="max-h-[85dvh] w-full overflow-y-auto rounded-t-card bg-panel p-4 pb-[max(1rem,env(safe-area-inset-bottom))] text-sm pointer-fine:rounded-card {wide ? 'pointer-fine:max-w-2xl pointer-fine:xl:max-w-5xl pointer-fine:2xl:max-w-7xl' : 'pointer-fine:max-w-md'}"
		onclick={(e) => e.stopPropagation()}
		onkeydown={key}
	>
		<div class="mb-3 flex items-center justify-between gap-3">
			<h2 {id} class="text-base font-medium">{title}</h2>
			<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control text-fg-2 hover:bg-raised" aria-label="Close" onclick={onclose}><Icon name="close" /></button>
		</div>
		{@render children()}
	</div>
</div>
