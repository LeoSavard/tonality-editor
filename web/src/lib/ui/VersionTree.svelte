<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A history's versions, newest first, drawn as a tree: the line through the current version is the leftmost lane, and
each branch (an older version edited again, or another device saving at the same time) gets a lane of its own, a line
joining each version to the one it was made from. The photo's History (HistoryPanel) and a timeline's (the timeline
page) draw theirs with it, as the iPhone app's do with its VersionTreeList; what a row says is theirs (`row`). A tap
selects a version (again: unselects it), for its actions, which open right under its row where `actions` is given, the
rows below moving down to make room; a double tap opens it (`onopen`). -->
<script lang="ts" generics="N extends { id: string; parent?: string | null; kind?: string }">
	import type { Snippet } from 'svelte';

	type Props = {
		/** Oldest first: a version always comes after the one it was made from. */
		nodes: N[];
		head: string;
		selected: string | null;
		onselect: (id: string | null) => void;
		/** What a version's row says. */
		row: Snippet<[N]>;
		/** The selected version's actions, drawn under its row. */
		actions?: Snippet<[N]>;
		/** A double tap on a row: open that version. */
		onopen?: (id: string) => void;
	};
	let { nodes, head, selected, onselect, row, actions, onopen }: Props = $props();

	const ROW = 60;
	const LANE = 14;
	const DOT = 5;
	/** The most of the panel's width the lanes may take: past it they draw closer together, so a history with many
	 *  branches keeps its rows readable. */
	const GRAPH_SHARE = 0.3;

	let panelWidth = $state(320);
	/** The height the selected version's actions take under its row: the rows after it move down by as much. */
	let gap = $state(0);
	/** The last tap, to tell a double tap: which row, and when. */
	let lastTap = { id: '', at: 0 };
	const DOUBLE_TAP_MS = 400;

	/**
	 * Scrolls what just opened into view, once the rows below have made room for it — and once a double tap could
	 * have come, so the row doesn't move from under its second tap.
	 */
	function reveal(el: HTMLElement) {
		const t = setTimeout(() => el.isConnected && el.scrollIntoView({ block: 'nearest', behavior: 'smooth' }), DOUBLE_TAP_MS);
		return () => clearTimeout(t);
	}

	function tap(id: string) {
		const now = performance.now();
		const double = !!onopen && lastTap.id === id && now - lastTap.at < DOUBLE_TAP_MS;
		lastTap = double ? { id: '', at: 0 } : { id, at: now };
		if (double) {
			// The first tap selected it, the second would unselect it: it stays selected, and opens.
			onselect(id);
			onopen(id);
		} else onselect(selected === id ? null : id);
	}

	/** Lanes: the current version's ancestry is lane 0; a node's first child continues its lane, the rest branch. */
	const graph = $derived.by(() => {
		const byId = new Map(nodes.map((n) => [n.id, n]));
		const order = new Map(nodes.map((n, i) => [n.id, i]));
		const children = new Map<string, N[]>();
		for (const n of nodes) if (n.parent && byId.has(n.parent)) children.set(n.parent, [...(children.get(n.parent) ?? []), n]);
		const current = new Set<string>();
		for (let at: N | undefined = byId.get(head); at; at = at.parent ? byId.get(at.parent) : undefined) current.add(at.id);

		const lane = new Map<string, number>();
		let lanes = 0;
		const stack: [N, number][] = nodes.filter((n) => !n.parent || !byId.has(n.parent)).map((n) => [n, lanes++] as [N, number]);
		stack.reverse();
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
		/** Where row `r` starts: after the selected row, below its actions. */
		const open = actions && selected !== null ? (row.get(selected) ?? -1) : -1;
		const top = (r: number) => r * ROW + (open >= 0 && r > open ? gap : 0);
		const y = (r: number) => top(r) + ROW / 2;
		const edges = nodes
			.filter((n) => n.parent && row.has(n.parent))
			.map((n) => {
				const [x1, y1, x2, y2] = [x(lane.get(n.id)!), y(row.get(n.id)!), x(lane.get(n.parent!)!), y(row.get(n.parent!)!)];
				const d = x1 === x2 ? `M${x1},${y1}V${y2}` : `M${x1},${y1}V${y2 - ROW / 2}C${x1},${y2 - ROW / 4} ${x2},${y2 - ROW / 4} ${x2},${y2}`;
				return { d, main: current.has(n.id) };
			});
		return { rows, lane, edges, width: x(Math.max(lanes - 1, 0)) + LANE / 2, x, y, top, open, height: rows.length * ROW + (open >= 0 ? gap : 0) };
	});
</script>

<div class="relative overflow-hidden" style:height="{graph.height}px" bind:clientWidth={panelWidth}>
	<svg class="pointer-events-none absolute top-0 left-0" width={graph.width} height={graph.height} aria-hidden="true">
		{#each graph.edges as e, i (i)}
			<path d={e.d} fill="none" stroke="currentColor" stroke-width="1.5" class={e.main ? 'text-fg-2' : 'text-muted'} />
		{/each}
		{#each graph.rows as n, r (n.id)}
			<circle
				cx={graph.x(graph.lane.get(n.id) ?? 0)}
				cy={graph.y(r)}
				r={n.id === head ? DOT + 1 : DOT}
				class={n.id === head ? 'fill-fg' : n.kind === 'auto' ? 'fill-panel stroke-fg-2' : 'fill-fg-2'}
				stroke-width="1.5"
			/>
		{/each}
	</svg>
	{#each graph.rows as n, r (n.id)}
		<button
			type="button"
			class="absolute right-0 flex min-w-0 touch-manipulation flex-col justify-center overflow-hidden rounded pr-2 text-left {selected === n.id ? 'bg-raised' : 'hover:bg-raised/60'}"
			style:top="{graph.top(r)}px"
			style:height="{ROW}px"
			style:left="{graph.width + 6}px"
			aria-current={n.id === head ? 'true' : undefined}
			aria-expanded={selected === n.id}
			onclick={() => tap(n.id)}
		>
			{@render row(n)}
		</button>
		{#if actions && r === graph.open}
			<div class="absolute right-0" style:top="{(r + 1) * ROW}px" style:left="{graph.width + 6}px" bind:clientHeight={gap} {@attach reveal}>
				{@render actions(n)}
			</div>
		{/if}
	{/each}
</div>
