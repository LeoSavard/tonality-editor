<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Every version of this photo's edit, newest first, drawn as a tree: the line through the current version is the
leftmost lane, and each branch — an older version edited again, or another device saving at the same time —
gets a lane of its own. Opening a version moves "current" to it, and editing from there starts a new branch. Pressing
and holding a version shows it on the photo until the finger lifts (as on the iPhone; the owner, 2026-12-08).
The one thing that deletes is "Delete later versions", asked for and confirmed on a version: everything after it
goes, on every branch (DESIGN.md §4, "Deleting history"). -->
<script lang="ts">
	import type { HistoryNode, HistoryState } from '$lib/types';
	import { describeChanges, PICKS } from '$lib/state/edit-view';

	type Props = {
		history: HistoryState;
		compareId: string | null;
		busy?: boolean;
		onopen: (id: string) => void;
		oncompare: (id: string | null) => void;
		/** A version held: shown on the photo while held (`null` when the finger lifts). */
		onhold?: (id: string | null) => void;
		onpick: (id: string, section: string) => void;
		onlabel: (id: string, label: string | null) => void;
		/** Delete every version after this one. Absent where the photo can't be changed. */
		ondelete?: (id: string) => void;
		/** The virtual copy open, if one is: deleting moves it to the version rather than removing it. */
		copyId?: string | null;
		/** Whether this build has a module: a section that is all a module's is offered only with it. */
		offers?: (module: string) => boolean;
	};
	let { history, compareId, busy = false, onopen, oncompare, onhold, onpick, onlabel, ondelete, copyId = null, offers = () => true }: Props = $props();

	const holdHint = $props.id();
	const ROW = 60;
	const LANE = 14;
	const DOT = 5;
	/** The most of the panel's width the lanes may take: past it they draw closer together, so a history with many
	 *  branches keeps its rows — and Original — readable. */
	const GRAPH_SHARE = 0.3;

	let panelWidth = $state(320);

	let selected = $state<string | null>(null);

	/** A press on a row: held still for 450 ms (the photo's own hold), the version shows on the photo until it lifts. */
	let hold: { id: string; x: number; y: number; timer: ReturnType<typeof setTimeout> } | null = null;
	let holding = $state<string | null>(null);
	/** The click that ends a hold is no selection. */
	let swallowClick = false;
	function rowDown(e: PointerEvent, id: string) {
		if (!onhold || e.button !== 0) return;
		clearTimeout(hold?.timer);
		hold = {
			id,
			x: e.clientX,
			y: e.clientY,
			timer: setTimeout(() => {
				holding = id;
				navigator.vibrate?.(10);
				onhold(id);
			}, 450)
		};
	}
	function rowMove(e: PointerEvent) {
		if (hold && !holding && Math.hypot(e.clientX - hold.x, e.clientY - hold.y) > 8) rowUp();
	}
	function rowUp() {
		clearTimeout(hold?.timer);
		hold = null;
		if (holding) {
			holding = null;
			swallowClick = true;
			onhold?.(null);
		}
	}
	let renaming = $state(false);
	let confirming = $state(false);

	/** Lanes: the current version's ancestry is lane 0; a node's first child continues its lane, the rest branch. */
	const graph = $derived.by(() => {
		const nodes = history.nodes;
		const byId = new Map(nodes.map((n) => [n.id, n]));
		const order = new Map(nodes.map((n, i) => [n.id, i]));
		const children = new Map<string, HistoryNode[]>();
		for (const n of nodes) if (n.parent) children.set(n.parent, [...(children.get(n.parent) ?? []), n]);
		const current = new Set<string>();
		for (let at: HistoryNode | undefined = byId.get(history.head); at; at = at.parent ? byId.get(at.parent) : undefined) current.add(at.id);

		const lane = new Map<string, number>();
		let lanes = 0;
		const root = nodes.find((n) => !n.parent);
		const stack: [HistoryNode, number][] = root ? [[root, lanes++]] : [];
		while (stack.length) {
			const [n, l] = stack.pop()!;
			lane.set(n.id, l);
			const kids = [...(children.get(n.id) ?? [])].sort((a, b) => Number(current.has(b.id)) - Number(current.has(a.id)) || order.get(a.id)! - order.get(b.id)!);
			kids.forEach((k, i) => stack.push([k, i === 0 ? l : lanes++]));
		}

		const rows = [...nodes].reverse();
		const row = new Map(rows.map((n, i) => [n.id, i]));
		const step = Math.max(2, Math.min(LANE, (panelWidth * GRAPH_SHARE - LANE) / Math.max(lanes - 1, 1)));
		const x = (l: number) => LANE / 2 + l * step;
		const y = (r: number) => r * ROW + ROW / 2;
		const edges = nodes
			.filter((n) => n.parent && row.has(n.parent))
			.map((n) => {
				const [x1, y1, x2, y2] = [x(lane.get(n.id)!), y(row.get(n.id)!), x(lane.get(n.parent!)!), y(row.get(n.parent!)!)];
				const d = x1 === x2 ? `M${x1},${y1}V${y2}` : `M${x1},${y1}V${y2 - ROW / 2}C${x1},${y2 - ROW / 4} ${x2},${y2 - ROW / 4} ${x2},${y2}`;
				return { d, main: current.has(n.id) };
			});
		return { rows, lane, byId, edges, width: x(Math.max(lanes - 1, 0)) + LANE / 2, x, y };
	});

	function title(n: HistoryNode): string {
		if (n.label) return n.label;
		return { original: 'Original', imported: 'Before history', save: 'Saved', auto: 'Checkpoint' }[n.kind];
	}

	function changes(n: HistoryNode): string {
		const parent = n.parent ? graph.byId.get(n.parent) : undefined;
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
	const sel = $derived(selected ? graph.byId.get(selected) : undefined);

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

	{#if sel}
		<div class="grid gap-2 rounded bg-raised p-2 text-xs">
			<div class="flex items-center justify-between gap-2">
				{#if renaming}
					<input
						class="min-w-0 flex-1 rounded bg-panel px-2 py-1 text-fg outline-none"
						value={sel.label ?? ''}
						placeholder="Name this version"
						aria-label="Version name"
						onblur={rename}
						onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()}
						{@attach (el) => el.focus()}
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
				<div class="grid gap-2 rounded border border-danger/60 p-2" role="alertdialog" aria-label="Delete later versions">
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
	{/if}

	{#if onhold}<span id={holdHint} class="sr-only">Press and hold to see it on the photo</span>{/if}
	<div class="relative overflow-hidden" style:height="{graph.rows.length * ROW}px" bind:clientWidth={panelWidth}>
		<svg class="pointer-events-none absolute top-0 left-0" width={graph.width} height={graph.rows.length * ROW} aria-hidden="true">
			{#each graph.edges as e, i (i)}
				<path d={e.d} fill="none" stroke="currentColor" stroke-width="1.5" class={e.main ? 'text-fg-2' : 'text-muted'} />
			{/each}
			{#each graph.rows as n, r (n.id)}
				<circle
					cx={graph.x(graph.lane.get(n.id) ?? 0)}
					cy={graph.y(r)}
					r={n.id === history.head ? DOT + 1 : DOT}
					class={n.id === history.head ? 'fill-fg' : n.kind === 'auto' ? 'fill-panel stroke-fg-2' : 'fill-fg-2'}
					stroke-width="1.5"
				/>
			{/each}
		</svg>
		{#each graph.rows as n, r (n.id)}
			<button
				type="button"
				class="absolute right-0 flex min-w-0 flex-col justify-center overflow-hidden rounded pr-2 text-left {selected === n.id ? 'bg-raised' : 'hover:bg-raised/60'}"
				style:top="{r * ROW}px"
				style:height="{ROW}px"
				style:left="{graph.width + 6}px"
				aria-current={n.id === history.head ? 'true' : undefined}
				aria-describedby={onhold ? holdHint : undefined}
				onpointerdown={(e) => rowDown(e, n.id)}
				onpointermove={rowMove}
				onpointerup={rowUp}
				onpointercancel={rowUp}
				onpointerleave={rowUp}
				oncontextmenu={(e) => onhold && e.preventDefault()}
				onclick={() => {
					if (swallowClick) {
						swallowClick = false;
						return;
					}
					selected = selected === n.id ? null : n.id;
					renaming = false;
					confirming = false;
				}}
			>
				<span class="flex min-w-0 items-center gap-1.5 overflow-hidden text-sm">
					<span class="truncate {n.id === history.head ? 'font-medium text-fg' : 'text-fg'}">{title(n)}</span>
					{#if n.id === history.head}<span class="shrink-0 rounded bg-fg px-1 text-xs text-ground">Current</span>{/if}
					{#if holding === n.id}<span class="shrink-0 rounded bg-raised px-1 text-xs text-fg">Showing</span>{:else if compareId === n.id}<span class="shrink-0 rounded bg-raised px-1 text-xs text-fg">Comparing</span>{/if}
					{#each n.exports as e, i (i)}<span class="shrink-0 rounded border border-line px-1 text-xs text-fg-2">{exportBadge(e) || 'Exported'}</span>{/each}
				</span>
				<span class="truncate text-xs text-fg-2">{changes(n)}</span>
				<span class="truncate text-xs text-muted">{ago(n.created)}{n.user ? ` · ${n.user}` : ''}</span>
			</button>
		{/each}
	</div>
</div>
