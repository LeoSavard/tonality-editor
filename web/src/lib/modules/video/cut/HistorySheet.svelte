<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A timeline's History (docs/UI.md, "A timeline's History"), as the phone's `TimelineHistorySheet`: the photo's version
tree, each version named by what changed ("Clip 2 trimmed"), else by its own name; versions from another device say
so, and so do those exported from ("Exported"). A version chosen opens, under its row, its exports ("Exported · AV1 ·
0:26", Play and Download while the server has the film) and its actions: Open, Name… (Rename…) and Delete later versions… (asked first: it
can't be undone). Where the last save was kept apart from another device's, the sheet says what clashed. On a phone it
is the phone's sheet (docs/UI.md, "The owner's calls of 2026-12-17 on History"): a tap opens a version, and its ⋯ or a
long press gives its menu (Open, Name… or Rename…, Delete later versions…), each asking as the phone's does; a version's
exports are in the page's ⋯, Exports. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import VersionTree from '$lib/ui/VersionTree.svelte';
	import Ask from '$lib/ui/kit/Ask.svelte';
	import type { MenuEntry } from '$lib/ui/kit/ActionMenu.svelte';
	import ExportLine from './ExportLine.svelte';
	import * as tl from '../timeline';
	import type { Editor } from './editor.svelte';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();

	let chosen = $state<string | null>(null);
	let naming = $state<{ id: string; label: string } | null>(null);
	let deleting = $state(false);
	/** What a phone's menu entry asks, of which version. */
	let asking = $state<{ what: 'name' | 'delete'; node: tl.Version } | null>(null);

	onMount(() => {
		editor.loadVersions();
		editor.loadExports();
	});
	/** The exports made from version `node`, the newest first. */
	const exportsOf = (node: string) => editor.exports.filter((x) => x.node === node);

	/** A version's name: its own, else what changed from the one before (the phone's words), else the empty timeline. */
	function title(v: tl.Version): string {
		return v.label ?? v.summary ?? (v.parent ? 'Changed' : 'Empty timeline');
	}
	function detail(v: tl.Version): string {
		const parts = [ago(v.created)];
		if (v.merged) parts.push('Put together');
		else if (v.parent) parts.push(v.session && v.session !== editor.session ? 'From another device' : 'Saved');
		if (v.label) parts.push('Named');
		const made = exportsOf(v.id).length;
		if (made) parts.push(made === 1 ? 'Exported' : `Exported ×${made}`);
		return parts.join(' · ');
	}
	function ago(ms: number): string {
		const s = (Date.now() - ms) / 1000;
		if (s < 60) return 'just now';
		if (s < 3600) return `${Math.floor(s / 60)} min ago`;
		if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
		return new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
	}
	/** The versions after `node`, on every branch: what deleting after it takes. */
	function later(node: string): number {
		const v = editor.versions;
		if (!v) return 0;
		const inside = new Set([node]);
		let n = 0;
		for (const x of v.nodes)
			if ((x.parent && inside.has(x.parent)) || (x.merged && inside.has(x.merged))) {
				inside.add(x.id);
				n++;
			}
		return n;
	}
	/** A version's menu on a phone, in the phone app's order and words. */
	function menu(v: tl.Version): MenuEntry[] {
		const current = v.id === editor.versions?.head;
		return [
			{ label: 'Open', disabled: current, onclick: () => editor.openVersion(v.id) },
			{ label: v.label ? 'Rename…' : 'Name…', onclick: () => (asking = { what: 'name', node: v }) },
			{ label: 'Delete later versions…', danger: true, disabled: later(v.id) === 0, onclick: () => (asking = { what: 'delete', node: v }) }
		];
	}

	async function nameIt() {
		if (!naming) return;
		await editor.nameVersion(naming.id, naming.label);
		naming = null;
	}
</script>

<Sheet title="History" {onclose}>
	{#if editor.notice?.kind === 'conflict'}
		<p class="mb-3 rounded-card border border-warning/60 p-2 text-xs text-fg" role="status">{editor.notice.text}</p>
	{/if}
	{#if !editor.versions}
		<p class="text-sm text-fg-2">Opening the versions…</p>
	{:else}
		{@const versions = editor.versions}
		<div class="grid gap-2">
			<span class="text-xs text-fg-2">{versions.nodes.length} {versions.nodes.length === 1 ? 'version' : 'versions'}</span>
			<VersionTree
				nodes={versions.nodes}
				head={versions.head}
				selected={chosen}
				{menu}
				menuLabel={(v) => `What to do with ${title(v)}`}
				onopen={(id) => id !== versions.head && editor.openVersion(id)}
				onselect={(id) => {
					chosen = id;
					naming = null;
					deleting = false;
				}}
			>
				{#snippet row(n: tl.Version)}
					<span class="flex min-w-0 items-center gap-1.5 overflow-hidden text-sm">
						<span class="truncate {n.id === versions.head ? 'font-medium text-fg' : 'text-fg'}">{title(n)}</span>
						{#if n.id === versions.head}<span class="shrink-0 rounded border border-pick bg-pick-ground px-1 text-xs text-fg">Current</span>{/if}
					</span>
					<span class="truncate text-xs text-muted">{detail(n)}</span>
				{/snippet}
				{#snippet actions(v: tl.Version)}
					{@const current = v.id === versions.head}
					{@const after = later(v.id)}
					<!-- The chosen version's actions: Open, Name or Rename, Delete later versions (the phone's). -->
					<div class="mb-1 grid gap-2 rounded bg-raised p-2 text-xs" role="group" aria-label="This version">
						{#each exportsOf(v.id) as x (x.id)}<ExportLine export={x} oncancel={(job) => editor.cancelExport(job)} />{/each}
						{#if naming?.id === v.id}
							<form
								class="flex items-center gap-2"
								onsubmit={(e) => {
									e.preventDefault();
									nameIt();
								}}
							>
								<input class="min-h-control min-w-0 flex-1 rounded-control bg-panel px-2 text-base text-fg" aria-label="Version name" placeholder="Name this version" bind:value={naming.label} {@attach (el) => (el.focus(), el.select())} />
								<Button type="submit">Save</Button>
								<Button onclick={() => (naming = null)}>Cancel</Button>
							</form>
						{:else}
							<div class="flex flex-wrap gap-1.5">
								<Button variant="primary" disabled={current} onclick={() => editor.openVersion(v.id)}>{current ? 'Current' : 'Open'}</Button>
								<Button onclick={() => (naming = { id: v.id, label: v.label ?? '' })}>{v.label ? 'Rename…' : 'Name…'}</Button>
								{#if after > 0}<Button class="text-danger" onclick={() => (deleting = true)}>Delete later versions…</Button>{/if}
							</div>
						{/if}
						{#if deleting && after > 0}
							<div class="grid gap-2 rounded border border-danger/60 p-2" role="alertdialog" aria-label="Delete later versions">
								<p class="text-fg">Every version after this one goes, on every branch, and this one opens.</p>
								<p class="font-medium text-fg">This cannot be undone.</p>
								<div class="flex gap-1.5">
									<button
										type="button"
										class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-danger px-2.5 py-1 text-ground"
										onclick={async () => {
											await editor.deleteLater(v.id);
											deleting = false;
										}}>Delete {after === 1 ? '1 version' : `${after} versions`}</button
									>
									<Button onclick={() => (deleting = false)}>Cancel</Button>
								</div>
							</div>
						{/if}
					</div>
				{/snippet}
			</VersionTree>
		</div>
		{#if asking?.what === 'name'}
			{@const v = asking.node}
			<Ask title="Name this version" field={{ label: 'Name', value: v.label ?? '' }} confirm="Save" onconfirm={(name) => (editor.nameVersion(v.id, name), (asking = null))} oncancel={() => (asking = null)} />
		{:else if asking?.what === 'delete'}
			{@const v = asking.node}
			{@const after = later(v.id)}
			<Ask
				title="Delete the later versions?"
				message="Every version after this one goes, on every branch, and this one opens. It can't be undone."
				confirm="Delete {after === 1 ? '1 version' : `${after} versions`}"
				danger
				onconfirm={() => (editor.deleteLater(v.id), (asking = null))}
				oncancel={() => (asking = null)}
			/>
		{/if}
	{/if}
</Sheet>
