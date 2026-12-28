<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A timeline (module `video-editor`, docs/VIDEO.md, "The pages"): the phone's page (`VideoEditor.swift`, the owner's
layout of 2026-12-16) in the web's kit, never scrolling. From the top: the bar (back, the name, the timeline's settings
and its ⋯ menu: Rename, Exports, Delete); the picture in the timeline's own shape, as large as the rest leaves it (a
tap plays or pauses); undo, redo, the time, Play, History and Export; one line on where the timeline stands; the tools
(+, Edit clip; Transform, cut at the playhead, separate the sound, remove); while something is chosen, its speed and
fades, or the Transform row; what waits to go on the timeline; and the timeline. On a phone on its side or a tablet,
the picture sits left with the rows beside it; on a desktop the rows go under it; the timeline runs the full width at
the bottom, taller on a big screen. Beside the timeline, on the side away from the hand that holds the controls
(Settings, Handedness), the level meter of the timeline's sound; between the meter and the tracks, while a piece with
sound is chosen, its own Level, upright. The page's state and what it does with the tracks' and the picture's reports
are `cut/editor.svelte.ts`; the tracks are `cut/Tracks.svelte`, the picture `cut/Viewer.svelte`. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { page } from '$app/state';
	import Button from '$lib/ui/kit/Button.svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import ClipBrowser from '$lib/modules/video/ClipBrowser.svelte';
	import { library as loadLibrary, takes as loadTakes, type Library } from '$lib/modules/video/video';
	import { ownPreview } from '$lib/modules/video/copies';
	import Tracks from '$lib/modules/video/cut/Tracks.svelte';
	import Viewer from '$lib/modules/video/cut/Viewer.svelte';
	import TransformRow from '$lib/modules/video/cut/TransformRow.svelte';
	import CutIcon, { type CutIconName } from '$lib/modules/video/cut/CutIcon.svelte';
	import Menu from '$lib/modules/video/cut/Menu.svelte';
	import TimingRow from '$lib/modules/video/cut/TimingRow.svelte';
	import LevelMeter from '$lib/modules/video/cut/LevelMeter.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { LEVEL_DB, LEVEL_STEP, OFF, levelFigure, levelWords } from '$lib/modules/video/cut/gain';
	import type { Player } from '$lib/modules/video/cut/player.svelte';
	import { settings } from '$lib/settings';
	import WaitingArea from '$lib/modules/video/cut/WaitingArea.svelte';
	import TitleEditor from '$lib/modules/video/cut/TitleEditor.svelte';
	import TimelineSettings from '$lib/modules/video/cut/TimelineSettings.svelte';
	import HistorySheet from '$lib/modules/video/cut/HistorySheet.svelte';
	import ExportsSheet from '$lib/modules/video/cut/ExportsSheet.svelte';
	import TakesSheet from '$lib/modules/video/cut/TakesSheet.svelte';
	import { Editor } from '$lib/modules/video/cut/editor.svelte';
	import { recordActions } from '$lib/debuglog';
	import { ClipStore } from '$lib/modules/video/cut/clipstore';
	import type { Use } from '$lib/modules/video/cut/clipplan';
	import { layers, sounds } from '$lib/modules/video/cut/compose';
	import { previewUrl } from '$lib/modules/video/media';
	import { time } from '$lib/modules/video/cut/model';
	import * as tl from '$lib/modules/video/timeline';

	/** The controls are for the left hand (Settings, Handedness): the level meter goes on the other side, the right. */
	let leftHanded = $state(false);
	settings().then((s) => (leftHanded = s.handedness === 'left'));
	/** The viewer's player, which the level meter reads. */
	let player = $state<Player | null>(null);

	/** Files dragged in from outside the page (not a waiting piece, which is the page's own). */
	const carriesFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
	function dragover(e: DragEvent) {
		if (!filesOffered || !carriesFiles(e)) return;
		e.preventDefault();
		dropping = true;
	}
	function drop(e: DragEvent) {
		if (!filesOffered || !carriesFiles(e)) return;
		e.preventDefault();
		dropping = false;
		editor.importFiles([...(e.dataTransfer?.files ?? [])]);
	}

	// svelte-ignore state_referenced_locally
	// What the page does is recorded where the diagnostic log is on (`$lib/debuglog`): each of the editor's actions.
	const editor = recordActions(new Editor(page.params.id ?? ''), 'action', ['played', 'isPicture', 'clashed', 'know', 'knowAll', 'heard', 'live', 'change', 'flush', 'destroy', 'restyle', 'loadVersions', 'loadExports', 'seedUndo', 'keepLevel'], ['scrub', 'step', 'trim', 'move', 'transform', 'opacity', 'setLevel']);
	const t = $derived(editor.timeline);

	/** The sheet open over the page, and the title being edited. */
	let sheet = $state<'settings' | 'history' | 'exports' | 'rename' | 'delete' | 'server' | 'takes' | null>(null);
	let titleIndex = $state<number | null>(null);
	let newName = $state('');
	/** The server's clips, for Import from your server; whether it has the phone's takes. */
	let library = $state<Library | null>(null);
	let takesOffered = $state(false);
	/** Whether this server takes films and pictures from this computer (Import from Files, or a file dropped here). */
	let filesOffered = $state(false);
	let picker = $state<HTMLInputElement | null>(null);
	/** A file is being dragged over the page from outside it. */
	let dropping = $state(false);

	onMount(() => {
		editor.load();
		loadTakes()
			.then((t) => (takesOffered = t !== null))
			.catch(() => (takesOffered = false));
		tl.importsOffered().then((on) => (filesOffered = on));
	});
	onDestroy(() => editor.destroy());

	// ---------- the clips' previews, kept on this device (`cut/clipstore.ts`)
	/** How much of each clip's preview is here, 0 to 1, and the address of each one whole and about to play. */
	let stored = $state<Record<string, number>>({});
	let films = $state<Record<string, string>>({});
	// (`?clips=server` in the page's address leaves the store out: every film played from the server, as before it.)
	const store = page.url.searchParams.get('clips') === 'server' ? null : new ClipStore({
		url: (key) => previewUrl(key, ownPreview(editor.previews[key])),
		estimate: () => navigator.storage?.estimate?.() ?? Promise.resolve({}),
		onchange: (key, part, film) => {
			if (stored[key] !== part) stored[key] = part;
			if (film === undefined) delete films[key];
			else if (films[key] !== film) films[key] = film;
		}
	});
	onDestroy(() => store?.close());
	/** The clips on the page to be played, as the viewer says. */
	let laid = $state<string[]>([]);
	/** Every clip the timeline plays whose preview is ready, where it lies. */
	const uses = $derived.by<Use[]>(() => {
		if (!t) return [];
		const all = layers(t);
		const of = (u: { key: string; start: number; end: number; inS: number; outS: number }): Use => ({ key: u.key, start: u.start, end: u.end, inS: u.inS, outS: u.outS, length: editor.clips[u.key]?.duration });
		return [...all.filter((l) => l.kind === 'video'), ...sounds(t, all).filter((s) => s.of === null)].filter((u) => editor.previews[u.key]?.state === 'ready').map(of);
	});
	// The playhead's own second is enough to order by: the store isn't asked at every frame played.
	const around = $derived(Math.floor(editor.at));
	$effect(() => store?.want(uses, around, laid));

	async function openServer() {
		sheet = 'server';
		try {
			library ??= await loadLibrary();
		} catch (e) {
			editor.error = e instanceof Error ? e.message : String(e);
		}
	}

	// ---------- the picture: as large as its area allows, in the timeline's own shape
	let areaWidth = $state(0);
	let areaHeight = $state(0);
	const aspect = $derived(t ? t.width / Math.max(t.height, 1) : 16 / 9);
	const pictureWidth = $derived(Math.max(0, Math.min(areaWidth, areaHeight * aspect)));

	// ---------- full screen (the owner, 2026-12-23: "a way to watch full screen and have play controls in that mode")
	// The picture's area covers the screen, and the browser's own full screen is asked for where it has one (a computer,
	// an iPad, Android). An iPhone has none for a page: there the area alone covers it, the Home Screen web app's
	// whole screen. Its controls show while paused, and hide two and a half seconds after the last touch while playing.
	let stage = $state<HTMLElement | null>(null);
	let full = $state(false);
	let chrome = $state(true);
	let hideAfter: ReturnType<typeof setTimeout> | undefined;
	let lastMove = { x: NaN, y: NaN };

	/** A pointer that moved wakes the controls; one that didn't (a browser repeats a move where the page changes under a
	 *  resting pointer, as the time does each frame) doesn't, or they would never hide under a still mouse. */
	function moved(e: PointerEvent) {
		if (!full || (Math.abs(e.clientX - lastMove.x) < 2 && Math.abs(e.clientY - lastMove.y) < 2)) return;
		lastMove = { x: e.clientX, y: e.clientY };
		wake();
	}

	function wake() {
		chrome = true;
		clearTimeout(hideAfter);
		hideAfter = setTimeout(() => {
			if (editor.playing) chrome = false;
		}, 2500);
	}

	async function enterFull() {
		full = true;
		wake();
		try {
			await stage?.requestFullscreen?.({ navigationUI: 'hide' });
		} catch {
			// Refused or not offered: the area covers the page as it is.
		}
	}

	function leaveFull() {
		full = false;
		chrome = true;
		clearTimeout(hideAfter);
		if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
	}

	$effect(() => {
		// Paused: the controls stay. Playing: they go after a moment, unless touched.
		if (!editor.playing) {
			chrome = true;
			clearTimeout(hideAfter);
		} else if (full) wake();
	});

	$effect(() => {
		// The browser's full screen left by its own means (Escape, a gesture): this page leaves it too.
		const left = () => {
			if (!document.fullscreenElement && full) leaveFull();
		};
		document.addEventListener('fullscreenchange', left);
		return () => document.removeEventListener('fullscreenchange', left);
	});

	// ---------- the keyboard (a desktop's): the phone's gestures, mapped
	function keys(e: KeyboardEvent) {
		if (e.defaultPrevented || sheet || titleIndex !== null || !t) return;
		const target = e.target as HTMLElement | null;
		// Full screen's keys first: Escape leaves it whatever has the focus (its playhead's slider, say), and F works
		// anywhere but where words are typed.
		const typing = !!target?.closest('textarea, select, [contenteditable], input:not([type="range"]):not([type="checkbox"]):not([type="radio"])');
		if (full && e.key === 'Escape') {
			e.preventDefault();
			leaveFull();
			return;
		}
		if (!typing && !e.metaKey && !e.ctrlKey && !e.altKey && (e.key === 'f' || e.key === 'F')) {
			e.preventDefault();
			if (full) leaveFull();
			else void enterFull();
			return;
		}
		if (target?.closest('input, textarea, select, [contenteditable], [role="menu"], [role="slider"], [role="dialog"]')) return;
		const mod = e.metaKey || e.ctrlKey;
		if (mod && e.key.toLowerCase() === 'z') {
			e.preventDefault();
			if (e.shiftKey) editor.redo();
			else editor.undo();
			return;
		}
		if (mod || e.altKey) return;
		if (e.key === ' ') {
			e.preventDefault();
			editor.toggle();
		} else if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
			e.preventDefault();
			const by = e.key === 'ArrowLeft' ? -1 : 1;
			if (e.shiftKey) editor.scrub(editor.at + by);
			else editor.step(by);
		} else if (e.key === 'Delete' || e.key === 'Backspace') {
			if (!editor.selection && !editor.chosen.length) return;
			e.preventDefault();
			editor.removeSelected();
		} else if (e.key === 'Escape') editor.letGo();
	}

	// ---------- the tools
	const removeLabel = $derived(
		editor.chosen.length ? `Remove the ${editor.chosen.length} chosen` : editor.selection?.kind === 'sound' ? 'Remove the sound' : editor.selection?.kind === 'overlay' ? 'Remove the overlay' : editor.selection ? 'Remove the clip' : 'Remove'
	);
	const canEdit = $derived(editor.selectedKey !== null || editor.selectedTitle !== null);
	/** The Level's name, said whole (its column shows "Level"), and what it does, for a pointer resting on it. */
	const level = $derived.by(() => {
		const n = editor.levelSels.length;
		const file = editor.fileLevel;
		return {
			name: `${n > 1 ? `Level · ${n} pieces` : 'Level'}${file ? ` · ${file}` : ''}`,
			about: n > 1 ? `The first chosen piece’s level; the other ${n - 1} move by as much from their own` : `This piece’s own level, on top of its clip’s${file ? ` (${file})` : ''}; Off mutes it. Double-tap for 0 dB`
		};
	});

	/** The status line: one thing, the most pressing. */
	const status = $derived.by((): { text: string; tone: 'danger' | 'warning' | 'quiet'; open?: () => void } | null => {
		if (editor.error) return { text: editor.error, tone: 'danger', open: () => (editor.error = '') };
		if (editor.importing.length) {
			const i = editor.importing[0];
			return { text: `Importing ${i.name}, ${Math.round(i.share * 100)} %${editor.importing.length > 1 ? ` (${editor.importing.length - 1} more after it)` : ''}`, tone: 'quiet' };
		}
		if (editor.exportLine) return { text: editor.exportLine, tone: editor.progress?.kind === 'failed' ? 'warning' : 'quiet', open: () => (sheet = 'exports') };
		if (editor.notice?.kind === 'conflict') return { text: 'Changed on another device too: choose what to keep', tone: 'warning', open: () => (sheet = 'history') };
		if (editor.notice) return { text: editor.notice.text, tone: 'quiet', open: () => ((editor.notice = null), (sheet = 'history')) };
		if (editor.progress?.kind === 'done') return { text: `Exported: ${editor.progress.file}`, tone: 'quiet', open: () => (sheet = 'exports') };
		if (editor.saving) return { text: 'Saving…', tone: 'quiet' };
		return t ? { text: editor.summary, tone: 'quiet' } : null;
	});
