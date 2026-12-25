<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Every version of this photo's edit, newest first, drawn as a tree: the line through the current version is the
leftmost lane, and each branch — an older version edited again, or another device saving at the same time —
gets a lane of its own. Opening a version moves "current" to it, and editing from there starts a new branch.
The one thing that deletes is "Delete later versions", asked for and confirmed on a version: everything after it
goes, on every branch (DESIGN.md §4, "Deleting history"). A version's actions open under its row; a double tap on a
row opens that version. On a phone it is the phone app's (`HistoryPanel.swift`; docs/UI.md, "The owner's calls of
2026-12-17 on History"): a tap opens a version, and its ⋯ or a long press gives its menu: Open, Compare, Side by side;
Take snapshot… (the current version, unnamed) or Name…; Copy look…, Save as preset…, New virtual copy…; Use a section of
it, Delete later versions…. Each that asks something asks it as the phone does. -->
<script lang="ts">
	import { chipLook } from '$lib/ui/kit/look';
	import { selectName } from '$lib/ui/kit/select';
	import type { HistoryNode, HistoryState } from '$lib/types';
	import { describeChanges, PICKS } from '$lib/state/edit-view';
	import VersionTree from './VersionTree.svelte';
	import Ask from './kit/Ask.svelte';
	import type { MenuEntry } from './kit/ActionMenu.svelte';
	import { phone } from './kit/phone.svelte';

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
		/** The phone's menu, besides: this version beside the edit. */
		onsplit?: (id: string) => void;
		/** A snapshot of the edit as it is, named; absent where the photo can't be changed. */
		ontake?: (name: string) => Promise<boolean>;
		/** A new virtual copy from this version, named; absent without the `copies` module. */
		oncopy?: (name: string, from: string) => Promise<void>;
		/** How many virtual copies there are, to name the next. */
		copyCount?: number;
		/** This version's look, copied or kept as a preset (LookTools asks which sections). */
		onlook?: (purpose: 'copy' | 'save', id: string, version: string) => void;
	};
	let { history, compareId, busy = false, onopen, oncompare, onpick, onlabel, ondelete, copyId = null, offers = () => true, onsplit, ontake, oncopy, copyCount = 0, onlook }: Props = $props();

	/** What a phone's menu entry asks, of which version. */
	let asking = $state<{ what: 'name' | 'snapshot' | 'copy' | 'delete'; node: HistoryNode } | null>(null);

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

	/** A version's menu on a phone, in the phone app's order and words. */
	function menu(n: HistoryNode): MenuEntry[] {
		const current = n.id === history.head;
		const comparedHere = compareId === n.id;
		const ask = (what: 'name' | 'snapshot' | 'copy' | 'delete') => () => (asking = { what, node: n });
		const list: MenuEntry[] = [
			{ label: 'Open', disabled: busy || current, onclick: () => onopen(n.id) },
			{ label: comparedHere ? 'Stop comparing' : 'Compare', disabled: current, onclick: () => oncompare(comparedHere ? null : n.id) }
		];
		if (onsplit) list.push({ label: 'Side by side', disabled: current, onclick: () => onsplit(n.id) });
		if (current && !n.label) list.push({ label: 'Take snapshot…', divider: true, disabled: busy || !ontake, onclick: ask('snapshot') });
		else list.push({ label: n.label ? 'Rename…' : 'Name…', divider: true, onclick: ask('name') });
		if (onlook) {
			list.push({ label: 'Copy look…', onclick: () => onlook('copy', n.id, title(n)) });
			list.push({ label: 'Save as preset…', onclick: () => onlook('save', n.id, title(n)) });
		}
		if (oncopy) list.push({ label: 'New virtual copy…', disabled: busy, onclick: ask('copy') });
		list.push({
			label: 'Use a section of it',
			divider: true,
			disabled: busy || current,
			entries: PICKS.filter((p) => !p.module || offers(p.module)).map((p) => ({ label: p.label, onclick: () => onpick(n.id, p.id) }))
		});
		if (ondelete) list.push({ label: 'Delete later versions…', danger: true, disabled: busy || after(n.id).count === 0, onclick: ask('delete') });
		return list;
	}

	/** The phone's sentence before deleting, with what else goes: copies, snapshots, the photo's own edit moving. */
	function deleteSentence(n: HistoryNode): string {
		const d = after(n.id);
		const also = [d.copies.length ? `${d.copies.length === 1 ? 'copy' : 'copies'} ${quote(d.copies)}` : '', d.labels.length ? `${d.labels.length === 1 ? 'snapshot' : 'snapshots'} ${quote(d.labels)}` : ''].filter(Boolean);
		return `Every version after this one goes, on every branch${also.length ? `, with ${also.join(' and ')}` : ''}, and this one opens.${d.photoMoves ? " The photo's own edit goes back to it too." : ''} It can't be undone.`;
	}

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
				<button type="button" aria-pressed={compareId === sel.id} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 {chipLook(compareId === sel.id, 'border border-transparent bg-panel')}" onclick={() => oncompare(compareId === sel.id ? null : sel.id)}>Compare</button>
				<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1" onclick={() => (renaming = true)}>{sel.label ? 'Rename' : 'Name'}</button>
				{#if ondelete && doomed && doomed.count > 0}
					<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1 text-danger disabled:opacity-40" disabled={busy} onclick={() => (confirming = true)}>Delete later versions</button>
				{/if}
			</div>
			{#if confirming && ondelete && doomed && doomed.count > 0}
				<div class="grid gap-2 rounded border border-danger/60 p-2" role="alertdialog" aria-label="Delete later versions" {@attach (el) => void requestAnimationFrame(() => el.scrollIntoView({ block: 'nearest', behavior: 'smooth' }))}>
					<p class="text-fg">
						Deletes {doomed.count === 1 ? 'the later version' : `${doomed.count} later versions`} on every branch{#if doomed.copies.length}, with {doomed.copies.length === 1 ? 'copy' : 'copies'} {quote(doomed.copies)}{/if}{#if doomed.labels.length}{doomed.copies.length ? ' and' : ', with'} {doomed.labels.length === 1 ? 'snapshot' : 'snapshots'} {quote(doomed.labels)}{/if}.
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

	{#if phone.current && compareId}<p class="text-xs text-fg-2">Hold the photo to see the version compared.</p>{/if}

	<VersionTree
		nodes={history.nodes}
		head={history.head}
		{selected}
		{actions}
		{menu}
		menuLabel={(n) => `What to do with ${title(n)}`}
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
				{#if n.id === history.head}<span class="shrink-0 rounded border border-pick bg-pick-ground px-1 text-xs text-fg">Current</span>{/if}
				{#if compareId === n.id}<span class="shrink-0 rounded bg-raised px-1 text-xs text-fg">Comparing</span>{/if}
				{#each n.exports as e, i (i)}<span class="shrink-0 rounded border border-line px-1 text-xs text-fg-2">{exportBadge(e) || 'Exported'}</span>{/each}
			</span>
			<span class="truncate text-xs text-fg-2">{changes(n)}</span>
			<span class="truncate text-xs text-muted">{ago(n.created)}{n.user ? ` · ${n.user}` : ''}{phone.current && n.label ? ' · Snapshot' : ''}</span>
		{/snippet}
	</VersionTree>

	{#if asking?.what === 'name'}
		{@const n = asking.node}
		<Ask title="Name this version" field={{ label: 'Name', value: n.label ?? '' }} confirm="Save" onconfirm={(v) => (onlabel(n.id, v || null), (asking = null))} oncancel={() => (asking = null)} />
	{:else if asking?.what === 'snapshot' && ontake}
		<Ask
			title="Take a snapshot"
			message="The edit as it is now, kept as a named version."
			field={{ label: 'Snapshot name', value: `Snapshot ${history.nodes.filter((x) => x.label).length + 1}` }}
			confirm="Keep"
			onconfirm={(v) => (ontake(v), (asking = null))}
			oncancel={() => (asking = null)}
		/>
	{:else if asking?.what === 'copy' && oncopy}
		{@const n = asking.node}
		<Ask
			title="New virtual copy"
			message="Another edit of this photo, with its own history, starting from “{title(n)}”."
			field={{ label: 'Name', value: `Copy ${copyCount + 1}` }}
			confirm="Make it"
			onconfirm={(v) => (oncopy(v, n.id), (asking = null))}
			oncancel={() => (asking = null)}
		/>
	{:else if asking?.what === 'delete' && ondelete}
		{@const n = asking.node}
		{@const count = after(n.id).count}
		<Ask title="Delete the later versions?" message={deleteSentence(n)} confirm="Delete {count === 1 ? '1 version' : `${count} versions`}" danger disabled={busy} onconfirm={() => (ondelete(n.id), (asking = null))} oncancel={() => (asking = null)} />
	{/if}
</div>
