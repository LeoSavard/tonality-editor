<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Every version of this photo's edit, newest first, drawn as a tree: the line through the current version is the
leftmost lane, and each branch — an older version edited again, or another device saving at the same time —
gets a lane of its own. Opening a version moves "current" to it, and editing from there starts a new branch.
The one thing that deletes is "Delete later versions", asked for and confirmed on a version: everything after it
goes, on every branch (DESIGN.md §4, "Deleting history"). A version's actions open under its row; a double tap on a
row opens that version. -->
<script lang="ts">
	import { selectName } from '$lib/ui/kit/select';
	import type { HistoryNode, HistoryState } from '$lib/types';
	import { describeChanges, PICKS } from '$lib/state/edit-view';
	import VersionTree from './VersionTree.svelte';

	type Props = {
		history: HistoryState;
		compareId: string | null;
		busy?: boolean;
		onopen: (id: string) => void;
		oncompare: (id: string | null) => void;
		onpick: (id: string, section: string) => void;
		onlabel: (id: string, label: string | null) => void;
		/** Delete every version after this one. Absent where the photo can't be changed. */
		ondelete?: (id: string) => void;
		/** The virtual copy open, if one is: deleting moves it to the version rather than removing it. */
		copyId?: string | null;
		/** Whether this build has a module: a section that is all a module's is offered only with it. */
		offers?: (module: string) => boolean;
	};
	let { history, compareId, busy = false, onopen, oncompare, onpick, onlabel, ondelete, copyId = null, offers = () => true }: Props = $props();

	let selected = $state<string | null>(null);
	let renaming = $state(false);
	let confirming = $state(false);

	const byId = $derived(new Map(history.nodes.map((n) => [n.id, n])));

	function title(n: HistoryNode): string {
		if (n.label) return n.label;
		return { original: 'Original', imported: 'Before history', save: 'Saved', auto: 'Checkpoint' }[n.kind];
	}

	function changes(n: HistoryNode): string {
		const parent = n.parent ? byId.get(n.parent) : undefined;
		if (!parent) return 'As the file came';
		const list = describeChanges(parent.edit, n.edit);
		if (list.length === 0) return 'No changes';
		return list.slice(0, 3).join(' · ') + (list.length > 3 ? ` +${list.length - 3} more` : '');
	}

	function ago(stamp: string): string {
		const s = (Date.now() - Date.parse(stamp)) / 1000;
		if (!Number.isFinite(s)) return '';
		if (s < 60) return 'just now';
		if (s < 3600) return `${Math.floor(s / 60)} min ago`;
		if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
		return new Date(stamp).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
	}

	const exportBadge = (e: HistoryNode['exports'][number]) => [e.version && `v${e.version}`, e.format?.toUpperCase()].filter(Boolean).join(' ');
	const sel = $derived(selected ? byId.get(selected) : undefined);

	/** What deleting after `id` takes: its descendants (a node always comes after its parent in `nodes`), the
	 *  copies whose head is among them, their snapshots, and whether the photo's own edit moves back. */
	function after(id: string) {
		const gone = new Set<string>();
		const inside = new Set([id]);
		for (const n of history.nodes)
			if (n.parent && inside.has(n.parent)) {
				inside.add(n.id);
				gone.add(n.id);
			}
		const copies = (history.copies ?? []).filter((c) => c.id !== copyId && gone.has(c.head)).map((c) => c.name);
		const labels = history.nodes.filter((n) => gone.has(n.id) && n.label).map((n) => n.label!);
		const photoMoves = copyId !== null && !!history.photoHead && gone.has(history.photoHead);
		return { count: gone.size, copies, labels, photoMoves };
	}
	const doomed = $derived(sel ? after(sel.id) : null);
	const quote = (names: string[]) => names.map((n) => `'${n}'`).join(', ');

	function rename(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		if (sel) onlabel(sel.id, input.value.trim() || null);
		renaming = false;
	}
</script>