</script>

{#snippet tool(icon: CutIconName, label: string, onclick: () => void, disabled: boolean, pressed = false, danger = false)}
	<button
		type="button"
		aria-label={label}
		title={label}
		aria-pressed={pressed || undefined}
		{disabled}
		class="inline-flex min-h-control min-w-control shrink-0 items-center justify-center rounded-control active:scale-[0.97] disabled:opacity-40 {pressed ? 'border border-pick bg-pick-ground text-fg' : 'border border-line bg-raised'} {danger ? 'text-danger' : 'text-fg'}"
		{onclick}><CutIcon name={icon} /></button
	>
{/snippet}

<svelte:head><title>{t?.name ?? 'Timeline'} · Tonalité</title></svelte:head>

<!-- A film or a picture from this computer: Import from Files' picker, or one dropped anywhere on the page. -->
<input
	bind:this={picker}
	type="file"
	multiple
	class="hidden"
	accept="video/*,image/*,.mov,.mp4,.m4v,.mts,.m2ts,.mkv,.heic,.heif,.dng,.cr2,.cr3,.nef,.arw,.raf,.orf,.rw2"
	onchange={(e) => {
		editor.importFiles([...(e.currentTarget.files ?? [])]);
		e.currentTarget.value = '';
	}}
/>
<svelte:window onkeydown={keys} ondragover={dragover} ondragleave={(e) => !e.relatedTarget && (dropping = false)} ondrop={drop} />
{#if dropping}
	<div class="pointer-events-none fixed inset-2 z-40 grid place-items-center rounded-card border-2 border-dashed border-pick bg-ground/70 text-sm text-fg" aria-hidden="true">Drop to import it: it will wait above the timeline</div>
{/if}

<main class="flex h-dvh flex-col overflow-hidden bg-ground text-fg">
	<!-- The bar: back, the name, the settings and the timeline's menu. -->
	<header class="flex min-h-12 shrink-0 items-center gap-1 px-2 pt-[env(safe-area-inset-top)]">
		<a href="/videos" class="inline-flex min-h-control min-w-control items-center gap-1 rounded-control px-1.5 text-sm text-fg hover:bg-raised" aria-label="Back to Videos"><CutIcon name="chevron-back" /><span class="max-sm:hidden">Videos</span></a>
		<h1 class="min-w-0 flex-1 truncate text-center text-base font-medium">{t?.name ?? ''}</h1>
		<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control text-fg hover:bg-raised disabled:opacity-40" aria-label="Timeline settings" title="Timeline settings" disabled={!t} onclick={() => (sheet = 'settings')}><CutIcon name="gear" /></button>
		<Menu
			label="Timeline"
			tone="quiet"
			square
			disabled={!t}
			entries={[
				{ label: 'Rename', onclick: () => ((newName = t?.name ?? ''), (sheet = 'rename')) },
				{ label: 'Exports', onclick: () => (sheet = 'exports') },
				{ label: 'Delete this timeline', danger: true, icon: 'bin', onclick: () => (sheet = 'delete') }
			]}><CutIcon name="ellipsis" /></Menu
		>
	</header>

	{#if t}
		<!-- The rows' width on a desktop: the picture's, or 40rem where it is narrower. The picture's row grows up to the
		     picture's own height at its width (`--picture`) before the timeline's takes any more than its minimum
		     (`--tracks`): a grid grows its bounded rows to their limits first and gives what is left to the `1fr` one,
		     so the picture is always as large as the page allows (the owner, 2026-12-23), and where the width holds it
		     back (an upright phone), the timeline gets the rest. -->
		<div
			class="grid min-h-0 flex-1 grid-cols-1 grid-rows-[minmax(0,var(--picture))_auto_auto_minmax(var(--tracks),1fr)] gap-x-4 gap-y-2 px-4 pb-[max(0.5rem,env(safe-area-inset-bottom))] [--tracks:10rem] [grid-template-areas:'viewer'_'transport'_'controls'_'tracks'] landscape:max-lg:grid-cols-[minmax(0,1fr)_minmax(17rem,22rem)] landscape:max-lg:grid-rows-[minmax(0,var(--picture))_auto_minmax(var(--tracks),1fr)] landscape:max-lg:[--tracks:9rem] landscape:max-lg:[grid-template-areas:'viewer_controls'_'transport_controls'_'tracks_tracks'] lg:[--tracks:13rem]"
			style="--rows: max({Math.round(pictureWidth)}px, 40rem); --picture: {Math.ceil(areaWidth / aspect)}px"
		>
			<!-- The picture, in the timeline's own shape, as large as its area leaves it; in full screen, the whole screen,
			     with its controls over it. -->
			<div class="min-h-0 min-w-0 [grid-area:viewer]">
				<div
					bind:this={stage}
					role="group"
					aria-label="The timeline's picture"
					class="grid place-items-center {full ? 'fixed inset-0 z-50 bg-black pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)]' : 'relative size-full'}"
					bind:clientWidth={areaWidth}
					bind:clientHeight={areaHeight}
					onpointermove={moved}
					onpointerdown={() => full && wake()}
					data-testid="video.stage"
					data-full={full ? 'true' : undefined}
				>
					<div class="relative" style="width: {pictureWidth}px; height: {pictureWidth / aspect}px">
						<Viewer
								timeline={t}
								at={editor.at}
								playing={editor.playing}
								clips={editor.clips}
								edits={editor.edits}
								previews={editor.previews}
								selection={editor.selection}
								transforming={editor.transformed}
								edge={editor.edge}
								ontime={(s) => editor.played(s)}
								onended={() => editor.ended()}
								onplayer={(p) => (player = p)}
								ontoggle={() => editor.toggle()}
								ontransform={(s, tr, done) => editor.transform(s, tr, done)}
								{films}
								onlaid={(keys, streaming) => {
									laid = keys;
									store?.hold(streaming);
								}}
								onown={(key, always) => {
									// What the device holds of it is the encode this browser can't show: let go.
									for (const k of editor.ownPreview(key, always)) {
										delete films[k];
										store?.renew(k);
									}
								}}
							/>
					</div>
					{#if full}
						<!-- Full screen's controls: Play or Pause, where the playhead is, and back. -->
						<div
							class="absolute inset-x-0 bottom-0 flex items-center gap-3 bg-gradient-to-t from-black/80 to-transparent px-4 pt-10 pb-[max(1rem,env(safe-area-inset-bottom))] text-white transition-opacity duration-300 {chrome ? 'opacity-100' : 'pointer-events-none opacity-0'}"
							data-testid="video.full-controls"
						>
							<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control bg-white/15 active:scale-[0.97]" aria-label={editor.playing ? 'Pause' : 'Play'} onclick={() => (editor.toggle(), wake())}><CutIcon name={editor.playing ? 'pause' : 'play'} /></button>
							<span class="shrink-0 text-xs whitespace-nowrap tabular-nums">{time(editor.at)} / {time(editor.total)}</span>
							<input
								type="range"
								class="min-w-0 flex-1 accent-white"
								aria-label="Playhead"
								min="0"
								max={editor.total}
								step="0.01"
								value={editor.at}
								oninput={(e) => (editor.scrub(+e.currentTarget.value), wake())}
							/>
							<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control bg-white/15 active:scale-[0.97]" aria-label="Leave full screen" title="Leave full screen (F or Escape)" onclick={leaveFull}><CutIcon name="fullscreen-exit" /></button>
						</div>
					{/if}
				</div>
			</div>

			<!-- Undo, redo, the time, Play, History and Export (the phone's transport). -->
			<div class="flex min-w-0 items-center gap-2 [grid-area:transport] lg:mx-auto lg:w-full lg:max-w-(--rows)">
				<IconButton icon="undo" label="Undo" tone="quiet" disabled={!editor.canUndo} onclick={() => editor.undo()} />
				<IconButton icon="redo" label="Redo" tone="quiet" disabled={!editor.canRedo} onclick={() => editor.redo()} />
				<span class="shrink-0 text-xs whitespace-nowrap text-fg-2 tabular-nums" role="timer" aria-label="Playhead at {time(editor.at)} of {time(editor.total)}">{time(editor.at)} / {time(editor.total)}</span>
				<span class="min-w-0 flex-1"></span>
				<button
					type="button"
					class="grid min-h-control min-w-control place-items-center rounded-control border border-line bg-raised text-fg active:scale-[0.97] disabled:opacity-40"
					aria-label={editor.playing ? 'Pause' : 'Play'}
					title={editor.playing ? 'Pause (space)' : 'Play (space)'}
					disabled={editor.total <= 0}
					onclick={() => editor.toggle()}><CutIcon name={editor.playing ? 'pause' : 'play'} /></button
				>
				<button
					type="button"
					class="grid min-h-control min-w-control place-items-center rounded-control text-fg hover:bg-raised active:scale-[0.97] disabled:opacity-40"
					aria-label="Full screen"
					title="Full screen (F)"
					disabled={editor.total <= 0}
					onclick={enterFull}><CutIcon name="fullscreen" /></button
				>
				<span class="min-w-0 flex-1"></span>
				<IconButton icon="history" label="History" onclick={() => (sheet = 'history')} />
				{#if editor.exporting}
					<button type="button" class="grid min-h-control w-[54px] place-items-center" aria-label="Exporting, {Math.round(editor.exportShare * 100)} percent" onclick={() => (sheet = 'exports')}>
						<span class="block h-1.5 w-full overflow-hidden rounded-full bg-raised" role="progressbar" aria-label="Exporting" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(editor.exportShare * 100)}>
							<span class="block h-full bg-pick" style="width: {editor.exportShare * 100}%"></span>
						</span>
					</button>
					<!-- Stops it at once: the server frees its GPU and throws the half-made film away. -->
					<IconButton icon="close" label="Cancel the export" title="Cancel the export" onclick={() => editor.cancelExport()} />
				{:else}
					<Button disabled={editor.total <= 0 || !t.items.length} onclick={() => editor.exportFilm()}>Export</Button>
				{/if}
			</div>

			<div class="flex min-h-0 min-w-0 flex-col gap-2 [grid-area:controls] landscape:max-lg:justify-center-safe landscape:max-lg:overflow-y-auto lg:mx-auto lg:w-full lg:max-w-(--rows)">
				<!-- Where the timeline stands, in one line. -->
				{#if status}
					{#if status.open}
						<button type="button" class="truncate text-left text-xs {status.tone === 'danger' ? 'text-danger' : status.tone === 'warning' ? 'text-warning' : 'text-fg-2'}" role={status.tone === 'danger' ? 'alert' : 'status'} onclick={status.open}>{status.text}</button>
					{:else}
						<p class="truncate text-xs text-fg-2 tabular-nums" role="status">{status.text}</p>
					{/if}
				{/if}

				<!-- The tools: +, Edit clip; then, for what is chosen, Grade, Transform, cut, separate the sound, remove. -->
				<div class="flex items-center gap-2">
					<Menu
						label="Import"
						tone="primary"
						square
						testid="video.import"
						entries={[
							{ label: 'Text', icon: 'text', hint: 'A title, to drag onto the timeline; its style is chosen with Edit clip', onclick: () => editor.waitTitle() },
							{ label: 'Import from your server', icon: 'server', onclick: openServer },
							...(filesOffered ? [{ label: 'Import from Files', icon: 'folder' as const, hint: 'A film or a picture from this computer; dropping one on the page does the same', onclick: () => picker?.click() }] : []),
							...(takesOffered ? [{ label: 'Import from takes', icon: 'takes' as const, onclick: () => (sheet = 'takes') }] : [])
						]}><CutIcon name="plus" /></Menu
					>
					<button
						type="button"
						class="inline-flex min-h-control shrink-0 items-center gap-1.5 rounded-control border border-line bg-raised px-2.5 text-sm text-fg active:scale-[0.97] disabled:opacity-40"
						title={editor.selectedTitle !== null ? 'Its words, style, size and colour' : 'Its sound and angle, wherever it is used, and its grade in the library'}
						disabled={!canEdit}
						onclick={() => editor.editClip((k) => (titleIndex = k))}><CutIcon name="film-edit" />Edit clip</button
					>
					<span class="min-w-0 flex-1"></span>
					<!-- This piece's own grade, kept in the timeline (the owner, 2026-12-26): the frame under the playhead in the
					     photo editor, starting at the piece's grade; the library's grade is Edit clip's. -->
					{@render tool('grade', 'Grade the clip on the frame under the playhead', () => editor.gradePiece(), !editor.gradable)}
					{@render tool('crop-rotate', editor.transformed ? 'Stop transforming the clip' : 'Transform the clip', () => editor.toggleTransform(), !editor.selection || editor.selection.kind === 'sound', !!editor.transformed)}
					{@render tool('scissors', 'Cut the clip at the playhead', () => editor.split(), !t.items.length)}
					{@render tool(editor.soundApart ? 'sound-back' : 'sound-apart', editor.soundApart ? 'Bring the clip’s sound back' : 'Separate the clip’s sound', () => editor.separate(), editor.selection?.kind !== 'item', editor.soundApart)}
					{@render tool('bin', removeLabel, () => editor.removeSelected(), !editor.selection && !editor.chosen.length)}
				</div>

				<!-- While something is chosen: its speed and fades, or the Transform row while that tool is on. -->
				{#if editor.transformed}
					<TransformRow timeline={t} selection={editor.transformed} ontransform={(s, tr, done) => editor.transform(s, tr, done)} onopacity={(s, v, done) => editor.opacity(s, v, done)} oncrop={(on) => (editor.cropping = on)} cropping={editor.cropping} />
				{:else if editor.timing}
					<TimingRow timing={editor.timing} onspeed={(v) => editor.setSpeed(v)} onfades={(f) => editor.setFades(f)} />
				{/if}
				{#if editor.waiting.length}<WaitingArea {editor} />{/if}
			</div>

			<!-- The timeline, the full width at the bottom, its level meter beside it on the side away from the controls'
			     hand (left for a right hand; the owner, 2026-12-23: "the audio meter left of the timeline"); between the
			     meter and the tracks, the chosen piece's own level, upright (the owner, 2026-12-28: "place the volume slider
			     next to the audio meter"): on top of its clip's (several chosen: moved together, `gain.ts`), heard as it
			     moves. Its place is kept while nothing with sound is chosen, so the tracks never move as it comes and goes.
			     Its name says what its column can't: how many pieces move, and the clip's own level ("File −6 dB"). -->
			<div class="flex min-h-0 min-w-0 gap-2 [grid-area:tracks] {leftHanded ? 'flex-row-reverse' : ''}">
				<div class="flex min-h-0 shrink-0 gap-1 py-1 {leftHanded ? 'flex-row-reverse' : ''}" data-meter-side={leftHanded ? 'right' : 'left'}>
					<LevelMeter {player} playing={editor.playing} />
					<div class="flex min-h-0 w-control shrink-0" data-level-slot title={editor.level === null ? undefined : level.about}>
						{#if editor.level !== null}
							<Slider id="timeline-level" orientation="vertical" caption="Level" label={level.name} value={editor.level} min={OFF} max={LEVEL_DB.max} step={LEVEL_STEP} defaultValue={0} bipolar format={levelWords} figure={levelFigure} onchange={(v) => editor.setLevel(v, false)} oncommit={() => editor.keepLevel()} />
						{/if}
					</div>
				</div>
				<div class="min-h-0 min-w-0 flex-1">
				<Tracks
					timeline={t}
					at={editor.at}
					playing={editor.playing}
					selection={editor.selection}
					chosen={editor.chosen}
					clips={editor.trackClips}
					{stored}
					thumb={editor.thumb}
					carrying={editor.carrying}
					onscrub={(s) => editor.scrub(s)}
					onselect={(s, add) => editor.select(s, add)}
					onchoose={(all) => editor.choose(all)}
					ontrim={(s, edge, v, done) => editor.trim(s, edge, v, done)}
					onedge={(s) => (editor.edge = s)}
					onmove={(s, to, done) => editor.move(s, to, done)}
					ondrop={(piece, to) => editor.drop(piece, to)}
					onremove={() => editor.removeSelected()}
					onescape={() => editor.letGo()}
					ontoggle={() => editor.toggle()}
				/>
				</div>
			</div>
		</div>
	{:else}
		<p class="px-4 pt-4 text-sm {editor.error ? 'text-danger' : 'text-fg-2'}" role={editor.error ? 'alert' : undefined}>{editor.error || 'Opening the timeline…'}</p>
	{/if}
</main>

{#if t && sheet === 'settings'}<TimelineSettings {editor} onclose={() => (sheet = null)} />{/if}
{#if sheet === 'history'}
	<HistorySheet
		{editor}
		onclose={() => {
			sheet = null;
			// Seen: the clash's other side is in History.
			if (editor.notice?.kind === 'conflict') editor.notice = null;
		}}
	/>
{/if}
{#if sheet === 'exports'}<ExportsSheet {editor} onclose={() => (sheet = null)} />{/if}
{#if sheet === 'takes'}<TakesSheet {editor} onclose={() => (sheet = null)} />{/if}
{#if titleIndex !== null}<TitleEditor {editor} index={titleIndex} onclose={() => (titleIndex = null)} />{/if}

{#if sheet === 'server'}
	<Sheet title="Import from your server" wide onclose={() => (sheet = null)}>
		{#if !library}
			<p class="text-sm text-fg-2">Opening the library…</p>
		{:else}
			<ClipBrowser
				{library}
				place="timeline-{editor.id}"
				onpick={(c) => {
					editor.waitClip(c);
					sheet = null;
				}}
			/>
		{/if}
	</Sheet>
{/if}

{#if sheet === 'rename'}
	<Sheet title="Name of the timeline" onclose={() => (sheet = null)}>
		<form
			class="grid gap-3"
			onsubmit={(e) => {
				e.preventDefault();
				editor.rename(newName);
				sheet = null;
			}}
		>
			<input class="min-h-control w-full rounded-control border border-line bg-raised px-3 text-base text-fg" aria-label="Name" bind:value={newName} {@attach (el) => (el.focus(), el.select())} />
			<div class="flex justify-end gap-2">
				<Button onclick={() => (sheet = null)}>Cancel</Button>
				<Button type="submit" variant="primary">Rename</Button>
			</div>
		</form>
	</Sheet>
{/if}

{#if sheet === 'delete' && t}
	<Sheet title="Delete “{t.name}”?" onclose={() => (sheet = null)}>
		<p class="text-sm text-fg-2">Its clips and exports stay.</p>
		<div class="mt-4 flex justify-end gap-2">
			<Button onclick={() => (sheet = null)}>Cancel</Button>
			<button type="button" class="inline-flex min-h-control items-center gap-1.5 rounded-control bg-danger px-3 text-sm text-ground" onclick={() => editor.deleteTimeline()}><CutIcon name="bin" />Delete the timeline</button>
		</div>
	</Sheet>
{/if}
