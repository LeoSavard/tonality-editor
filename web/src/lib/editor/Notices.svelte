<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What the editor has to say about this photo's edit, above its tools: no WebGPU here, a newer Tonalité's edit, a folder it
can't write in, changes restored from this device or left from before another device saved, a sidecar saved for
another file, a save that branched, values the server kept to their range. Each says what happened and what can be done about it. -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import type { Editor } from './editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const box = 'rounded bg-raised p-3 text-sm pointer-fine:p-2 pointer-fine:text-xs';
</script>

<div class="grid gap-2 empty:hidden">
	{#if ed.fallback}
		<p class={box}>No WebGPU here: the server renders the photo, so each change shows a moment later.</p>
	{/if}
	{#if ed.readOnly}<p class={box}>This photo was edited with a newer Tonalité. Update Tonalité to change it.</p>{/if}
	{#if !ed.readOnly && ed.session.write !== 'ok'}
		<div class="{box} grid gap-2">
			<p class="text-warning">{ed.session.write === 'read-only' ? 'This folder is mounted read-only' : "Tonalité's account may not write in this folder"}, so edits stay on this device as a draft. Export still works.</p>
			{#if ed.session.dirty}<div><Button onclick={() => ed.session.discardDraft()}>Discard this device's changes</Button></div>{/if}
		</div>
	{/if}
	{#if ed.session.staleDraft}
		<div class="{box} grid gap-2">
			<p>Saved elsewhere meanwhile. Keep your changes (theirs stay in History), or discard them?</p>
			<div class="flex flex-wrap gap-2">
				<Button variant="primary" onclick={() => ed.session.keepStaleDraft()}>Keep mine</Button>
				<Button onclick={() => ed.session.dropStaleDraft()}>Discard</Button>
			</div>
		</div>
	{/if}
	{#if ed.session.restoredDraft && ed.session.dirty && ed.session.write === 'ok'}
		<div class="{box} flex flex-wrap items-center justify-between gap-2">
			<p>Restored unsaved changes from this device.</p>
			<Button variant="quiet" onclick={() => ed.session.discardDraft()}>Discard them</Button>
		</div>
	{/if}
	{#if ed.session.savedFor}
		<p class={box}>
			This sidecar belonged to another file. Its edit is shown; saving keeps it for this one.
			<button type="button" class="underline" onclick={() => ed.session.openVersion('original')}>Start from the original</button>
			instead; the earlier versions stay in History.
		</p>
	{/if}
	{#if ed.session.merged && !ed.session.forked}
		<p class={box}>
			This photo was also saved somewhere else since you opened it. Its changes were added to yours —
			<button type="button" class="underline" onclick={() => { ed.section = 'history'; ed.session.merged = false; }}>see History</button>.
		</p>
	{/if}
	{#if ed.session.clamped.length}
		<div class="{box} flex flex-wrap items-center justify-between gap-2">
			<p>Kept to their sliders' range when saved: {ed.session.clamped.join(', ')}.</p>
			<Button variant="quiet" onclick={() => (ed.session.clamped = [])}>OK</Button>
		</div>
	{/if}
	{#if ed.session.forked}
		<p class={box}>
			This photo was also saved somewhere else since you opened it. Both versions are kept —
			<button type="button" class="underline" onclick={() => { ed.section = 'history'; ed.session.forked = false; }}>see History</button>.
		</p>
	{/if}
</div>
