<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The photo and what is drawn over it: the canvas the GPU develops into (one element for the editor's whole life — every
surface keeps it), the split, the camera's own rendering, the crop frame, a gradient's handles, the brush, the eyes,
the retouch spots, the AF point, and what is said while it opens. The controls over the photo are each surface's own
(`controls`). -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { activity } from '$lib/activity.svelte';
	import CropOverlay from '$lib/ui/CropOverlay.svelte';
	import GradientHandles from '$lib/ui/GradientHandles.svelte';
	import IncompleteEdit from '$lib/ui/IncompleteEdit.svelte';
	import Loupe from '$lib/ui/Loupe.svelte';
	import { hasModule } from '$lib/modules';
	import LutLoader from '$lib/modules/luts/LutLoader.svelte';
	import StockLoader from '$lib/modules/film/StockLoader.svelte';
	import type { Editor } from './editor.svelte';

	let { ed, controls }: { ed: Editor; controls?: Snippet } = $props();
	/** The thumbnail stands in until the first frame: something photo-shaped at once (docs/UX-PLAN.md, B3). */
	let thumbFailed = $state(false);
	const opening = $derived(ed.fallback ? !ed.previewUrl : !ed.proxyLoaded);
	const asShot = $derived(ed.compare?.label ?? (ed.developed ? 'As saved' : 'As shot'));
	/** A box over the canvas, in CSS pixels, as a style. */
	const at = (r: { x: number; y: number; w: number; h: number }) => `left: ${r.x}px; top: ${r.y}px; width: ${r.w}px; height: ${r.h}px`;
	/** The part of the picture a tile is of, over the picture at `r`. */
	const part = (r: { x: number; y: number; w: number; h: number }, g: [number, number, number, number]) => at({ x: r.x + g[0] * r.w, y: r.y + g[1] * r.h, w: (g[2] - g[0]) * r.w, h: (g[3] - g[1]) * r.h });
	/** Without WebGPU, the split shows the compared version left of its line. */
	const splitShown = $derived(ed.split && !ed.before && !ed.clean && !!ed.splitUrl);
</script>

