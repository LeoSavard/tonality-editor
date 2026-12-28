<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A clip (module `video`, docs/VIDEO.md, "The pages"): the player — the timeline's own viewer and strip over a timeline of
this clip alone (the owner, 2026-12-21, from the phone: docs/PEER.md P-34), a tap on the picture playing or pausing it,
a drag across the strip seeking, a pinch scaling its time — then the clip's length (Set in, Set out at the playhead),
its angle (Rotate, a quarter turn), its steadying (module `video-steady`: Steady, measured on the server), its sound (Level, Mute), its grade in the
library (the frame under the playhead graded in the photo editor, starting at the grade as it stands, its edit taken
back as the clip's grade when the page is shown again, the frame thrown away: `grading.ts`; a look pasted from a photo;
or a preset), and
Render with its progress, then the movie to play or download. Every change is kept as it is made. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import Button from '$lib/ui/kit/Button.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import * as presets from '$lib/state/presets';
	import { applySections, readLookClipboard, type LookClipboard } from '$lib/state/look-clipboard';
	import type { EditParams } from '$lib/types';
	import { goto } from '$app/navigation';
	import CodecChoice from '$lib/modules/video/CodecChoice.svelte';
	import * as grading from '$lib/modules/video/grading';
	import { budgetOf, clip as load, clock, colourLabel, follow, IDENTITY, posterUrl, proxy as askProxy, render as startRender, saveEdit, sizeOf, steady as startSteady, turnsOf, STEADY_BUDGET, VOLUME_DB, type Clip, type ClipEdit, type Codec, type Proxy, type RenderEvent } from '$lib/modules/video/video';
	import { keepOwnPreviews, wantsOwnPreviews } from '$lib/modules/video/copies';
	import type { Timeline } from '$lib/modules/video/storyline';
	import Viewer from '$lib/modules/video/cut/Viewer.svelte';
	import Tracks from '$lib/modules/video/cut/Tracks.svelte';
	import { LANE, RULER, STRIP } from '$lib/modules/video/cut/tracks/layout';
	import { hasModule } from '$lib/modules';
	import { HttpError } from '$lib/api';

	const key = $derived(page.params.key ?? '');

	let clip = $state<Clip | null>(null);
	/** The edit as it is being changed here. */
	let edit = $state<ClipEdit>({ ...IDENTITY });
	/** The edit as the server last kept it: what its posters show. */
	let kept = $state<ClipEdit>({ ...IDENTITY });
	/** The grade as it stands, as the server reads it (an old edit's, its still's edit). */
	let grade = $state<EditParams | null>(null);
	let error = $state('');

	// ---------- the preview: the worker's AV1 proxy, made once (or Immich's encode)
	let preview = $state<Proxy | null>(null);
	let previewTimer: ReturnType<typeof setTimeout> | undefined;
	/** The server's own preview is asked for by name: this browser showed no picture of Immich's encode. */
	let own = wantsOwnPreviews();
	async function watchPreview() {
		try {
			preview = await askProxy(key, own);
		} catch (e) {
			preview = { state: 'failed', error: e instanceof Error ? e.message : String(e) };
		}
		if (preview.state === 'queued' || preview.state === 'making') previewTimer = setTimeout(watchPreview, 1500);
	}
	/** The viewer found this browser can't show Immich's encode: the server's own preview is played in its place;
	 *  `always`, it showed no picture of it and said nothing, as it will of every such encode. */
	function ownInstead(always: boolean) {
		if (own) return;
		if (always) keepOwnPreviews();
		own = true;
		preview = { state: 'queued' };
		clearTimeout(previewTimer);
		watchPreview();
	}

	onMount(async () => {
		try {
			const r = await load(key);
			clip = r.clip;
			edit = r.edit;
			kept = r.edit;
			grade = r.grade;
			at = r.edit.inS;
			budget = budgetOf(r.edit);
		} catch (e) {
			error = e instanceof HttpError && e.status === 404 ? 'This clip isn’t here: its film may have been moved or removed.' : e instanceof Error ? e.message : String(e);
			return;
		}
		await takeBackGrade();
		watchPreview();
		fetch('/api/capabilities')
			.then((r) => (r.ok ? r.json() : null))
			.then((c) => (steadyOffered = !!c && hasModule(c, 'video-steady')))
			.catch(() => {});
		presets.list().then((l) => (presetList = l)).catch(() => (presetList = []));
		look = readLookClipboard();
	});
	onDestroy(() => {
		clearTimeout(previewTimer);
		clearTimeout(saveTimer);
		stopFollowing?.();
		stopSteadying?.();
	});

	// ---------- keeping the edit: each change, a moment after the last
	let saveTimer: ReturnType<typeof setTimeout> | undefined;
	let saving = $state(false);
	function change(next: Partial<ClipEdit>) {
		edit = { ...edit, ...next };
		clearTimeout(saveTimer);
		saveTimer = setTimeout(save, 400);
	}
	async function save() {
		const sent = $state.snapshot(edit) as ClipEdit;
		saving = true;
		try {
			const back = await saveEdit(key, sent);
			kept = back;
			grade = back.still ? grade : back.grade;
			// A change made while this was on its way stays; otherwise take the server's (in and out made sane).
			if (JSON.stringify($state.snapshot(edit)) === JSON.stringify(sent)) edit = back;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		saving = false;
	}

	// ---------- the player: a timeline of this clip alone, whole, in its own shape (as the phone's `ClipModel`); the
	// timeline page's viewer plays it with the clip's edit as the server keeps it (its grade, level and mute), and its
	// strip, fixed, seeks it
	/** The playhead, seconds of the clip; playing. */
	let at = $state(0);
	let playing = $state(false);
	const end = $derived(edit.outS ?? clip?.duration ?? 0);
	/** Turns of the stored picture, as the preview is: the clip's upright ones and the edit's. */
	const shown = $derived(clip ? turnsOf(clip, edit) : 0);
	const odd = $derived(shown % 2 === 1);
	/** The picture's width over its height, once turned. */
	const aspect = $derived(clip ? (odd ? clip.height / clip.width : clip.width / clip.height) : 16 / 9);
	/** The clip alone on a timeline: turned upright, its long side 3840 as a new timeline's, at its own rate. */
	const alone = $derived.by<Timeline | null>(() => {
		if (!clip) return null;
		const long = 3840;
		const [width, height] = aspect >= 1 ? [long, Math.round(long / aspect / 2) * 2] : [Math.round((long * aspect) / 2) * 2, long];
		return { id: `clip-${key}`, name: clip.name, width, height, fps_num: clip.fpsNum || 30, fps_den: clip.fpsDen || 1, items: [{ id: 'clip', key, in_s: 0, out_s: clip.duration }], updated: 0 };
	});
	/** The edit the viewer and strip show: the server's (its posters are drawn from what it keeps). */
	const shownEdits = $derived({ [key]: { edit: kept, grade: kept.still ? grade : (kept.grade ?? null) } });
	const previews = $derived<Record<string, Proxy>>(preview ? { [key]: preview } : {});
	const stripClips = $derived(clip ? { [key]: { duration: clip.duration, name: clip.name, edited: !!(kept.grade || kept.still || kept.steady || kept.turns || kept.volumeDb || kept.muted) } } : {});
	/** One clip tall: the ruler, the clip's picture and its sound under it. */
	const STRIP_HEIGHT = RULER + 8 + LANE + STRIP;
	function toggle() {
		if (!clip || preview?.state !== 'ready') return;
		if (!playing && at >= clip.duration - 0.05) at = 0;
		playing = !playing;
	}
	function seek(t: number) {
		playing = false;
		at = Math.min(Math.max(0, t), clip?.duration ?? 0);
	}
	const none = () => {};

	// ---------- the grade
	let presetList = $state<presets.Preset[]>([]);
	let presetId = $state('');
	/** The copied look, as read from storage: replaced whole, never changed in place, and so not made deeply reactive
	 *  (a reactive copy can't be cloned section by section as a paste takes it). */
	let look = $state.raw<LookClipboard | null>(null);
	let defaults: EditParams | null = null;
	/** The grade a paste or a preset goes onto: the clip's own, else the photo editor's defaults. A plain copy either
	 *  way, never a reactive one, so the sections taken into it can be cloned. */
	async function base(): Promise<EditParams> {
		const now = edit.still ? grade : edit.grade;
		if (now) return structuredClone($state.snapshot(now) as EditParams);
		if (!defaults) {
			const { ColorPacker } = await import('$lib/color/pack');
			defaults = (await ColorPacker.load()).defaultEdit();
		}
		return structuredClone(defaults);
	}
	async function pasteLook() {
		look = readLookClipboard();
		if (!look) return;
		try {
			const into = await base();
			applySections(into, look.edit, look.sections);
			change({ grade: into, gradeFrom: at, still: null });
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	/** A preset applied as it is chosen. */
	async function applyPreset(id: string) {
		presetId = id;
		const p = presetList.find((x) => x.id === id);
		if (!p) return;
		try {
			const into = await base();
			presets.apply(into, $state.snapshot(p) as presets.Preset);
			change({ grade: into, gradeFrom: at, still: null });
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}

	/** Grade this frame: the frame under the playhead opened in the photo editor, starting at the clip's grade as it
	 *  stands; its way back is the clip, where its edit is taken back as the grade (`takeBackGrade`). */
	let opening = $state(false);
	async function gradeInEditor() {
		opening = true;
		clearTimeout(saveTimer);
		await save();
		playing = false;
		try {
			const still = await grading.begin(grading.forClip(key), key, at);
			await goto(`/edit/${still}?back=${encodeURIComponent(`/videos/${key}`)}`);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		opening = false;
	}
	/** A frame graded in the photo editor, back: its edit, where it was changed, is the clip's grade, kept at once (an
	 *  old edit's still let go). */
	async function takeBackGrade() {
		const target = grading.forClip(key);
		for (const [t, g] of grading.waiting(target)) {
			if (t !== target) continue;
			const back = await grading.takeBack(t, g);
			if (back === undefined) continue;
			clearTimeout(saveTimer);
			grade = back;
			edit = { ...edit, grade: back, gradeFrom: g.at, still: null };
			await save();
		}
	}

	// ---------- the steadying (module `video-steady`): measured on the server, kept in the edit there
	let steadyOffered = $state(false);
	let steadyProgress = $state<RenderEvent | null>(null);
	let steadying = $state(false);
	let stopSteadying: (() => void) | undefined;
	/** The most the picture may be enlarged (the slider), a share of its size: kept in the clip's edit with its other
	 *  settings (`steadyBudget`), steadied or not, so it opens where it was left. */
	let budget = $state(STEADY_BUDGET.start);
	/** A new budget let go of while a steadying was still on its way: fitted once it is back. */
	let refitAfter = false;
	/** The slider let go: kept with the clip's settings, and the steadying fitted to it from what was measured. */
	function letGo() {
		change({ steadyBudget: budget });
		refit();
	}
	/** The steadying fitted to the budget from what was measured, in a moment. */
	function refit() {
		if (!edit.steady) return;
		if (steadying) refitAfter = true;
		else measureSteady(true);
	}
	async function measureSteady(again = false) {
		clearTimeout(saveTimer);
		await save();
		error = '';
		steadying = true;
		steadyProgress = null;
		try {
			const started = await startSteady(key, budget, again);
			stopSteadying?.();
			stopSteadying = follow(started.jobId, async (e) => {
				steadyProgress = e;
				if (e.kind === 'progress') return;
				steadying = false;
				if (e.kind === 'done') {
					// The server kept it in the edit: take its steadying, and the rest as it is here.
					const r = await load(key);
					kept = r.edit;
					edit = { ...edit, steady: r.edit.steady };
				}
				if (refitAfter) {
					refitAfter = false;
					refit();
				}
			});
		} catch (e) {
			steadying = false;
			error = e instanceof Error ? e.message : String(e);
		}
	}
	const STEADY_STAGES: Record<string, string> = { measure: 'Measuring the shake', motion: "Reading the phone's motion", fit: 'Fitting the path' };

	// ---------- the render
	let job = $state<{ id: string; file: string } | null>(null);
	let progress = $state<RenderEvent | null>(null);
	let stopFollowing: (() => void) | undefined;
	let codec = $state<Codec>('av1');
	async function render() {
		clearTimeout(saveTimer);
		await save();
		error = '';
		progress = null;
		try {
			const started = await startRender(key, codec);
			job = { id: started.jobId, file: started.file };
			stopFollowing?.();
			stopFollowing = follow(started.jobId, (e) => (progress = e));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	const rendering = $derived(!!job && (!progress || progress.kind === 'progress'));

	/** The worker's stages, as they are said here. */
	const STAGES: Record<string, string> = { decode: 'Reading the film', frames: 'Developing the frames', encode: 'Finishing the movie' };
	const level = (v: number) => `${v > 0 ? '+' : ''}${v.toFixed(1)} dB`;
	const graded = $derived(!!grade || !!kept.grade);
	const posterNow = $derived(clip ? posterUrl(key, kept, grade, at, 1280) : '');
</script>

<svelte:head><title>{clip?.name ?? 'Clip'} · Tonalité</title></svelte:head>

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 xl:max-w-none xl:px-6 pt-[max(1rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<header class="flex items-center gap-2">
		<a href="/videos" class="inline-flex min-h-control items-center text-sm text-fg-2">← Videos</a>
		<span class="ml-auto truncate text-sm text-fg-2">{clip?.name ?? ''}{saving ? ' · Saving' : ''}</span>
	</header>
	{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if clip}
		<!-- On a wide screen the player takes the room, as tall as the screen allows, and the tools sit beside it. -->
		<div class="xl:grid xl:grid-cols-[minmax(0,1fr)_24rem] xl:items-start xl:gap-8">
			<div class="xl:sticky xl:top-4">
				<!-- The player: the timeline's viewer, the picture turned as the clip is, graded as it is kept; a tap on it
				     plays or pauses. Before the preview is made, the frame under the playhead. -->
				<div class="relative mx-auto [--tall:60dvh] xl:[--tall:calc(100dvh-14rem)]" data-player style="aspect-ratio: {aspect}; width: min(100%, calc(var(--tall) * {aspect}))">
					{#if alone}
						<Viewer timeline={alone} {at} {playing} clips={{ [key]: clip }} edits={shownEdits} {previews} label="The clip's picture" ontime={(t) => { if (playing) at = t; }} onended={() => { playing = false; at = clip?.duration ?? 0; }} ontoggle={toggle} onown={(_, always) => ownInstead(always)} />
					{:else}
						<img src={posterNow} alt="" class="absolute inset-0 size-full rounded-card object-contain" />
					{/if}
					{#if preview && preview.state !== 'ready'}
						<p class="pointer-events-none absolute bottom-2 left-2 z-[1000] rounded-control bg-ground/55 px-2 py-1 text-xs text-fg backdrop-blur-sm tabular-nums">
							{#if preview.state === 'making'}Making a preview · {Math.round(preview.progress * 100)} %
							{:else if preview.state === 'queued'}A preview is queued
							{:else if preview.state === 'failed'}No preview: {preview.error}
							{:else}{preview.reason}{/if}
						</p>
					{/if}
				</div>

				<!-- Under it, the timeline's strip of this clip alone: a drag across it seeks, a pinch scales its time. -->
				{#if alone}
					<div class="mt-3" style="height: {STRIP_HEIGHT}px" data-at={at.toFixed(3)}>
						<Tracks timeline={alone} {at} {playing} selection={null} chosen={[]} clips={stripClips} thumb={(k, t, width) => posterUrl(k, kept, grade, t, Math.max(64, Math.round(width)))} carrying={null} onscrub={seek} onselect={none} onchoose={none} ontrim={none} onedge={none} onmove={none} ondrop={none} ontoggle={toggle} fixed label="The clip's strip" />
					</div>
				{/if}
				<!-- The clip's length marked on the film. -->
				<div class="relative mt-2 h-1 rounded-control bg-raised" aria-hidden="true">
					<div class="absolute inset-y-0 rounded-control bg-pick" style="left: {(edit.inS / clip.duration) * 100}%; width: {((end - edit.inS) / clip.duration) * 100}%"></div>
				</div>
			</div>
			<div class="xl:[&>:first-child]:mt-0">
				<section class="mt-5">
					<h2 class="text-sm font-medium">Length</h2>
					<p class="mt-1 text-sm text-fg-2 tabular-nums">In {clock(edit.inS)} · Out {clock(end)} · {(end - edit.inS).toFixed(1)} s</p>
					<div class="mt-2 flex flex-wrap gap-2">
						<Button onclick={() => change({ inS: Math.min(at, end) })}>Set in</Button>
						<Button onclick={() => change({ outS: Math.max(at, edit.inS) })}>Set out</Button>
						<Button variant="quiet" disabled={edit.inS === 0 && edit.outS === null} onclick={() => change({ inS: 0, outS: null })}>Whole clip</Button>
					</div>
				</section>

				<section class="mt-5">
					<h2 class="text-sm font-medium">Angle</h2>
					<div class="mt-2 flex items-center gap-2">
						<Button onclick={() => change({ turns: (edit.turns + 1) % 4 })}>Rotate ↻</Button>
						<span class="text-sm text-fg-2 tabular-nums">{edit.turns * 90}° · {sizeOf(clip, shown)}</span>
					</div>
				</section>

				{#if steadyOffered || edit.steady}
					<section class="mt-5">
						<h2 class="text-sm font-medium">Steadying <Info term="steadying" label="Steadying" /></h2>
						<p class="max-w-prose mt-1 text-sm text-fg-2">
							{#if edit.steady}{edit.steady.homographies ? "Steadied by the phone's motion" : 'Steadied by the picture'}, the picture enlarged by {Math.round((edit.steady.zoom - 1) * 100)} %.
							{:else}As it was shot. Steady measures the shake from the phone's motion or the picture.{/if}
						</p>
						{#if steadyOffered}
							<div class="mt-2">
								<Slider id="clip-steady-budget" label="Most enlargement" value={Math.round(budget * 100)} min={STEADY_BUDGET.min * 100} max={STEADY_BUDGET.max * 100} step={1} defaultValue={STEADY_BUDGET.start * 100} format={(v) => `${v} %`} onchange={(v) => (budget = v / 100)} oncommit={letGo} />
								<p class="max-w-prose mt-1 text-xs text-muted">Less keeps more picture and follows the camera; more holds it stiller.</p>
							</div>
						{/if}
						<div class="mt-2 flex flex-wrap items-center gap-2">
							<Button disabled={steadying || !steadyOffered} onclick={() => measureSteady()}>{steadying ? 'Measuring…' : edit.steady ? 'Measure again' : 'Steady'}</Button>
							{#if edit.steady}<Button variant="quiet" disabled={steadying} onclick={() => change({ steady: null })}>As it was shot</Button>{/if}
						</div>
						{#if steadying}
							{@const overall = steadyProgress?.kind === 'progress' ? steadyProgress.overall : 0}
							<div class="mt-3 h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-label="Steadying" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(overall * 100)}>
								<div class="h-full bg-pick" style="width: {overall * 100}%"></div>
							</div>
							<p class="mt-1 text-xs text-muted tabular-nums">{steadyProgress?.kind === 'progress' ? (STEADY_STAGES[steadyProgress.stage] ?? steadyProgress.stage) : 'Queued'} · {Math.round(overall * 100)} %</p>
						{:else if steadyProgress?.kind === 'failed'}
							<p class="mt-2 text-sm text-danger" role="alert">{steadyProgress.message}</p>
						{/if}
					</section>
				{/if}

				<section class="mt-5">
					<h2 class="text-sm font-medium">Sound</h2>
					{#if clip.hasAudio}
						<div class="mt-2 flex items-end gap-2">
							<div class="min-w-0 flex-1">
								<Slider id="clip-level" label="Level" value={edit.volumeDb} min={VOLUME_DB.min} max={VOLUME_DB.max} step={0.5} defaultValue={0} bipolar disabled={edit.muted} format={level} onchange={(v) => change({ volumeDb: v })} />
							</div>
							<Chip pressed={edit.muted} onclick={() => change({ muted: !edit.muted })}>Mute</Chip>
						</div>
					{:else}
						<p class="mt-1 text-sm text-fg-2">This clip has no sound.</p>
					{/if}
				</section>

				<section class="mt-5">
					<h2 class="text-sm font-medium">Grade</h2>
					<p class="max-w-prose mt-1 text-sm text-fg-2">
						{#if graded}Every frame gets this grade, as an exported photo gets its edit. Grade this frame opens the frame under the playhead at this grade; a timeline keeps its own.
						{:else}As it came: no grade yet.{/if}
					</p>
					<div class="mt-2 flex flex-wrap items-center gap-2">
						<Button disabled={opening} onclick={gradeInEditor}>{opening ? 'Opening the frame…' : 'Grade this frame'}</Button>
					</div>
					<div class="mt-2 flex flex-wrap items-center gap-2">
						<Button disabled={!look} title={look ? `The look copied from ${look.from}` : 'Copy a look in the photo editor first'} onclick={pasteLook}>{look ? `Paste look from ${look.from}` : 'Paste look'}</Button>
						{#if presetList.length}
							<select class="min-h-control rounded-control border border-line bg-raised px-2 text-sm text-fg" aria-label="Apply a preset" value={presetId} onchange={(e) => applyPreset(e.currentTarget.value)}>
								<option value="">Apply a preset…</option>
								{#each presetList as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
							</select>
						{/if}
						<Button variant="quiet" disabled={!edit.grade && !edit.still} onclick={() => { grade = null; presetId = ''; change({ grade: null, gradeFrom: null, still: null }); }}>As it came</Button>
					</div>
				</section>

				<section class="mt-6 rounded-card bg-panel p-4">
					<h2 class="text-base">Render</h2>
					<p class="max-w-prose mt-1 text-sm text-fg-2">An HDR movie (HLG, {codec === 'hevc' ? 'HEVC' : 'AV1'} 10-bit{clip.hasAudio && !edit.muted ? ', with its sound' : ''}), {sizeOf(clip, shown)}, {colourLabel(clip.colour)} footage in. <Info term="hlg" label="HDR (HLG)" /></p>
					<CodecChoice bind:value={codec} />
					<Button class="mt-3" variant="primary" disabled={rendering} onclick={render}>{rendering ? 'Rendering…' : 'Render'}</Button>
					{#if progress?.kind === 'progress' || (job && !progress)}
						{@const overall = progress?.kind === 'progress' ? progress.overall : 0}
						<div class="mt-3 h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(overall * 100)}>
							<div class="h-full bg-pick" style="width: {overall * 100}%"></div>
						</div>
						<p class="mt-1 text-xs text-muted tabular-nums">{progress?.kind === 'progress' ? (STAGES[progress.stage] ?? progress.stage) : 'Queued'} · {Math.round(overall * 100)} %</p>
					{:else if progress?.kind === 'failed'}
						<p class="mt-3 text-sm text-danger" role="alert">{progress.message}</p>
					{:else if progress?.kind === 'done'}
						<!-- svelte-ignore a11y_media_has_caption -->
						<video class="mt-3 w-full rounded-photo bg-raised" src={progress.download} controls playsinline preload="metadata"></video>
						<div class="mt-2 flex items-center gap-2">
							<a href="{progress.download}?download=1" class="inline-flex min-h-control items-center rounded-control border border-line bg-raised px-3 text-sm text-fg">Download</a>
							<span class="text-xs text-muted tabular-nums">{progress.file} · {(progress.bytes / 1e6).toFixed(1)} MB</span>
						</div>
					{/if}
				</section>
			</div>
		</div>
	{/if}
</main>
