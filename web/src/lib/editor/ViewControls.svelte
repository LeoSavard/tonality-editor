<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
How the photo is looked at, not what is done to it: focus peaking, the split against the version compared, the camera's
own rendering, the soft proof, the AF point, and the space the photo is shown and exported in. On a phone they are the
View sheet; on a desktop, the chips under the histogram. The histogram, the loupe and focus peaking stay on the photo
(the owner's call, 2026-11-18; peaking since 2026-12-17), so the sheet leaves them out. -->
<script lang="ts">
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { hasModule } from '$lib/modules';
	import ProofControls from '$lib/modules/proof/ProofControls.svelte';
	import { SPACE_LABELS } from '$lib/settings';
	import type { Editor } from './editor.svelte';

	let { ed, withLoupe = false, withPeaking = true }: { ed: Editor; withLoupe?: boolean; withPeaking?: boolean } = $props();
	const SPACES = ['srgb', 'display-p3'] as const;
</script>

<div class="grid gap-3 pointer-fine:gap-2">
	<div class="flex flex-wrap gap-2 pointer-fine:gap-1.5" role="group" aria-label="Viewing aids">
		{#if withPeaking}<Chip pressed={ed.peaking} onclick={() => { ed.peaking = !ed.peaking; ed.schedule(); }}>Focus peaking</Chip>{/if}
		{#if !ed.fallback && ed.peaking && ed.modelMasks && ed.maskSet?.names.includes('subject')}
			<Chip pressed={ed.peakSubject} title="Peak only on the subject: is the subject sharp?" onclick={() => { ed.peakSubject = !ed.peakSubject; ed.applyPeaking(); }}>Subject</Chip>
		{/if}
		{#if withLoupe}<Chip pressed={ed.loupeOver} title="The detail at full resolution, over the photo" onclick={() => (ed.loupeOver = !ed.loupeOver)}>Loupe</Chip>{/if}
		<Chip pressed={ed.split} title="The compared version — as shot until you choose one in History — left of a line you can drag, the edit right of it" onclick={() => ed.setSplit(!ed.split)}>Split</Chip>
		{#if ed.cameraOffered}
			<Chip pressed={ed.showCamera} title="The camera's own rendering beside the edit" onclick={() => { ed.showCamera = !ed.showCamera; if (ed.showCamera) ed.split = false; ed.schedule(); }}>Camera's rendering</Chip>
		{/if}
		<!-- Without WebGPU, no soft proof: only the GPU here draws it. -->
		{#if !ed.fallback && hasModule(ed.capabilities, 'proof')}
			<Chip pressed={ed.proofView.on} title="Soft proof: how the photo will look printed through a printer profile, and what the print can't hold" onclick={() => { ed.proofView.on = !ed.proofView.on; ed.schedule(true); }}>Soft proof</Chip>
		{/if}
		{#if ed.meta?.info.afPoint}
			<Chip pressed={ed.showAfPoint} onclick={() => (ed.showAfPoint = !ed.showAfPoint)}>AF point</Chip>
		{/if}
	</div>
	{#if ed.cameraOffered}
		<div class="grid gap-1">
			<div class="flex flex-wrap items-center gap-2 pointer-fine:gap-1.5">
				<Chip disabled={ed.matching || ed.readOnly} title="Set this photo's look — tone rendering, tone curve, saturation, colour grading and the mixer — to match the camera's own rendering; crop, lens, detail and masks are kept" onclick={() => ed.matchToCamera()}>{ed.matching ? 'Matching…' : 'Match the camera'}</Chip>
				<Info term="match-camera" label="Match the camera" />
			</div>
			{#if ed.matchNote}<p class="text-xs text-fg-2" role="status">{ed.matchNote}</p>{/if}
		</div>
	{/if}
	{#if ed.proofView.on && !ed.fallback && hasModule(ed.capabilities, 'proof')}<ProofControls value={ed.proofView.options} onchange={ed.setProof} />{/if}
	<!-- "Output", not "Display": the space decides the export as well as the screen. -->
	<div class="flex flex-wrap items-center gap-2 pointer-fine:gap-1.5" role="radiogroup" aria-label="Viewing and exporting in">
		<span class="text-sm text-fg-2 pointer-fine:text-xs">Output</span>
		{#each SPACES as sp (sp)}
			<Chip checked={ed.displaySpace === sp} title="View and export in {SPACE_LABELS[sp]}" onclick={() => ed.setOutputSpace(sp)}>{sp === 'srgb' ? 'sRGB' : 'Display P3'}</Chip>
		{/each}
		<Info term="colour-space" label="sRGB and Display P3" />
	</div>
</div>
