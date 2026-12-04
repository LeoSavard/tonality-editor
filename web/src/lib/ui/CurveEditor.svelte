<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Tone curve over display-encoded values. The drawn curve is the LUT the shader uses (monotone cubic, computed in
Rust), so what you see is exactly what renders. Tap empty space to add a point; double-tap a point to remove it. -->
<script lang="ts">
	type Props = {
		points: [number, number][];
		lut: Float32Array | null;
		onchange: (p: [number, number][]) => void;
		oncommit: () => void;
		/** Fill the box it is in, at its proportions, rather than stand square. */
		fill?: boolean;
	};
	let { points, lut, onchange, oncommit, fill = false }: Props = $props();

	let svg: SVGSVGElement;
	let dragging = -1;
	let lastTap = { index: -1, at: 0 };
	// Drawn in the box's own pixels, so a point stays round however the box is shaped; a margin keeps the points at
	// the corners whole (they were cut in half at the edge).
	let boxW = $state(240);
	let boxH = $state(240);
	const M = 10;
	const W = $derived(Math.max(1, boxW - 2 * M));
	const H = $derived(Math.max(1, (fill ? boxH : boxW) - 2 * M));
	const X = (x: number) => M + x * W;
	const Y = (y: number) => M + (1 - y) * H;

	function pathFor(l: Float32Array | null): string {
		if (!l) return '';
		let d = '';
		for (let i = 0; i <= 64; i++) {
			const x = i / 64;
			const y = l[Math.min(l.length - 1, Math.round(x * (l.length - 1)))];
			d += `${i ? 'L' : 'M'}${X(x).toFixed(1)},${Y(y).toFixed(1)}`;
		}
		return d;
	}

	// X and Y read W and H, so the path is redrawn when the box changes size too.
	const path = $derived(pathFor(lut));

	function toCurve(e: PointerEvent): [number, number] {
		const r = svg.getBoundingClientRect();
		const w = r.width - 2 * M;
		const h = r.height - 2 * M;
		return [Math.min(1, Math.max(0, (e.clientX - r.left - M) / w)), Math.min(1, Math.max(0, 1 - (e.clientY - r.top - M) / h))];
	}

	function down(e: PointerEvent) {
		svg.setPointerCapture(e.pointerId);
		const [x, y] = toCurve(e);
		const r = svg.getBoundingClientRect();
		const hit = points.findIndex(([px, py]) => Math.hypot((px - x) * (r.width - 2 * M), (py - y) * (r.height - 2 * M)) < 22);
		const now = performance.now();
		if (hit >= 0) {
			if (lastTap.index === hit && now - lastTap.at < 320 && hit > 0 && hit < points.length - 1) {
				onchange(points.filter((_, i) => i !== hit));
				oncommit();
				dragging = -1;
				return;
			}
			lastTap = { index: hit, at: now };
			dragging = hit;
			return;
		}
		const next = [...points, [x, y] as [number, number]].sort((a, b) => a[0] - b[0]);
		dragging = next.findIndex((p) => p[0] === x);
		onchange(next);
	}

	function move(e: PointerEvent) {
		if (dragging < 0) return;
		const [x, y] = toCurve(e);
		const next = points.map((p) => [...p] as [number, number]);
		const lo = dragging === 0 ? 0 : next[dragging - 1][0] + 0.01;
		const hi = dragging === next.length - 1 ? 1 : next[dragging + 1][0] - 0.01;
		const endpoint = dragging === 0 || dragging === next.length - 1;
		next[dragging] = [endpoint ? next[dragging][0] : Math.min(hi, Math.max(lo, x)), y];
		onchange(next);
	}

	function up() {
		if (dragging >= 0) oncommit();
		dragging = -1;
	}
</script>

<div class="{fill ? 'h-full' : 'aspect-square'} w-full" bind:clientWidth={boxW} bind:clientHeight={boxH}>
	<svg
		bind:this={svg}
		viewBox="0 0 {W + 2 * M} {H + 2 * M}"
		class="block h-full w-full touch-none rounded bg-ground"
		role="img"
		aria-label="Tone curve with {points.length} points"
		onpointerdown={down}
		onpointermove={move}
		onpointerup={up}
		onpointercancel={up}
	>
		<rect x={M} y={M} width={W} height={H} fill="none" stroke="#393939" stroke-width="1" />
		{#each [0.25, 0.5, 0.75] as g}
			<line x1={X(g)} x2={X(g)} y1={M} y2={M + H} stroke="#393939" stroke-width="1" />
			<line y1={Y(g)} y2={Y(g)} x1={M} x2={M + W} stroke="#393939" stroke-width="1" />
		{/each}
		<line x1={X(0)} y1={Y(0)} x2={X(1)} y2={Y(1)} stroke="#393939" stroke-width="1" stroke-dasharray="4 4" />
		<path d={path} fill="none" stroke="#f4f4f4" stroke-width="2" />
		{#each points as [x, y], i (i)}
			<circle cx={X(x)} cy={Y(y)} r="7" fill="#161616" stroke="#f4f4f4" stroke-width="2" />
		{/each}
	</svg>
</div>
