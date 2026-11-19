<!-- SPDX-License-Identifier: Apache-2.0
The editor's view: everything drawn from `ed` (`$lib/editor/editor.svelte`). -->
<script lang="ts">
	import { tick, untrack } from 'svelte';
	import { api } from '$lib/api';
	import { saveSettings, settings, SPACE_LABELS } from '$lib/settings';
	import LookTools from '$lib/ui/LookTools.svelte';
	import Histogram from '$lib/ui/Histogram.svelte';
	import Loupe from '$lib/ui/Loupe.svelte';
	import Readout from '$lib/ui/Readout.svelte';
	import ExportSheet from '$lib/ui/ExportSheet.svelte';
	import HistoryPanel from '$lib/ui/HistoryPanel.svelte';
	import MasksPanel from '$lib/ui/MasksPanel.svelte';
	import CropOverlay from '$lib/ui/CropOverlay.svelte';
	import GradientHandles from '$lib/ui/GradientHandles.svelte';
	import GradingSection from '$lib/ui/sections/GradingSection.svelte';
	import LensSection from '$lib/ui/sections/LensSection.svelte';
	import SnapshotsBar from '$lib/ui/SnapshotsBar.svelte';
	import CropSection from '$lib/ui/sections/CropSection.svelte';
	import RetouchSection from '$lib/ui/sections/RetouchSection.svelte';
	import WhiteBalanceSection from '$lib/ui/sections/WhiteBalanceSection.svelte';
	import LightSection from '$lib/ui/sections/LightSection.svelte';
	import MonoSection from '$lib/ui/sections/MonoSection.svelte';
	import CurveSection from '$lib/ui/sections/CurveSection.svelte';
	import ColorSection from '$lib/ui/sections/ColorSection.svelte';
	import DetailSection from '$lib/ui/sections/DetailSection.svelte';
	import { hasModule } from '$lib/modules';
	import LutControls from '$lib/modules/luts/LutControls.svelte';
	import FilmRendering from '$lib/modules/film/FilmRendering.svelte';
	import FilmSection from '$lib/modules/film/FilmSection.svelte';
	import { startColourFilm } from '$lib/modules/film/look';
	import LayeredGrain from '$lib/modules/film/LayeredGrain.svelte';
	import StockControls from '$lib/modules/film/StockControls.svelte';
	import StockLoader from '$lib/modules/film/StockLoader.svelte';
	import LutLoader from '$lib/modules/luts/LutLoader.svelte';
	import IncompleteEdit from '$lib/ui/IncompleteEdit.svelte';
	import DepthSection from '$lib/modules/depth/DepthSection.svelte';
	import MaskLayerControls from '$lib/modules/masks/LayerControls.svelte';
	import MaskNotice from '$lib/modules/masks/Notice.svelte';
	import ProofControls from '$lib/modules/proof/ProofControls.svelte';
	import VirtualCopies from '$lib/modules/copies/VirtualCopies.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';
	import type { Section } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>


<svelte:head><title>{ed.meta?.fileName ?? 'Sidecar'}{ed.session.copy ? ` — ${ed.session.copy.name}` : ''}</title></svelte:head>
<svelte:window onkeydown={ed.keydown} />