<div class="relative h-full min-h-0 w-full overflow-hidden bg-ground">
	{#if ed.missingNeeds.length}
		<IncompleteEdit missing={ed.missingNeeds} busy={ed.session.saving} readOnly={ed.readOnly} onwithout={ed.editWithout}>
			{#snippet load(n)}
				{#if n.kind === 'lut' && hasModule(ed.capabilities, 'luts')}<LutLoader need={n} onloaded={() => ed.needsTick++} />{/if}
				{#if n.kind === 'stock' && hasModule(ed.capabilities, 'film')}<StockLoader need={n} onloaded={() => ed.needsTick++} />{/if}
			{/snippet}
		</IncompleteEdit>
	{/if}
	{#if opening && !thumbFailed && !ed.error}
		<img src="/api/assets/{ed.key}/thumb" alt="" class="pointer-events-none absolute inset-0 h-full w-full object-contain opacity-70" onerror={() => (thumbFailed = true)} />
	{/if}
	{#if ed.fallback}
		<!-- Without WebGPU, the server's JPEGs, under the canvas: nothing draws into it, so it is clear and keeps the
		     gestures. Each sits where the view pass would draw the output (`imageRect`), so zoom and pan move it at once;
		     zoomed in, a sharper render of the part on screen lies over it, and the split's compared side under it. -->
		<div class="pointer-events-none absolute overflow-hidden select-none {ed.sideBySide ? (ed.wide ? 'inset-y-0 left-0 w-1/2' : 'inset-x-0 top-0 h-1/2') : 'inset-0'}">
			{#if splitShown && ed.fallbackPlace}
				<img src={ed.splitUrl} alt="" draggable="false" class="absolute max-w-none" style={at(ed.fallbackPlace)} />
			{/if}
			<div class="absolute inset-0" style={splitShown ? `clip-path: inset(0 0 0 ${ed.splitAt * 100}%)` : undefined}>
				{#if ed.previewUrl}
					<img bind:this={ed.fallbackImg} src={ed.previewUrl} alt="" draggable="false" class="absolute max-w-none {ed.fallbackPlace ? '' : 'invisible'}" style={ed.fallbackPlace ? at(ed.fallbackPlace) : undefined} onload={() => { document.documentElement.dataset.picture = 'shown'; ed.schedule(); }} />
				{/if}
				{#if ed.tileShown && ed.tile && ed.fallbackPlace}
					<img src={ed.tile.url} alt="" draggable="false" data-tile class="absolute max-w-none" style={part(ed.fallbackPlace, ed.tile.region)} />
				{/if}
				{#if ed.cropping && ed.fallbackPlace}
					{@const q = ed.cropOutline()}
					{#if q}
						<svg class="absolute overflow-visible" style={at(ed.fallbackPlace)} viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true">
							<path class="fill-ground" fill-rule="evenodd" d="M-1 -1H2V2H-1Z M{q.map((p) => p.join(' ')).join(' L')}Z" />
						</svg>
					{/if}
				{/if}
			</div>
		</div>
	{/if}
	<!-- The canvas stays mounted either way so its size observer and gesture handlers keep their bindings; without
	     WebGPU nothing ever draws into it, and the server's pictures sit under it. -->
	<canvas
		bind:this={ed.canvas}
		data-view
		aria-label="The photo. Press and hold to see it {asShot.toLowerCase()}; double tap for 100 %."
		title={ed.wide ? 'Hold, or press \\, to see it as shot · double click for 100 %' : undefined}
		class="relative block touch-none {ed.sideBySide ? (ed.wide ? 'h-full w-1/2' : 'h-1/2 w-full') : 'h-full w-full'} {ed.pickingWhite || ed.pickingFocus || ed.probing || ed.pickingBase ? 'cursor-crosshair' : ''}"
		onpointerdown={ed.canvasDown}
		onpointermove={ed.canvasMove}
		onpointerup={ed.canvasUp}
		onpointercancel={ed.canvasUp}
		onpointerleave={() => (ed.brushCursor = null)}
		oncontextmenu={(e) => e.preventDefault()}
	></canvas>
	{#if ed.split && !ed.sideBySide}
		<!-- The split's line, dragged to move it; the arrow keys move it too. -->
		<div
			class="absolute inset-y-0 z-10 w-11 -translate-x-1/2 cursor-ew-resize touch-none"
			style="left: {ed.splitAt * 100}%"
			role="slider"
			tabindex="0"
			aria-label="Split between {asShot.toLowerCase()} and the edit"
			aria-valuemin={0}
			aria-valuemax={100}
			aria-valuenow={Math.round(ed.splitAt * 100)}
			onpointerdown={ed.dragSplit}
			onpointermove={ed.dragSplit}
			onkeydown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { ed.splitAt = Math.min(Math.max(ed.splitAt + (e.key === 'ArrowLeft' ? -0.05 : 0.05), 0.02), 0.98); ed.schedule(); e.preventDefault(); } }}
		>
			<div class="mx-auto h-full w-0.5 bg-fg/80"></div>
			<span class="absolute top-2 right-7 rounded bg-ground px-1.5 py-0.5 text-xs whitespace-nowrap text-fg">{asShot}</span>
			<span class="absolute top-2 left-7 rounded bg-ground px-1.5 py-0.5 text-xs text-fg">Edit</span>
		</div>
	{/if}
	{#if ed.sideBySide}
		<!-- After the canvas, so the canvas keeps its corner and everything drawn over it keeps its place. The same
		     gestures as the canvas, in the canvas's coordinates: either side zooms and pans both. -->
		<div
			bind:this={ed.cameraPane}
			data-view
			role="img"
			aria-label="The camera's own rendering, at the edit's zoom and position"
			class="absolute touch-none overflow-hidden border-line bg-ground {ed.wide ? 'inset-y-0 right-0 w-1/2 border-l' : 'inset-x-0 bottom-0 h-1/2 border-t'} {ed.pickingWhite || ed.pickingFocus || ed.probing ? 'cursor-crosshair' : ''}"
			onpointerdown={ed.canvasDown}
			onpointermove={ed.canvasMove}
			onpointerup={ed.canvasUp}
			onpointercancel={ed.canvasUp}
			oncontextmenu={(e) => e.preventDefault()}
		>
			<img
				bind:this={ed.cameraImg}
				src="/api/assets/{ed.key}/camera"
				alt=""
				draggable="false"
				class="pointer-events-none absolute top-0 left-0 max-w-none origin-top-left select-none {ed.cameraTransform ? '' : 'invisible'}"
				style="transform: {ed.cameraTransform}"
				onload={() => ed.schedule()}
				onerror={() => {
					ed.cameraMissing = true;
					ed.showCamera = false;
				}}
			/>
			<span class="pointer-events-none absolute top-2 left-2 rounded bg-ground px-2 py-1 text-xs text-fg">Camera</span>
		</div>
	{/if}
	{#if ed.cropping && ed.edit && (ed.fallback ? ed.previewUrl : ed.proxyLoaded)}
		{@const r = ed.overlayRect(ed.layoutTick)}
		{@const c = ed.cropOnScreen()}
		{#if c}
			<CropOverlay rect={r} crop={c} ratio={ed.edit.geometry?.ratio ?? 0} accept={ed.cropFits} onchange={ed.setCrop} oncommit={ed.committed} />
		{/if}
	{/if}
	{#if !ed.toolsHidden && !ed.cropping && !ed.readOnly && (ed.fallback ? !!ed.previewUrl : ed.proxyLoaded) && ed.maskSelected !== null && (ed.wide || ed.section === 'masks') && ed.edit?.masks?.[ed.maskSelected]?.gradient && ed.proxySize(ed.layoutTick)}
		{@const i = ed.maskSelected}
		{@const at = ed.layoutTick}
		<GradientHandles
			gradient={ed.edit.masks[i].gradient!}
			shown={ed.proxySize(at)!}
			toScreen={(p) => ed.sourceToScreen(p, at)}
			toSource={(x, y) => ed.screenToSource({ x: x * devicePixelRatio, y: y * devicePixelRatio })}
			onchange={(g) => { ed.setMask(i, { gradient: g }); ed.schedule(true); }}
			oncommit={ed.committed}
		/>
	{/if}
	{#if ed.strokeLine && ed.strokeLine.points.length}
		{@const l = ed.strokeLine}
		<!-- Without WebGPU, the stroke as it is painted, until the server's render has it: the brush's width, round as its
		     dabs are, as strong as its flow, softened by its feather; erasing in dark. -->
		<svg class="pointer-events-none absolute inset-0 h-full w-full overflow-visible" aria-hidden="true" data-stroke>
			<defs><filter id="stroke-feather" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation={(l.r * l.feather) / 3} /></filter></defs>
			<polyline points={l.points.map((p) => `${p.x},${p.y}`).join(' ')} fill="none" stroke={l.erase ? '#000' : '#fff'} stroke-opacity={0.25 + 0.35 * l.flow} stroke-width={l.r * 2} stroke-linecap="round" stroke-linejoin="round" filter={l.feather > 0 ? 'url(#stroke-feather)' : undefined} />
		</svg>
	{/if}
	{#if ed.brushCursor && ed.painting}
		<div class="pointer-events-none absolute rounded-full border border-white/80 shadow-[0_0_0_1px_rgba(0,0,0,0.5)]" style="left: {ed.brushCursor.x - ed.brushCursor.r}px; top: {ed.brushCursor.y - ed.brushCursor.r}px; width: {ed.brushCursor.r * 2}px; height: {ed.brushCursor.r * 2}px;"></div>
	{/if}
	{#each ed.eyeMarks as m, k (k)}
		<!-- Each face's eyes, rated by the focus measure: green is sharp, amber soft (module `masks`). -->
		<span class="pointer-events-none absolute h-5 w-5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 {m.sharp ? 'border-[#3ddc84]' : 'border-dashed border-[#f5a524]'} shadow-[0_0_0_1px_rgba(0,0,0,0.4)]" style="left: {m.x}px; top: {m.y}px;" role="img" aria-label={m.label} title={m.label}></span>
	{/each}
	{#each ed.spotMarks as m, i (i)}
		<svg class="pointer-events-none absolute inset-0 h-full w-full overflow-visible" aria-hidden="true">
			{#if m.from}
				<line x1={m.at.x} y1={m.at.y} x2={m.from.x} y2={m.from.y} stroke="white" stroke-opacity="0.6" stroke-width="1" />
				<circle cx={m.from.x} cy={m.from.y} r={m.r} fill="none" stroke="white" stroke-dasharray="4 3" stroke-width="1.5" />
			{/if}
			<circle cx={m.at.x} cy={m.at.y} r={m.r} fill="none" stroke={ed.spotSelected === i ? '#fadb26' : 'white'} stroke-width={ed.spotSelected === i ? 2 : 1.5} />
		</svg>
		<!-- 24 px handles (WCAG 2.2's minimum) drawn as 16 px rings: the photo stays visible under them. -->
		<button type="button" class="absolute grid size-6 -translate-x-1/2 -translate-y-1/2 touch-none place-items-center" style="left: {m.at.x}px; top: {m.at.y}px;" aria-label="Spot {i + 1}" onpointerdown={(e) => ed.dragSpot(e, i, 'at')}><span class="size-4 rounded-full border-2 border-white bg-black/30"></span></button>
		{#if m.from}
			<button type="button" class="absolute grid size-6 -translate-x-1/2 -translate-y-1/2 touch-none place-items-center" style="left: {m.from.x}px; top: {m.from.y}px;" aria-label="Spot {i + 1}'s source" onpointerdown={(e) => ed.dragSpot(e, i, 'from')}><span class="size-4 rounded-full border-2 border-dashed border-white bg-black/30"></span></button>
		{/if}
	{/each}
	{#if ed.markerPos && ed.showAfPoint}
		<!-- While a tool is armed the marker steps aside: it is over the autofocus point, which on most cameras is the
		     middle of the frame, and that is exactly where someone aims to sample a neutral. -->
		<button
			type="button"
			class="absolute h-7 w-7 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-[#fadb26] shadow-[0_0_0_1px_rgba(0,0,0,0.4)] {ed.pickingWhite || ed.pickingFocus || ed.probing ? 'pointer-events-none' : ''}"
			style="left: {ed.markerPos.x}px; top: {ed.markerPos.y}px;"
			aria-label="Autofocus point — tap to check in the loupe"
			onclick={ed.jumpToAfPoint}
		></button>
	{/if}
	{#if ed.beforeHint && !ed.status && !ed.error}
		<!-- On a phone, clear of what sits on the photo's top right: left of the column of buttons and under the
		     histogram, and over the loupe in the other corner for the few seconds it shows. -->
		<p class="pointer-events-none absolute mx-auto w-fit rounded bg-ground px-3 py-1.5 text-center text-sm text-fg {ed.wide ? 'inset-x-4 top-3' : `left-4 right-[calc(var(--control)+1rem)] z-10 ${ed.showPhoneHistogram ? 'top-18' : 'top-3'}`}" role="status">
			{ed.wide ? 'Press \\ or hold the photo to see it as shot' : 'Press and hold the photo to see it as shot'}
		</p>
	{/if}
	{#if ed.error}
		<div class="absolute inset-x-4 top-3 mx-auto grid max-w-md justify-items-center gap-2 rounded bg-ground p-3 text-center text-sm" role="alert">
			<p class="text-danger">{ed.error}</p>
			{#if opening}<a href="/" class="inline-flex min-h-control items-center text-fg underline underline-offset-4">Back to the folders</a>{/if}
		</div>
	{:else if ed.status}
		<p class="absolute inset-x-4 top-3 mx-auto flex w-fit items-center gap-2 rounded bg-ground px-3 py-1.5 text-sm text-fg" role="status">
			{#if opening}<span class="size-3 animate-spin rounded-full border-2 border-fg-2 border-t-transparent" aria-hidden="true"></span>{/if}
			{ed.status}
		</p>
	{:else if ed.onDevice && ed.installedApp && !ed.onDeviceNoticeDismissed}
		<div role="note" class="absolute inset-x-4 bottom-3 mx-auto flex max-w-md items-start gap-2 rounded bg-ground px-3 py-2 text-sm text-fg-2">
			<p class="flex-1">
				Developed on this device, so some advanced features might be missing.
				<a href="?server" data-sveltekit-reload class="underline underline-offset-2">Develop it on the server</a>
			</p>
			<button type="button" class="-my-2 min-h-control min-w-control text-fg-2" aria-label="Dismiss" onclick={() => (ed.onDeviceNoticeDismissed = true)}>×</button>
		</div>
	{:else if ed.capabilities?.adapter?.software && !ed.softwareNoticeDismissed}
		<!-- The server found no GPU and renders on the CPU (docs/PORTABILITY.md): right, but slow. -->
		<div role="note" class="absolute inset-x-4 bottom-3 mx-auto flex max-w-md items-start gap-2 rounded bg-ground px-3 py-2 text-sm text-fg-2">
			<p class="flex-1">No GPU on the server ({ed.capabilities.adapter.name}): the same result, but slower to open and export.</p>
			<button type="button" class="-my-2 min-h-control min-w-control text-fg-2" aria-label="Dismiss" onclick={() => (ed.softwareNoticeDismissed = true)}>×</button>
		</div>
	{/if}
	{#if ed.before}<span class="absolute top-3 left-1/2 -translate-x-1/2 rounded bg-ground px-2 py-1 text-sm">{asShot}</span>{/if}
	<!-- The loupe over a corner of the photo. A tap on the photo moves it, as it does for Sharpening and noise's. -->
	<!-- On a phone, a square in the top-left corner, 45 % of the photo's width (docs/STYLE.md, "The loupe"); the column
	     of buttons is on the other side. -->
	{#if ed.loupeOver && ed.edit && !ed.cropping && !ed.clean}
		<div class={ed.layout === 'desktop' ? 'absolute bottom-3 left-3 w-56' : 'absolute top-2 left-2 w-[min(45%,220px)]'}>
			<Loupe assetKey={ed.key} edit={$state.snapshot(ed.edit)} center={ed.loupeCenter} colorSpace={ed.displaySpace} square />
		</div>
	{/if}
	<!-- How far in, and the way back out: only while zoomed. On a desktop it is the button that fits, since a wheel is
	     easy to overshoot with; a phone pinches back and only reads the number (the owner's call). -->
	<!-- Work on the photo running longer than half a second ($lib/activity): a small chip at the bottom's middle, where
	     nothing else sits, fading in; shown in the photo-alone view too, since it says what the photo is doing. -->
	<div class="pointer-events-none absolute bottom-3 left-1/2 max-w-[calc(100%-1.5rem)] -translate-x-1/2 transition-opacity duration-200 {activity.shown ? 'opacity-100' : 'opacity-0'}" role="status" aria-live="polite">
		{#if activity.shown}
			<span class="inline-flex h-7 max-w-full items-center gap-1.5 rounded-control bg-ground/55 px-2.5 text-xs whitespace-nowrap text-fg backdrop-blur-sm">
				<span class="size-3 shrink-0 animate-spin rounded-full border-2 border-fg-2 border-t-transparent" aria-hidden="true"></span><span class="truncate">{activity.text}</span>{#if activity.elapsed > 0}<span class="shrink-0 tabular-nums text-fg-2">{activity.elapsed} s</span>{/if}
			</span>
		{/if}
	</div>
	{#if ed.zoomPercent && !ed.cropping && !ed.clean}
		{#if ed.wide}
			<button type="button" class="absolute right-3 bottom-3 min-h-8 rounded-full bg-ground px-3 text-xs text-fg hover:bg-raised" title="Fit the photo (double click it for 100 %)" onclick={() => { ed.viewport = { zoom: 1, panX: 0, panY: 0 }; ed.schedule(); }}>Fit · {ed.zoomPercent} %</button>
		{:else}
			<span class="pointer-events-none absolute right-3 bottom-3 rounded-full bg-ground px-2.5 py-1 text-xs text-fg" role="status">{ed.zoomPercent} %</span>
		{/if}
	{/if}
	{@render controls?.()}
</div>
