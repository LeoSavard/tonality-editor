<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A history's versions, newest first, drawn as a tree: the line through the current version is the leftmost lane, and
each branch (an older version edited again, or another device saving at the same time) gets a lane of its own, a line
joining each version to the one it was made from. The photo's History (HistoryPanel) and a timeline's (the timeline
page) draw theirs with it, as the iPhone app's do with its VersionTreeList; what a row says is theirs (`row`). A tap
selects a version (again: unselects it), for its actions. -->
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
	};
	let { nodes, head, selected, onselect, row }: Props = $props();

	const ROW = 60;
	const LANE = 14;
	const DOT = 5;
	/** The most of the panel's width the lanes may take: past it they draw closer together, so a history with many
	 *  branches keeps its rows readable. */
	const GRAPH_SHARE = 0.3;

	let panelWidth = $state(320);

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
		const y = (r: number) => r * ROW + ROW / 2;
		const edges = nodes
			.filter((n) => n.parent && row.has(n.parent))
			.map((n) => {
				const [x1, y1, x2, y2] = [x(lane.get(n.id)!), y(row.get(n.id)!), x(lane.get(n.parent!)!), y(row.get(n.parent!)!)];
				const d = x1 === x2 ? `M${x1},${y1}V${y2}` : `M${x1},${y1}V${y2 - ROW / 2}C${x1},${y2 - ROW / 4} ${x2},${y2 - ROW / 4} ${x2},${y2}`;
				return { d, main: current.has(n.id) };
			});
		return { rows, lane, edges, width: x(Math.max(lanes - 1, 0)) + LANE / 2, x, y };
	});
</script>

<div class="relative overflow-hidden" style:height="{graph.rows.length * ROW}px" bind:clientWidth={panelWidth}>
	<svg class="pointer-events-none absolute top-0 left-0" width={graph.width} height={graph.rows.length * ROW} aria-hidden="true">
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
			class="absolute right-0 flex min-w-0 flex-col justify-center overflow-hidden rounded pr-2 text-left {selected === n.id ? 'bg-raised' : 'hover:bg-raised/60'}"
			style:top="{r * ROW}px"
			style:height="{ROW}px"
			style:left="{graph.width + 6}px"
			aria-current={n.id === head ? 'true' : undefined}
			aria-expanded={selected === n.id}
			onclick={() => onselect(selected === n.id ? null : n.id)}
		>
			{@render row(n)}
		</button>
	{/each}
</div>