{#snippet lensSection()}
	{#if ed.edit && ed.meta}<LensSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} info={ed.meta.info} developed={ed.developed} />{/if}
{/snippet}

{#snippet cropSection()}
	{#if ed.edit && ed.meta}<CropSection edit={ed.edit} readOnly={ed.readOnly} originalRatio={ed.originalRatio()} ongeometry={ed.setGeometry} onturn={ed.turn} onreset={ed.resetGeometry} oncommit={ed.committed} onupright={ed.fallback ? undefined : ed.upright} />{/if}
{/snippet}

{#snippet wbSection()}
	{#if ed.edit}<WhiteBalanceSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} asShot={ed.asShotWb} picking={ed.fallback || ed.readOnly ? undefined : ed.pickingWhite} onpick={(on) => (ed.pickingWhite = on)} fileProfile={ed.meta?.info.color.profile?.name} />{/if}
{/snippet}

{#snippet lightSection()}
	{#if ed.edit}<LightSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} />{/if}
{/snippet}

{#snippet monoSection()}
	{#if ed.edit}
		<MonoSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} colourFilm={hasModule(ed.capabilities, 'film') && !ed.developed ? startColourFilm : undefined}>
			{#snippet negative()}
				{#if hasModule(ed.capabilities, 'film')}<FilmSection edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} onnegative={ed.fallback || ed.readOnly ? undefined : ed.setNegative} pickingBase={ed.fallback || ed.readOnly ? undefined : ed.pickingBase} onpickbase={(on) => (ed.pickingBase = on)} />{/if}
			{/snippet}
			{#snippet film()}
				{#if hasModule(ed.capabilities, 'film')}<StockControls edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
			{/snippet}
			{#snippet colour()}
				{#if hasModule(ed.capabilities, 'film')}<FilmRendering edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} />{/if}
			{/snippet}
			{#snippet layers()}
				{#if hasModule(ed.capabilities, 'film')}<LayeredGrain edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
			{/snippet}
		</MonoSection>
	{/if}
{/snippet}

{#snippet lutSection()}
	{#if ed.edit}<LutControls edit={ed.edit} onchange={ed.update} oncommit={ed.committed} />{/if}
{/snippet}

{#snippet curveSection()}
	{#if ed.edit}<CurveSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} lut={ed.lut} />{/if}
{/snippet}

{#snippet detailSection()}
	{#if ed.edit}<DetailSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} assetKey={ed.key} loupeCenter={ed.loupeCenter} colorSpace={ed.displaySpace} />{/if}
{/snippet}

{#snippet depthSection()}
	{#if ed.edit}<DepthSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} available={ed.fallback ? true : ed.maskSet ? ed.maskSet.available && !!ed.maskSet.airlight : null} picking={ed.fallback || ed.readOnly ? undefined : ed.pickingFocus} onpick={(on) => (ed.pickingFocus = on)} />{/if}
{/snippet}

{#snippet retouchSection()}
	{#if ed.edit}
		<RetouchSection
			edit={ed.edit}
			onchange={ed.update}
			oncommit={ed.committed}
			tool={ed.retouchTool}
			selected={ed.spotSelected}
			settings={ed.spotSettings}
			readOnly={ed.readOnly || ed.fallback}
			ontool={(t) => {
				ed.retouchTool = t;
				ed.schedule();
			}}
			onselect={(i) => (ed.spotSelected = i)}
			onsettings={(p) => (ed.spotSettings = { ...ed.spotSettings, ...p })}
		/>
	{/if}
{/snippet}

{#snippet masksSection()}
	{#if ed.edit}
		<MasksPanel
			masks={ed.edit.masks ?? []}
			selected={ed.maskSelected}
			shown={ed.maskShown}
			brush={ed.brush}
			canPaint={!ed.fallback}
			curveLut={ed.maskCurves && ed.maskSelected !== null ? ed.maskCurves.subarray(ed.maskSelected * 4096, (ed.maskSelected + 1) * 4096) : null}
			disabled={ed.readOnly}
			onadd={ed.addMask}
			onremove={ed.removeMask}
			onselect={(i) => { ed.maskSelected = ed.maskSelected === i ? null : i; if (ed.maskSelected === null) ed.brush.mode = 'off'; ed.schedule(); }}
			onchange={ed.setMask}
			oncommit={ed.committed}
			onshow={(on) => { ed.maskShown = on; ed.schedule(); }}
			onbrush={(patch) => { Object.assign(ed.brush, patch); ed.schedule(); }}
			models={ed.modelMasks && ed.maskSet?.available ? ed.maskSet.names : []}
			>
			{#snippet notice()}{#if ed.modelMasks}<MaskNotice set={ed.maskSet} />{/if}{/snippet}
			{#snippet layerExtra(layer, i)}{#if ed.modelMasks}<MaskLayerControls {layer} {i} set={ed.maskSet} disabled={ed.readOnly} onchange={ed.setMask} oncommit={ed.committed} />{/if}{/snippet}
		</MasksPanel>
	{/if}
{/snippet}

{#snippet historySection()}
	<!-- The look taken elsewhere: copied, pasted, kept as presets (`$lib/ui/LookTools`). -->
	{#if ed.edit && ed.meta}<LookTools edit={() => $state.snapshot(ed.edit!)} defaults={() => ed.defaults} fileName={ed.meta.fileName} readOnly={ed.readOnly} onchange={ed.update} oncommit={ed.committed} offers={(m) => hasModule(ed.capabilities, m)} />{/if}
	<SnapshotsBar history={ed.session.versions} readOnly={ed.readOnly} ontake={(name) => ed.session.snapshot(name)} onopen={(id) => ed.session.openVersion(id)} onsplit={(id) => { ed.session.setCompare(id); ed.setSplit(true); }} />
	{#if ed.meta && hasModule(ed.capabilities, 'copies')}
		<VirtualCopies photoKey={ed.key} fileName={ed.meta.fileName} current={ed.session.copy} copies={ed.session.copies} readOnly={ed.readOnly} onnew={async (name) => { const k = await ed.session.newCopy(ed.key, name); if (k) location.assign(`/edit/${k}`); }} onrename={(id, name) => ed.session.renameCopy(ed.key, id, name)} onremove={(id) => ed.session.removeCopy(ed.key, id)} />
	{/if}
	{#if ed.session.versions}
		<HistoryPanel history={ed.session.versions} compareId={ed.compare?.id ?? null} busy={ed.session.versionsBusy || ed.session.saving} onopen={(id) => ed.session.openVersion(id)} oncompare={(id) => ed.session.setCompare(id)} onpick={(id, which) => ed.session.pickFrom(id, which)} onlabel={(id, label) => ed.session.labelVersion(id, label)} ondelete={ed.readOnly ? undefined : (id) => ed.session.deleteAfter(id)} copyId={ed.session.copy?.id ?? null} offers={(m) => hasModule(ed.capabilities, m)} />

	{:else}
		<p class="text-xs text-fg-2">Loading history…</p>
	{/if}
{/snippet}

{#snippet sectionDetails(s: { id: Section; label: string }, top: boolean)}
	<details
		id="section-{s.id}"
		class="{top ? 'border-t border-line' : 'border-t border-line/50'} py-2"
		open={ed.openSections.has(s.id) || (s.id === 'crop' && ed.cropOpen)}
		ontoggle={(e) => {
			const open = (e.currentTarget as HTMLDetailsElement).open;
			if (s.id === 'detail') ed.detailOpen = open;
			if (s.id === 'crop') ed.cropOpen = open;
			ed.rememberOpen(s.id, open);
		}}
	>
		<summary class="cursor-pointer py-1 text-xs font-medium">{s.label}</summary>
		<div class="pt-2">
			{#if s.id === 'lens'}{@render lensSection()}{:else if s.id === 'crop'}{@render cropSection()}{:else if s.id === 'wb'}{@render wbSection()}{:else if s.id === 'light'}{@render lightSection()}{:else if s.id === 'mono'}{@render monoSection()}{:else if s.id === 'curve'}{@render curveSection()}{:else if s.id === 'color'}{@render colorSection()}{:else if s.id === 'grading'}{@render gradingSection()}{:else if s.id === 'lut'}{@render lutSection()}{:else if s.id === 'depth'}{@render depthSection()}{:else if s.id === 'masks'}{@render masksSection()}{:else if s.id === 'retouch'}{@render retouchSection()}{:else if s.id === 'history'}{@render historySection()}{:else if ed.detailOpen}{@render detailSection()}{/if}
		</div>
	</details>
{/snippet}

{#snippet colorSection()}
	{#if ed.edit}<ColorSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} />{/if}
{/snippet}

{#snippet gradingSection()}
	{#if ed.edit}<GradingSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} />{/if}
{/snippet}

<div class="flex h-dvh flex-col overflow-hidden bg-ground text-fg select-none [-webkit-touch-callout:none] lg:flex-row">
	<div class="relative min-h-0 flex-1">
		{#if ed.missingNeeds.length}
			<IncompleteEdit missing={ed.missingNeeds} busy={ed.session.saving} readOnly={ed.readOnly} onwithout={ed.editWithout}>
				{#snippet load(n)}
					{#if n.kind === 'lut' && hasModule(ed.capabilities, 'luts')}<LutLoader need={n} onloaded={() => ed.needsTick++} />{/if}
					{#if n.kind === 'stock' && hasModule(ed.capabilities, 'film')}<StockLoader need={n} onloaded={() => ed.needsTick++} />{/if}
				{/snippet}
			</IncompleteEdit>
		{/if}
		<!-- The canvas stays mounted either way so its size observer and gesture handlers keep their bindings;
		     without WebGPU nothing ever draws into it and the server's JPEG sits on top. -->
		<canvas
			bind:this={ed.canvas}
			data-view
			title={ed.wide ? 'Hold, or press \\, to see it as shot · double click for 100 %' : undefined}
			class="block touch-none {ed.sideBySide ? (ed.wide ? 'h-full w-1/2' : 'h-1/2 w-full') : 'h-full w-full'} {ed.fallback ? 'invisible' : ''} {ed.pickingWhite || ed.pickingFocus || ed.probing ? 'cursor-crosshair' : ''}"
			onpointerdown={ed.canvasDown}
			onpointermove={ed.canvasMove}
			onpointerup={ed.canvasUp}
			onpointercancel={ed.canvasUp}
			onpointerleave={() => (ed.brushCursor = null)}
			oncontextmenu={(e) => e.preventDefault()}
		></canvas>
		{#if ed.split && !ed.fallback && !ed.sideBySide}
			<!-- The split's line, dragged to move it; the arrow keys move it too. -->
			<div
				class="absolute inset-y-0 z-10 w-6 -translate-x-1/2 cursor-ew-resize touch-none"
				style="left: {ed.splitAt * 100}%"
				role="slider"
				tabindex="0"
				aria-label="Split between {ed.compare?.label ?? (ed.developed ? 'as saved' : 'as shot')} and the edit"
				aria-valuemin={0}
				aria-valuemax={100}
				aria-valuenow={Math.round(ed.splitAt * 100)}
				onpointerdown={ed.dragSplit}
				onpointermove={ed.dragSplit}
				onkeydown={(e) => { if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { ed.splitAt = Math.min(Math.max(ed.splitAt + (e.key === 'ArrowLeft' ? -0.05 : 0.05), 0.02), 0.98); ed.schedule(); e.preventDefault(); } }}
			>
				<div class="mx-auto h-full w-0.5 bg-fg/80"></div>
				<span class="absolute top-2 right-4 rounded bg-ground/80 px-1.5 py-0.5 text-[0.6875rem] whitespace-nowrap text-fg-2">{ed.compare?.label ?? (ed.developed ? 'As saved' : 'As shot')}</span>
				<span class="absolute top-2 left-4 rounded bg-ground/80 px-1.5 py-0.5 text-[0.6875rem] text-fg-2">Edit</span>
			</div>
		{/if}
		{#if ed.sideBySide}
			<!-- After the canvas, so the canvas keeps its corner and everything drawn over it keeps its place. -->
			<!-- The same gestures as the canvas, in the canvas's coordinates: either side zooms and pans both. -->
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
				<span class="pointer-events-none absolute top-2 left-2 rounded bg-ground/80 px-2 py-1 text-xs text-fg-2">Camera</span>
			</div>
		{/if}
		{#if ed.fallback}
			<div class="absolute inset-0 flex items-center justify-center p-2">
				{#if ed.previewUrl}
					<img bind:this={ed.fallbackImg} src={ed.previewUrl} alt="" class="max-h-full max-w-full object-contain {ed.previewBusy ? 'opacity-60' : ''}" onload={() => { document.documentElement.dataset.picture = 'shown'; ed.schedule(); }} />
				{/if}
			</div>
			{#if ed.previewBusy}
				<p class="absolute inset-x-4 bottom-3 text-center text-xs text-fg-2">Rendering…</p>
			{/if}
		{/if}
		{#if ed.cropping && ed.edit && (ed.fallback ? ed.previewUrl : ed.proxyLoaded)}
			{@const r = ed.overlayRect(ed.layoutTick)}
			{@const c = ed.cropOnScreen()}
			{#if c}
				<CropOverlay
					rect={r}
					crop={c}
					ratio={ed.edit.geometry?.ratio ?? 0}
					accept={ed.cropFits}
					onchange={ed.setCrop}
					oncommit={ed.committed}
				/>
			{/if}
		{/if}
		{#if !ed.fallback && !ed.toolsHidden && !ed.cropping && !ed.readOnly && ed.proxyLoaded && ed.maskSelected !== null && (ed.wide || ed.section === 'masks') && ed.edit?.masks?.[ed.maskSelected]?.gradient && ed.proxySize(ed.layoutTick)}
			{@const i = ed.maskSelected}
			{@const tick = ed.layoutTick}
			<GradientHandles
				gradient={ed.edit.masks[i].gradient!}
				shown={ed.proxySize(tick)!}
				toScreen={(p) => ed.sourceToScreen(p, tick)}
				toSource={(x, y) => ed.screenToSource({ x: x * devicePixelRatio, y: y * devicePixelRatio })}
				onchange={(g) => { ed.setMask(i, { gradient: g }); ed.schedule(true); }}
				oncommit={ed.committed}
			/>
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
			<button type="button" class="absolute h-4 w-4 -translate-x-1/2 -translate-y-1/2 touch-none rounded-full border-2 border-white bg-black/30" style="left: {m.at.x}px; top: {m.at.y}px;" aria-label="Spot {i + 1}" onpointerdown={(e) => ed.dragSpot(e, i, 'at')}></button>
			{#if m.from}
				<button type="button" class="absolute h-4 w-4 -translate-x-1/2 -translate-y-1/2 touch-none rounded-full border-2 border-dashed border-white bg-black/30" style="left: {m.from.x}px; top: {m.from.y}px;" aria-label="Spot {i + 1}'s source" onpointerdown={(e) => ed.dragSpot(e, i, 'from')}></button>
			{/if}
		{/each}
		{#if ed.markerPos && ed.showAfPoint}
			<!-- While a tool is armed the marker steps aside: it is 28 px over the autofocus point, which on most
			     cameras is the middle of the frame, and that is exactly where someone aims to sample a neutral.
			     As a button it swallowed the tap, leaving the tool armed and nothing happening. -->
			<button
				type="button"
				class="absolute h-7 w-7 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-[#fadb26] shadow-[0_0_0_1px_rgba(0,0,0,0.4)] {ed.pickingWhite || ed.pickingFocus || ed.probing ? 'pointer-events-none' : ''}"
				style="left: {ed.markerPos.x}px; top: {ed.markerPos.y}px;"
				aria-label="Autofocus point — tap to check in the loupe"
				onclick={ed.jumpToAfPoint}
			></button>
		{/if}
		{#if ed.beforeHint && !ed.status && !ed.error}
			<p class="pointer-events-none absolute inset-x-4 top-[max(3.25rem,calc(env(safe-area-inset-top)+2.5rem))] mx-auto w-fit rounded bg-ground/80 px-3 py-1.5 text-center text-xs text-fg-2" role="status">
				{ed.wide ? 'Press \\ or hold the photo to see it as shot' : 'Press and hold the photo to see it as shot'}
			</p>
		{/if}
		{#if ed.status || ed.error}
			<p class="absolute inset-x-4 top-[max(1rem,env(safe-area-inset-top))] text-center text-sm {ed.error ? 'text-danger' : 'text-fg-2'}">{ed.error || ed.status}</p>
		{:else if ed.onDevice && ed.installedApp && !ed.onDeviceNoticeDismissed}
			<div role="note" class="absolute inset-x-4 bottom-[max(1rem,env(safe-area-inset-bottom))] mx-auto flex max-w-md items-start gap-2 rounded bg-ground/85 px-3 py-2 text-xs text-fg-2">
				<p class="flex-1">
					Developed on this device, so some advanced features might be missing.
					<a href="?server" data-sveltekit-reload class="underline underline-offset-2">Develop it on the server</a>
				</p>
				<button type="button" class="-my-1 px-1 text-fg-2" aria-label="Dismiss" onclick={() => (ed.onDeviceNoticeDismissed = true)}>×</button>
			</div>
		{:else if ed.capabilities?.adapter?.software && !ed.softwareNoticeDismissed}
			<!-- The server found no GPU and renders on the CPU (docs/PORTABILITY.md): right, but slow. -->
			<div role="note" class="absolute inset-x-4 bottom-[max(1rem,env(safe-area-inset-bottom))] mx-auto flex max-w-md items-start gap-2 rounded bg-ground/85 px-3 py-2 text-xs text-fg-2">
				<p class="flex-1">The server has no GPU and renders on its processor ({ed.capabilities.adapter.name}): the result is the same, but opening and exporting take longer.</p>
				<button type="button" class="-my-1 px-1 text-fg-2" aria-label="Dismiss" onclick={() => (ed.softwareNoticeDismissed = true)}>×</button>
			</div>
		{/if}
		<!-- The way back. Until this, the only way out of the editor on a phone was the browser's own back
		     gesture, which a photo opened from a share or a link does not always have. -->
		<a
			href="/"
			class="absolute top-[max(0.75rem,env(safe-area-inset-top))] left-3 grid size-8 place-items-center rounded-full bg-ground/80 text-fg-2"
			aria-label="Back to Sidecar"
			title="Back to Sidecar"
		>
			<svg viewBox="0 0 16 16" class="size-4" aria-hidden="true"><path d="M9.5 3.5 5 8l4.5 4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
		</a>
		<button
			type="button"
			class="absolute top-[max(0.75rem,env(safe-area-inset-top))] left-[3.25rem] grid size-8 place-items-center rounded-full {ed.toolsHidden ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}"
			aria-pressed={ed.toolsHidden}
			aria-label={ed.toolsHidden ? 'Show the editing tools' : 'Hide the editing tools'}
			title={ed.toolsHidden ? 'Show the editing tools (H)' : 'Hide the editing tools (H)'}
			onclick={() => ed.setToolsHidden(!ed.toolsHidden)}
		>
			<svg viewBox="0 0 16 16" class="size-4" aria-hidden="true"><rect x="1.75" y="2.25" width="12.5" height="11.5" rx="1.75" fill="none" stroke="currentColor" stroke-width="1.5" /><path d="M2 10h12" stroke="currentColor" stroke-width="1.5" /></svg>
		</button>
		{#if ed.wide && ed.toolsHidden && ed.edit && ed.meta}
			<nav class="absolute bottom-3 left-1/2 flex max-w-[calc(100%-1.5rem)] -translate-x-1/2 gap-1 overflow-x-auto rounded-full bg-panel/90 p-1" aria-label="Tools">
				{#each ed.sections as s (s.id)}
					<button type="button" class="h-8 shrink-0 rounded-full px-3 text-xs text-fg-2 hover:bg-raised" aria-label={s.label} onclick={() => ed.setToolsHidden(false, s.id)}>{s.short}</button>
				{/each}
			</nav>
		{/if}
		{#if ed.before}<span class="absolute top-[max(1rem,env(safe-area-inset-top))] left-24 rounded bg-ground/80 px-2 py-1 text-xs">{ed.compare?.label ?? (ed.developed ? 'As saved' : 'As shot')}</span>{/if}
		<div class="absolute top-[max(0.75rem,env(safe-area-inset-top))] right-3 grid justify-items-end gap-1.5">
			{#if !ed.wide && ed.showPhoneHistogram}
				<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
					<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} compact ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
				</div>
			{/if}
			{#if !ed.wide}
				<!-- With the photo's other toggles, above them: in the tool row it was pushed off a 390-pixel screen. -->
				<button type="button" aria-pressed={ed.showPhoneHistogram} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.showPhoneHistogram ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => (ed.showPhoneHistogram = !ed.showPhoneHistogram)}>Histogram</button>
				<button type="button" aria-pressed={ed.peaking} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.peaking ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => { ed.peaking = !ed.peaking; ed.schedule(); }}>Focus</button>
			{/if}
			{#if !ed.wide && !ed.fallback}
				<!-- Beside Focus, because checking detail is something one does at any time, not only while sharpening
				     (the October interface review, item 8). Detail keeps its own loupe. -->
				<button type="button" aria-pressed={ed.loupeOver} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.loupeOver ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => (ed.loupeOver = !ed.loupeOver)}>Loupe</button>
				{#if hasModule(ed.capabilities, 'proof')}
					<button type="button" aria-pressed={ed.proofView.on} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.proofView.on ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => { ed.proofView.on = !ed.proofView.on; ed.schedule(true); }}>Proof</button>
					{#if ed.proofView.on}<ProofControls value={ed.proofView.options} onchange={ed.setProof} />{/if}
				{/if}
				<button type="button" aria-pressed={ed.split} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.split ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => ed.setSplit(!ed.split)}>Split</button>
				{#if ed.cameraOffered}
					<button type="button" aria-pressed={ed.showCamera} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.showCamera ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => { ed.showCamera = !ed.showCamera; if (ed.showCamera) ed.split = false; ed.schedule(); }}>Camera</button>
				{/if}
				{/if}
				{#if !ed.wide}
					<button type="button" class="rounded-full bg-ground/80 px-2.5 py-1 text-[0.6875rem] text-fg-2" aria-label="Viewing and exporting in {SPACE_LABELS[ed.displaySpace]}: switch to {ed.displaySpace === 'srgb' ? 'Display P3' : 'sRGB'}" onclick={() => ed.setOutputSpace(ed.displaySpace === 'srgb' ? 'display-p3' : 'srgb')}>{ed.displaySpace === 'srgb' ? 'sRGB' : 'P3'}</button>
				{/if}
				{#if !ed.wide && !ed.fallback}
				{#if ed.meta?.info.afPoint}
					<button type="button" aria-pressed={ed.showAfPoint} class="rounded-full px-2.5 py-1 text-[0.6875rem] {ed.showAfPoint ? 'bg-fg text-ground' : 'bg-ground/80 text-fg-2'}" onclick={() => (ed.showAfPoint = !ed.showAfPoint)}>AF</button>
				{/if}
			{/if}
		</div>
		<!-- The loupe over a corner of the photo, from the toggle beside Focus. A tap on the photo moves it, as it
		     does for Detail's. Opposite the toggles, so neither covers the other. -->
		{#if ed.loupeOver && ed.edit && !ed.cropping && !ed.fallback}
			<div class="absolute bottom-[max(0.75rem,env(safe-area-inset-bottom))] left-3 w-40 lg:w-56">
				<Loupe assetKey={ed.key} edit={$state.snapshot(ed.edit)} center={ed.loupeCenter} colorSpace={ed.displaySpace} />
			</div>
		{/if}
		<!-- How far in, and the way back out. Only while zoomed: at fit there is nothing to say. On a desktop it is
		     the button that fits, since a wheel is easy to overshoot with; a phone pinches back and only reads the
		     number (the owner's call on the October interface review, item 2). -->
		{#if ed.zoomPercent && !ed.cropping && !ed.fallback}
			{#if ed.wide}
				<button
					type="button"
					class="absolute right-3 bottom-3 rounded-full bg-ground/80 px-2.5 py-1 text-[0.6875rem] text-fg-2 hover:bg-raised"
					title="Fit the photo (double click it for 100 %)"
					onclick={() => { ed.viewport = { zoom: 1, panX: 0, panY: 0 }; ed.schedule(); }}
				>Fit · {ed.zoomPercent} %</button>
			{:else}
				<span class="pointer-events-none absolute right-3 bottom-[max(0.75rem,env(safe-area-inset-bottom))] rounded-full bg-ground/80 px-2.5 py-1 text-[0.6875rem] text-fg-2" role="status">{ed.zoomPercent} %</span>
			{/if}
		{/if}
	</div>

	{#if ed.edit && ed.meta && !(ed.wide && ed.toolsHidden)}
		<!-- Phone: one tool at a time in a bottom sheet. Desktop: all sections in pipeline order. Tools hidden:
		     the phone keeps its tab row, the desktop a strip of tabs over the photo. -->
		<aside
			class="flex max-h-[48dvh] shrink-0 flex-col bg-panel pb-[max(0.75rem,env(safe-area-inset-bottom))] lg:max-h-none lg:w-80 lg:pb-3"
			style={!ed.wide && !ed.toolsHidden && ed.sheet.vh ? `height: ${ed.sheet.vh}dvh; max-height: ${ed.sheet.vh}dvh` : undefined}
		>
			{#if !ed.wide && !ed.toolsHidden}
				<!-- Hold, then drag: a press on the handle arms it (it lights up), and only then does moving resize the
				     panel, so a swipe that starts here by accident changes nothing (owner's call). -->
				<div
					class="flex h-5 shrink-0 touch-none items-center justify-center"
					role="separator"
					aria-orientation="horizontal"
					aria-label="Panel height: press and hold, then drag"
					onpointerdown={ed.sheetDown}
					onpointermove={ed.sheetMove}
					onpointerup={ed.sheetUp}
					onpointercancel={ed.sheetUp}
				>
					<span class="h-1 w-10 rounded-full transition-colors {ed.sheet.armed ? 'bg-fg' : 'bg-line'}"></span>
				</div>
			{/if}
			{#if !ed.toolsHidden}
			<header class="flex items-center justify-between gap-3 px-6 pt-3 pb-2 lg:flex-col lg:items-stretch lg:gap-2 lg:px-4">
				<div class="min-w-0 text-xs text-fg-2">
					<p class="truncate text-sm text-fg">{ed.meta.fileName}{#if ed.session.copy}<span class="text-fg-2"> — {ed.session.copy.name}</span>{/if}</p>
					<p class="truncate">{ed.cameraLine(ed.meta.info)}</p>
				</div>
				<div class="flex shrink-0 gap-2">
					<button type="button" class="grid size-9 place-items-center rounded bg-raised text-fg-2 disabled:opacity-40" aria-label="Undo" title="Undo (⌘Z)" disabled={!ed.session.canUndo || ed.readOnly} onclick={() => ed.session.undo()}>
						<svg viewBox="0 0 16 16" class="size-4" aria-hidden="true"><path d="M6 3 2 7l4 4M2.5 7H10a4 4 0 0 1 0 8H8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
					</button>
					<button type="button" class="grid size-9 place-items-center rounded bg-raised text-fg-2 disabled:opacity-40" aria-label="Redo" title="Redo (⇧⌘Z)" disabled={!ed.session.canRedo || ed.readOnly} onclick={() => ed.session.redo()}>
						<svg viewBox="0 0 16 16" class="size-4 -scale-x-100" aria-hidden="true"><path d="M6 3 2 7l4 4M2.5 7H10a4 4 0 0 1 0 8H8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" /></svg>
					</button>
					<button type="button" class="h-9 rounded bg-raised px-3 text-sm" title="Export (E)" onclick={() => (ed.exporting = true)}>Export</button>
					<button type="button" class="h-9 rounded bg-fg px-4 text-sm font-medium text-ground disabled:bg-raised disabled:text-muted" disabled={!ed.session.dirty || ed.session.saving || ed.readOnly || !ed.session.writable} title={ed.session.writable ? undefined : ed.session.write === 'read-only' ? 'This folder is mounted read-only' : 'Sidecar may not write in this folder'} onclick={() => ed.session.commit()}>
						{ed.session.saving ? 'Saving…' : ed.session.dirty ? 'Save' : 'Saved'}
					</button>
				</div>
			</header>
			<div class="grid gap-2 px-6 lg:px-4">
				{#if ed.fallback}
					<p class="rounded bg-raised p-2 text-xs">
						This browser has no WebGPU, so the server is developing the photo — same result, but it
						updates when you let go of a slider rather than as you drag. Safari 26 or a current
						Chromium edits live.
					</p>
				{/if}
				{#if ed.readOnly}<p class="rounded bg-raised p-2 text-xs">A newer Sidecar edited this photo. Update Sidecar to change it.</p>{/if}
				{#if !ed.readOnly && ed.session.write === 'read-only'}<p class="rounded bg-raised p-2 text-xs text-warning">This folder is mounted read-only, so edits stay on this device as a draft. Export still works.</p>{/if}
				{#if !ed.readOnly && ed.session.write === 'denied'}<p class="rounded bg-raised p-2 text-xs text-warning">Sidecar's account may not write in this folder, so edits stay on this device as a draft. Export still works.</p>{/if}
				{#if ed.session.restoredDraft && ed.session.dirty}<p class="rounded bg-raised p-2 text-xs">Restored unsaved changes from this device.</p>{/if}
				{#if ed.session.savedFor}
					<p class="rounded bg-raised p-2 text-xs">
						This photo's sidecar was saved for a different file — the photo was replaced, or another one was
						renamed into its place. Its edit is shown, and saving keeps it for this photo.
						<button type="button" class="underline" onclick={() => ed.session.openVersion('original')}>Start from the original</button>
						instead; the earlier versions stay in History.
					</p>
				{/if}
				{#if ed.session.forked}
					<p class="rounded bg-raised p-2 text-xs">
						This photo was also saved somewhere else since you opened it. Both versions are kept —
						<button type="button" class="underline" onclick={() => { ed.section = 'history'; ed.session.forked = false; }}>see History</button>.
					</p>
				{/if}
			</div>
			{/if}

			{#if ed.wide}
			<div class="px-4 pb-2">
				<!-- Without WebGPU the server counts the histogram and paints the overlays into its preview
				     (`sidecar_worker::overlays`); the measuring tools still need the picture here. -->
				<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
					<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
				</div>
				{#if !ed.fallback}
				<details class="mt-1">
					<summary class="cursor-pointer text-[0.6875rem] text-fg-2">Measure</summary>
					<div class="mt-1">
						<Readout
							readings={ed.readings}
							probing={ed.probing}
							onprobe={(on) => (ed.probing = on)}
							probed={!!ed.probePoint}
							onclear={ed.clearProbe}
							title="{ed.meta?.fileName ?? 'photo'} · {SPACE_LABELS[ed.displaySpace]}"
						/>
					</div>
				</details>
				{/if}
				<div class="mt-1 flex flex-wrap items-center justify-between gap-2 text-[0.6875rem]">
					<div class="flex flex-wrap items-center gap-2">
						<button type="button" aria-pressed={ed.peaking} class="rounded-full px-2 py-0.5 {ed.peaking ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" onclick={() => { ed.peaking = !ed.peaking; ed.schedule(); }}>Focus peaking</button>
						{#if ed.peaking && ed.modelMasks && ed.maskSet?.names.includes('subject')}
							<button type="button" aria-pressed={ed.peakSubject} class="rounded-full px-2 py-0.5 {ed.peakSubject ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" title="Peak only on the subject: is the subject sharp?" onclick={() => { ed.peakSubject = !ed.peakSubject; ed.applyPeaking(); }}>Subject</button>
						{/if}
						{#if !ed.fallback}
							<button type="button" aria-pressed={ed.loupeOver} class="rounded-full px-2 py-0.5 {ed.loupeOver ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" title="The detail at full resolution, over the photo (Z opens Detail's own)" onclick={() => (ed.loupeOver = !ed.loupeOver)}>Loupe</button>
							{#if hasModule(ed.capabilities, 'proof')}
								<button type="button" aria-pressed={ed.proofView.on} class="rounded-full px-2 py-0.5 {ed.proofView.on ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" title="Soft proof: how the photo will look printed through a printer profile, and what the print can't hold" onclick={() => { ed.proofView.on = !ed.proofView.on; ed.schedule(true); }}>Proof</button>
							{/if}
							<button type="button" aria-pressed={ed.split} class="rounded-full px-2 py-0.5 {ed.split ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" title="The compared version — as shot until you choose one in History — left of a line you can drag, the edit right of it" onclick={() => ed.setSplit(!ed.split)}>Split</button>
							{#if ed.cameraOffered}
								<button type="button" aria-pressed={ed.showCamera} class="rounded-full px-2 py-0.5 {ed.showCamera ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" title="The camera's own rendering beside the edit" onclick={() => { ed.showCamera = !ed.showCamera; if (ed.showCamera) ed.split = false; ed.schedule(); }}>Camera</button>
							{/if}
						{#if ed.meta?.info.afPoint}
							<button type="button" aria-pressed={ed.showAfPoint} class="rounded-full px-2 py-0.5 {ed.showAfPoint ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" onclick={() => (ed.showAfPoint = !ed.showAfPoint)}>AF point</button>
						{/if}
						{/if}
					</div>
					<!-- "Output", not "Display": the space decides the export as well as the screen. -->
					<div class="flex items-center gap-1" role="radiogroup" aria-label="Viewing and exporting in" title="The colour space the photo is shown and exported in">
						<span class="pr-0.5 text-muted">Output</span>
						{#each ed.SPACES as sp (sp)}
							<button type="button" role="radio" aria-checked={ed.displaySpace === sp} title="View and export in {SPACE_LABELS[sp]}" class="rounded-full px-2 py-0.5 {ed.displaySpace === sp ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" onclick={() => ed.setOutputSpace(sp)}>{sp === 'srgb' ? 'sRGB' : 'P3'}</button>
						{/each}
					</div>
				</div>
				{#if ed.proofView.on && !ed.fallback && hasModule(ed.capabilities, 'proof')}<div class="mt-1"><ProofControls value={ed.proofView.options} onchange={ed.setProof} /></div>{/if}
			</div>

			{:else}
			<nav class="flex items-center gap-2 overflow-x-auto px-6 py-2" aria-label="Tools">
				{#each ed.groups as g (g.id)}
					{@const on = ed.groupOf(ed.section).id === g.id && !ed.toolsHidden}
					<button type="button" aria-pressed={on} class="h-8 shrink-0 rounded-full px-3 text-xs {on ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" aria-label={g.label} onclick={() => ed.setToolsHidden(false, ed.groupOf(ed.section).id === g.id ? ed.section : g.children[0])}>{g.short}</button>
				{/each}
			</nav>

			{#if !ed.toolsHidden && ed.groupOf(ed.section).children.length > 1}
				<div class="flex gap-1.5 overflow-x-auto px-6 pb-1" role="tablist" aria-label={ed.groupOf(ed.section).label}>
					{#each ed.groupOf(ed.section).children as id (id)}
						<button type="button" role="tab" aria-selected={ed.section === id} class="h-7 shrink-0 rounded-full px-2.5 text-[0.6875rem] {ed.section === id ? 'bg-raised text-fg' : 'text-fg-2'}" aria-label={ed.sectionById(id).label} onclick={() => (ed.section = id)}>{ed.sectionById(id).short}</button>
					{/each}
				</div>
			{/if}
			{#if !ed.toolsHidden}
			<div class="min-h-0 flex-1 overflow-y-auto overscroll-contain px-6 pt-1">
				{#if ed.section === 'lens'}{@render lensSection()}{:else if ed.section === 'crop'}{@render cropSection()}{:else if ed.section === 'wb'}{@render wbSection()}{:else if ed.section === 'light'}{@render lightSection()}{:else if ed.section === 'mono'}{@render monoSection()}{:else if ed.section === 'curve'}{@render curveSection()}{:else if ed.section === 'color'}{@render colorSection()}{:else if ed.section === 'grading'}{@render gradingSection()}{:else if ed.section === 'lut'}{@render lutSection()}{:else if ed.section === 'depth'}{@render depthSection()}{:else if ed.section === 'masks'}{@render masksSection()}{:else if ed.section === 'retouch'}{@render retouchSection()}{:else if ed.section === 'history'}{@render historySection()}{:else}{@render detailSection()}{/if}
			</div>
			{/if}

			{/if}
			{#if ed.wide}
			<div class="relative min-h-0 flex-1 overflow-y-auto px-4">
				{#each ed.groups as g (g.id)}
					{#if g.children.length === 1}
						{@render sectionDetails(ed.sectionById(g.children[0]), true)}
					{:else}
						<!-- One level of folding (owner's call): the group is a heading, its sections fold. -->
						<section class="border-t border-line pt-3 pb-1">
							<h2 class="py-1 text-[11px] font-semibold tracking-wide text-fg-2 uppercase">{g.label}</h2>
							{#each g.children as id (id)}{@render sectionDetails(ed.sectionById(id), false)}{/each}
						</section>
					{/if}
				{/each}
				<button type="button" class="mt-3 mb-1 text-[0.6875rem] text-muted underline underline-offset-2" onclick={() => (ed.showShortcuts = true)}>Keyboard shortcuts (?)</button>
			</div>
			{/if}
		</aside>
	{/if}
</div>

{#if ed.showShortcuts}
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="fixed inset-0 z-50 grid place-items-center bg-ground/70 p-4" onclick={() => (ed.showShortcuts = false)}>
		<div role="dialog" aria-modal="true" aria-label="Keyboard shortcuts" tabindex="-1" class="w-full max-w-md rounded bg-panel p-4 text-sm" onclick={(e) => e.stopPropagation()}>
			<div class="mb-3 flex items-baseline justify-between">
				<h2 class="font-medium">Keyboard shortcuts</h2>
				<button type="button" class="text-fg-2" aria-label="Close" onclick={() => (ed.showShortcuts = false)}>×</button>
			</div>
			<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-xs">
				{#each ed.SHORTCUTS as [k, what] (k)}<dt class="font-mono whitespace-nowrap text-fg">{k}</dt><dd class="text-fg-2">{what}</dd>{/each}
			</dl>
		</div>
	</div>
{/if}

{#if ed.exporting}<ExportSheet assetKey={ed.editKey} colorSpace={ed.displaySpace} prepare={() => ed.session.prepareExport()} onclose={() => (ed.exporting = false)} />{/if}