<div class="grid gap-2">
	<div class="flex items-center justify-between gap-2 text-xs">
		<span class="text-fg-2">{history.nodes.length} {history.nodes.length === 1 ? 'version' : 'versions'}</span>
		<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2 py-1 text-fg-2 hover:bg-raised disabled:opacity-40" disabled={busy || history.head === 'original'} onclick={() => onopen('original')}>Back to original</button>
	</div>

	<!-- The chosen version's actions, drawn by the tree right under its row. -->
	{#snippet actions()}{#if sel}
		<div class="mb-1 grid gap-2 rounded bg-raised p-2 text-xs" role="group" aria-label="This version">
			<div class="flex items-center justify-between gap-2">
				{#if renaming}
					<input
						class="min-w-0 flex-1 rounded bg-panel px-2 py-1 text-fg outline-none"
						value={sel.label ?? ''}
						placeholder="Name this version"
						aria-label="Version name"
						onblur={rename}
						onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()}
						{@attach selectName}
					/>
				{:else}
					<span class="truncate font-medium text-fg">{title(sel)}</span>
				{/if}
				<button type="button" class="shrink-0 text-fg-2" aria-label="Close" onclick={() => { selected = null; confirming = false; }}>✕</button>
			</div>
			<div class="flex flex-wrap gap-1.5">
				<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-fg px-2.5 py-1 text-ground disabled:opacity-40" disabled={busy || sel.id === history.head} onclick={() => onopen(sel.id)}>{sel.id === history.head ? 'Current' : 'Open'}</button>
				<button type="button" aria-pressed={compareId === sel.id} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 {compareId === sel.id ? 'bg-fg text-ground' : 'bg-panel'}" onclick={() => oncompare(compareId === sel.id ? null : sel.id)}>Compare</button>
				<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1" onclick={() => (renaming = true)}>{sel.label ? 'Rename' : 'Name'}</button>
				{#if ondelete && doomed && doomed.count > 0}
					<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1 text-danger disabled:opacity-40" disabled={busy} onclick={() => (confirming = true)}>Delete later versions</button>
				{/if}
			</div>
			{#if confirming && ondelete && doomed && doomed.count > 0}
				<div class="grid gap-2 rounded border border-danger/60 p-2" role="alertdialog" aria-label="Delete later versions" {@attach (el) => void requestAnimationFrame(() => el.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))}>
					<p class="text-fg">
						Deletes the {doomed.count === 1 ? 'version' : `${doomed.count} versions`} after this one, on every branch{#if doomed.copies.length}, and also removes the {doomed.copies.length === 1 ? 'copy' : 'copies'} {quote(doomed.copies)}{/if}{#if doomed.labels.length}{doomed.copies.length ? ' and' : ', and also removes'} the {doomed.labels.length === 1 ? 'snapshot' : 'snapshots'} {quote(doomed.labels)}{/if}.
						{sel.kind === 'original' ? 'The photo goes back to the original.' : 'This version becomes current.'}{#if doomed.photoMoves} The photo's own edit goes back to it too.{/if}
					</p>
					<p class="font-medium text-fg">This cannot be undone.</p>
					<div class="flex gap-1.5">
						<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-danger px-2.5 py-1 text-ground disabled:opacity-40" disabled={busy} onclick={() => { ondelete(sel.id); confirming = false; }}>Delete {doomed.count === 1 ? '1 version' : `${doomed.count} versions`}</button>
						<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1" onclick={() => (confirming = false)}>Cancel</button>
					</div>
				</div>
			{/if}
			{#if sel.id !== history.head}
				<div class="flex flex-wrap items-center gap-1.5">
					<span class="text-fg-2">Use its</span>
					{#each PICKS.filter((p) => !p.module || offers(p.module)) as p (p.id)}
						<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2 py-1 disabled:opacity-40" disabled={busy} onclick={() => onpick(sel.id, p.id)}>{p.label}</button>
					{/each}
				</div>
			{/if}
			{#if compareId === sel.id}<p class="text-fg-2">Hold the photo to see this version.</p>{/if}
		</div>
	{/if}{/snippet}

	<VersionTree
		nodes={history.nodes}
		head={history.head}
		{selected}
		{actions}
		onopen={(id) => !busy && id !== history.head && onopen(id)}
		onselect={(id) => {
			selected = id;
			renaming = false;
			confirming = false;
		}}
	>
		{#snippet row(n: HistoryNode)}
			<span class="flex min-w-0 items-center gap-1.5 overflow-hidden text-sm">
				<span class="truncate {n.id === history.head ? 'font-medium text-fg' : 'text-fg'}">{title(n)}</span>
				{#if n.id === history.head}<span class="shrink-0 rounded bg-fg px-1 text-xs text-ground">Current</span>{/if}
				{#if compareId === n.id}<span class="shrink-0 rounded bg-raised px-1 text-xs text-fg">Comparing</span>{/if}
				{#each n.exports as e, i (i)}<span class="shrink-0 rounded border border-line px-1 text-xs text-fg-2">{exportBadge(e) || 'Exported'}</span>{/each}
			</span>
			<span class="truncate text-xs text-fg-2">{changes(n)}</span>
			<span class="truncate text-xs text-muted">{ago(n.created)}{n.user ? ` · ${n.user}` : ''}</span>
		{/snippet}
	</VersionTree>
</div>
