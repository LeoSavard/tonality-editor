<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline's picture (module `video-editor`; docs/VIDEO.md, "The pages"), the phone's viewer in the web's kit: in
the timeline's own shape, as large as its place leaves it, with no controls of its own; a tap plays or pauses. It
shows the whole timeline as the export composes it (`compose.ts`): the lanes under the storyline, the storyline, the
lanes over it and the titles, each at its time, speed, fades, opacity and place in the frame, fitted or filling as
the timeline says; and plays it with its sound (`player.svelte.ts`), from the clips' previews. Paused, each clip
shows its frame through its edit (its grade), a moment after the playhead rests; while it moves and plays, the
preview's own frames: graded where the piece is (by its own grade, a storyline clip's or a lane video's, else its
clip's: its graded preview, `graded.svelte.ts`, the server's grade of every frame as its render makes it: the owner,
2026-12-21, docs/PEER.md P-34), else as they came, while its graded preview is
being made or where it can't be had. With the Transform tool on, the chosen clip's outline lies over it
(`TransformOverlay.svelte`). -->
<script lang="ts">
	import { onDestroy, untrack } from 'svelte';
	import type { EditParams } from '$lib/types';
	import { otherCopy, ownPreview } from '../copies';
	import { playTurns, turnsOf, type Clip, type ClipEdit, type Proxy } from '../video';
	import { fps as rateOf, type Timeline, type Transform } from '../storyline';
	import { loadTitleFont, TITLE_FONT } from '../title-font';
	import { frameUrl, gradeOf, pictureUrl, previewUrl } from '../media';
	import { GradedPreviews } from './graded.svelte';
	import { clipTime, covering, covers, frameTime, layers, near, sounds, titleLook, totalSeconds, veils, type Layer, type Sel } from './compose';
	import { boxCss, fillsFrame, kept, whole, type Size, type Whole } from './transform';
	import { AHEAD, Player, type Track } from './player.svelte';
	import { heard as heardAt } from './gain';
	import TransformOverlay from './TransformOverlay.svelte';
	import { log, logging, recent, session, watch } from '$lib/debuglog';

	type Props = {
		timeline: Timeline;
		/** The playhead, seconds of the timeline. */
		at: number;
		playing: boolean;
		clips: Record<string, Clip>;
		/** Each clip's own edit and grade (the still's, where the grade is made on one), by key. */
		edits: Record<string, { edit: ClipEdit; grade: EditParams | null }>;
		/** Where each clip's preview stands, by key: a clip plays once its preview is ready. */
		previews: Record<string, Proxy>;
		/** What is chosen on the timeline (the picture doesn't mark it; the Transform tool does). */
		selection?: Sel | null;
		/** The Transform tool on for this one. */
		transforming?: Sel | null;
		/** With the Transform tool: its edges' handles crop. */
		cropping?: boolean;
		/** While trimming: this timeline time shown, paused. */
		edge?: number | null;
		/** While playing, the playhead as the picture plays it. */
		ontime?: (t: number) => void;
		onended?: () => void;
		/** A tap on the picture: play or pause. */
		ontoggle?: () => void;
		ontransform?: (s: Sel, t: Transform, done: boolean) => void;
		/** The player, once made: the dev page measures it. */
		onplayer?: (p: Player) => void;
		/** The clips whose previews are whole on the device, by key: each one's `blob:` address (the page's clip
		 *  store), played in place of the server's. */
		films?: Record<string, string>;
		/** The clips on the page now, to be played, by key; and whether one playing under the playhead comes from the
		 *  server (the store then leaves it the line). */
		onlaid?: (keys: string[], streaming: boolean) => void;
		/** This browser can't show Immich's encode of a clip: the server's own preview is to be asked for. `always`:
		 *  it showed no picture of it and said nothing, as it will of every such encode. */
		onown?: (key: string, always: boolean) => void;
		/** What the picture is called to a screen reader. */
		label?: string;
	};
	// `selection` is taken and not read: the picture doesn't mark what is chosen, the timeline does.
	let { timeline, at, playing, clips, edits, previews, transforming = null, cropping = false, edge = null, ontime, onended, ontoggle, ontransform, onplayer, films = {}, onlaid, onown, label = "The timeline's picture" }: Props = $props();

	// ---------- the frame, as large as its place leaves it
	let box = $state({ width: 0, height: 0 });
	const frame = $derived<Size>({ width: Math.max(timeline.width, 1), height: Math.max(timeline.height, 1) });
	const viewer = $derived.by<Size>(() => {
		const aspect = frame.width / frame.height;
		const width = Math.floor(Math.min(box.width, box.height * aspect));
		return { width, height: width / aspect };
	});
	const fills = $derived(!!timeline.fill);
	const fps = $derived(rateOf(timeline));

	// ---------- what the timeline holds, and the time shown
	const all = $derived(layers(timeline));
	const heard = $derived(sounds(timeline, all));
	const total = $derived(totalSeconds(timeline));
	/** Playing: not while a trim's edge is shown. */
	const going = $derived(playing && edge === null);
	/** Paused, the frame an export shows there. */
	const still = $derived(frameTime(timeline, edge ?? at));

	const player = new Player();
	/** The times lately told to the page, so they aren't taken for the page moving the playhead when they come back. */
	const told: number[] = [];
	player.ontime = (t) => {
		told.push(t);
		if (told.length > 120) told.shift();
		ontime?.(t);
	};
	player.onended = () => onended?.();
	untrack(() => onplayer?.(player));
	// What the films do and the player decides, for the diagnostic log where it is on.
	player.onsay = (kind, what, again) => log(kind, what, again ? `${kind}:${again}` : '');
	// What this browser says it plays, once, for the diagnostic log: a film whose picture it doesn't decode comes with
	// its sound alone, and nothing else says so.
	if (logging() && typeof document !== 'undefined') {
		const probe = document.createElement('video');
		const kinds = { av1: 'video/mp4; codecs="av01.0.05M.10"', h264: 'video/mp4; codecs="avc1.640028"', hevc: 'video/mp4; codecs="hvc1.1.6.L120.90"', aac: 'audio/mp4; codecs="mp4a.40.2"' };
		log('player', `this browser says it plays: ${Object.entries(kinds).map(([name, type]) => `${name} ${probe.canPlayType(type) || 'no'}`).join(', ')}`);
	}
	// Any tap or key on the page lets the browser start sound again (Safari refuses it to a clip the clock starts):
	// films it muted are heard again at once.
	const unhush = () => player.unhush();
	const taps = ['pointerdown', 'pointerup', 'click', 'keydown'];
	for (const tap of taps) window.addEventListener(tap, unhush, true);
	onDestroy(() => {
		for (const tap of taps) window.removeEventListener(tap, unhush, true);
		player.destroy();
	});

	const now = $derived(going ? player.now : still);
	const ready = (key: string) => previews[key]?.state === 'ready';

	// ---------- the clips' graded previews: each video's asked for once its clip's edit grades or steadies it
	const graded = new GradedPreviews();
	onDestroy(() => graded.close());
	$effect(() => {
		for (const l of all) {
			const own = edits[l.key];
			if (l.kind !== 'video' || !own) continue;
			const grade = gradeOf(own, l.grade);
			untrack(() => graded.ensure(l.key, own.edit, grade, !!l.grade));
		}
	});
	/** A video's graded preview, once it is ready. */
	function gradedOf(l: Layer): string | undefined {
		const own = edits[l.key];
		return own ? graded.url(l.key, own.edit, gradeOf(own, l.grade)) : undefined;
	}
	const isGraded = (src: string | undefined) => !!src?.includes('/graded/');

	/** A film that covers the whole frame where it lies: nothing under it is seen while it is opaque. */
	const full = (l: Layer) => {
		const source = sourceOf(l);
		return !!source && fillsFrame(whole(l.transform), source, frame, fills);
	};
	/** The clips the player keeps to the clock: each video layer's preview (heard where its sound is its own; when
	 *  nothing of it is seen, a film over it covering the frame), and each sound apart; each at its clip's level with
	 *  its own added. Each piece is a film of its own, so a piece's level is heard only while that piece plays. */
	const tracks = $derived<Track[]>([
		...all
			.filter((l) => l.kind === 'video' && ready(l.key))
			.map((l) => ({ id: `v:${l.id}`, start: l.start, end: l.end, inS: l.inS, outS: l.outS, speed: l.speed, sound: heard.find((s) => s.of === l.id) ?? null, edit: heardAt(edits[l.key]?.edit, l.level), seen: true, veiled: veils(all, all.indexOf(l), full) })),
		...heard.filter((s) => s.of === null && ready(s.key)).map((s) => ({ id: `a:${s.id}`, start: s.start, end: s.end, inS: s.inS, outS: s.outS, speed: s.speed, sound: s, edit: heardAt(edits[s.key]?.edit, s.level), seen: false }))
	]);
	$effect(() => player.scene(tracks, total, fps));
	/** Where the playhead was when playing began: the clips lying there keep their stills until their films show. */
	let playedFrom = $state(0);
	$effect(() => {
		if (going)
			untrack(() => {
				playedFrom = at;
				player.play(at);
			});
		else untrack(() => player.pause());
	});
	$effect(() => {
		const t = still;
		if (!going) untrack(() => player.show(t));
	});
	// The page moved the playhead while it plays: the clock goes there.
	$effect(() => {
		const t = at;
		untrack(() => {
			if (going && !told.includes(t) && Math.abs(t - player.now) > 0.05) player.show(Math.min(Math.max(t, 0), total));
		});
	});

	/** What is on the page: the layers and sounds over the time shown, and those near it, each loaded before its time. */
	const laid = $derived.by(() => {
		const close = near(all, now, AHEAD, AHEAD);
		// And the next film, however far: on the page when Play is tapped, the tap plays it (`unhush`), and a browser
		// that refuses sound to a film no tap has played lets it be heard at its cut.
		const next = all.filter((l) => l.kind === 'video' && l.start > now).sort((a, b) => a.start - b.start)[0];
		return next && !close.includes(next) ? all.filter((l) => l === next || close.includes(l)) : close;
	});
	/** A film far from its time is on the page with nothing to load yet (it would take the line and the decoder from
	 *  the one playing): its film is named once its time is near, and stays named from then on (un-named each time
	 *  the playhead went back before it, it was loaded from nothing again and again: the owner's second recording). */
	const named = new Set<string>();
	const far = (l: Layer) => now < l.start - AHEAD && !named.has(`v:${l.id}`);
	const apart = $derived(
		near(
			heard.filter((s) => s.of === null && ready(s.key)),
			now,
			AHEAD,
			AHEAD
		)
	);
	/** The clips whose copy on the device this browser wouldn't play, by key: played from the server from then on. */
	let refused = $state<Record<string, boolean>>({});
	const local = (key: string): string | undefined => (refused[key] ? undefined : films[key]);
	/** The clips this browser shows no picture of, whatever copy is played, by key: their sound plays on, their still
	 *  over them, and it is said. */
	let unseen = $state<Record<string, boolean>>({});
	/** A clip's film can't be shown from `src` (it failed, or came with its sound and no picture, `soundOnly`): the
	 *  server's own preview is asked for where it was Immich's encode; else the server's copy is played where it was
	 *  the device's; else there is no other. Whether another copy is on its way. */
	function another(key: string, src: string, always: boolean): boolean {
		const to = otherCopy(previews[key], src.startsWith('blob:'));
		if (to === 'own') onown?.(key, always);
		else if (to === 'server') refused[key] = true;
		return to !== 'none';
	}
	/** The preview being made of a clip under the playhead, if one is (its first, or the server's own in place of an
	 *  encode this browser can't show): said while playing, the clip's still standing for it. */
	const making = $derived.by(() => {
		for (const l of laid) {
			const p = l.kind === 'video' && covers(l, now, fps) ? previews[l.key] : undefined;
			if (p?.state === 'queued' || p?.state === 'making') return p;
		}
		return null;
	});
	/** A film or a sound failed: if it was the device's copy, the server's is played in its place; if Immich's
	 *  encode, one this browser says it can't play, the server's own. */
	function failed(e: Event, key: string) {
		const el = e.currentTarget as HTMLMediaElement;
		const code = el.error?.code ?? 0;
		if (isGraded(el.currentSrc)) graded.refuse(el.currentSrc);
		else if (el.currentSrc.startsWith('blob:')) refused[key] = true;
		else if (code === 3 || code === 4) another(key, el.currentSrc, false);
	}
	// A film came with no picture: another copy of it, or it is said.
	player.onblind = (id, src) => {
		// A graded preview with no picture: the ungraded one in its place.
		if (isGraded(src)) return graded.refuse(src);
		const l = all.find((v) => `v:${v.id}` === id);
		if (l && !another(l.key, src, true)) unseen[l.key] = true;
	};
	/** The address each film on the page plays from, by its element's id. */
	const from = new Map<string, string>();
	/** Where a clip's film or sound plays from: a video's graded preview once it is ready, else the device's copy once
	 *  it is whole, else the server's. One playing (under the playhead, or running up to its cut) keeps the address it
	 *  has: changing it would stop it to load again. */
	function address(id: string, key: string, span: { start: number; end: number }, film?: Layer): string {
		const best = (film && gradedOf(film)) ?? local(key) ?? previewUrl(key, ownPreview(previews[key]));
		named.add(id);
		const has = from.get(id);
		// (An address the store took back plays no longer.)
		const gone = !!has?.startsWith('blob:') && local(key) !== has;
		if (has && has !== best && !gone && going && now >= span.start - 1 && now < span.end) return has;
		from.set(id, best);
		return best;
	}
	/** What the page was last told is laid. */
	let laidTold = '';
	$effect(() => {
		const keys = [...new Set([...laid.filter((l) => l.kind === 'video' && ready(l.key)).map((l) => l.key), ...apart.map((s) => s.key)])];
		const streaming = going && (laid.some((l) => l.kind === 'video' && ready(l.key) && covers(l, now, fps) && !local(l.key)) || apart.some((s) => now >= s.start && now < s.end && !local(s.key)));
		const say = `${streaming}:${keys.join(',')}`;
		if (say === laidTold) return;
		laidTold = say;
		untrack(() => onlaid?.(keys, streaming));
	});
	function media(el: HTMLMediaElement, id: string) {
		player.attach(id, el);
		return {
			destroy: () => {
				from.delete(id);
				named.delete(id);
				player.detach(id, el);
			}
		};
	}

	// ---------- each clip's frame through its edit, a moment after the playhead rests
	let rest = $state<number | null>(null);
	let resting: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const t = now;
		clearTimeout(resting);
		if (going) {
			rest = null;
			return;
		}
		if (untrack(() => rest) !== t) rest = null;
		resting = setTimeout(() => (rest = t), 160);
	});
	onDestroy(() => clearTimeout(resting));
	/** The time the frames of clips without a preview are shown at: where the playhead last rested. */
	let rested = $state(0);
	$effect(() => {
		if (rest !== null) rested = rest;
	});
	/** Each layer's frame once it has come, by its address. */
	let arrived = $state<Record<string, string>>({});
	/** A frame's long edge: about the viewer's, in the screen's own pixels, of a few sizes so each is kept. */
	const longEdge = $derived.by(() => {
		const want = Math.max(viewer.width, viewer.height) * (globalThis.devicePixelRatio || 1);
		return [640, 1280, 1920].find((v) => v >= want) ?? 1920;
	});
	function frameOf(l: Layer, time: number): string {
		const own = edits[l.key];
		return own ? frameUrl(l.key, own, Math.round(clipTime(l, time) * 1000) / 1000, longEdge, l.grade) : '';
	}

	// ---------- each picture's size, the right way up: a clip's turned as it is shown, a picture's own, a title's as drawn
	let natural = $state<Record<string, Size>>({});
	function sized(id: string, img: HTMLImageElement) {
		const [width, height] = [img.naturalWidth, img.naturalHeight];
		if (width && height && (natural[id]?.width !== width || natural[id]?.height !== height)) natural[id] = { width, height };
	}
	function sourceOf(l: Layer): Size | null {
		if (l.kind === 'title') {
			const drawn = natural[`t:${l.id}`];
			// As drawn here, in the frame's pixels.
			return drawn && viewer.width ? { width: (drawn.width * frame.width) / viewer.width, height: (drawn.height * frame.width) / viewer.width } : null;
		}
		if (l.kind === 'picture') return natural[`p:${l.key}`] ?? null;
		// A clip's frame through its edit says its size (its grade's crop too); until one has come, its film's, turned.
		if (natural[`v:${l.key}`]) return natural[`v:${l.key}`];
		const [c, e] = [clips[l.key], edits[l.key]];
		if (!c) return null;
		return e && turnsOf(c, e.edit) % 2 === 1 ? { width: c.height, height: c.width } : { width: c.width, height: c.height };
	}
	function measure(el: HTMLElement, id: string) {
		const read = () => {
			const [width, height] = [el.offsetWidth, el.offsetHeight];
			if (natural[id]?.width !== width || natural[id]?.height !== height) natural[id] = { width, height };
		};
		const watching = new ResizeObserver(read);
		watching.observe(el);
		read();
		return { destroy: () => watching.disconnect() };
	}

	// ---------- the Transform tool: the transform as it is dragged, shown at once
	let live = $state<{ id: string; transform: Whole; done: boolean } | null>(null);
	const target = $derived(transforming && transforming.kind !== 'sound' ? (all.find((l) => l.sel.kind === transforming.kind && l.sel.index === transforming.index) ?? null) : null);
	const placed = (l: Layer): Whole => (live?.id === l.id ? live.transform : whole(l.transform));
	function dragged(t: Whole, done: boolean) {
		if (!target || !transforming) return;
		live = { id: target.id, transform: t, done };
		ontransform?.(transforming, kept(t) ?? {}, done);
		// Once kept, the timeline says where it is.
		clearTimeout(forgetting);
		if (done) forgetting = setTimeout(() => (live = null), 250);
	}
	let forgetting: ReturnType<typeof setTimeout> | undefined;
	onDestroy(() => clearTimeout(forgetting));
	$effect(() => {
		if (!target) live = null;
	});

	// The titles' own typeface, loaded once the timeline has a title.
	$effect(() => {
		if (all.some((l) => l.kind === 'title')) loadTitleFont();
	});

	// ---------- the debug overlay (`?debug=1` in the page's address): what each film on the page is doing, for a
	// screenshot from a device that can't be looked into (a phone)
	const debugging = typeof location !== 'undefined' && new URLSearchParams(location.search).get('debug') === '1';
	let debugLines = $state<string[]>([]);
	if (debugging) {
		watch();
		const keyOf = (id: string) => (id.startsWith('v:') ? all.find((l) => `v:${l.id}` === id)?.key : heard.find((s) => `a:${s.id}` === id)?.key) ?? '';
		const kind = (id: string, src: string) => (src.startsWith('blob:') ? 'blob' : !src ? 'none' : isGraded(src) ? 'graded' : (previews[keyOf(id)] as { upright?: boolean } | undefined)?.upright ? 'immich' : 'server');
		const reading = setInterval(() => (debugLines = [...player.debug(kind), `laid=${laid.length} films=${Object.keys(films).length} refused=${Object.keys(refused).length} playedFrom=${playedFrom.toFixed(2)} at=${at.toFixed(2)} going=${going} log=${logging() ? session() : 'off'}`, ...recent(10).map((e) => `${(e.t / 1000).toFixed(2)} ${e.kind} ${e.what}`)]), 200);
		onDestroy(() => clearInterval(reading));
	}

	const px = (v: number) => `${Math.round(v * 100) / 100}px`;
	/** A layer's box in the viewer: its place by its transform, and how much it covers. */
	function boxOf(l: Layer, index: number): string {
		const source = sourceOf(l);
		const on = covers(l, now, fps);
		const z = `z-index: ${index + 2}`;
		// Not its time yet: under the frame's black, where its film can turn over unseen (a browser doesn't draw the
		// frames of a film it knows is hidden, and then starts late when it is shown).
		if (!on) return `z-index: 0; width: ${px(viewer.width)}; height: ${px(viewer.height)}; transform: translate(-50%, -50%)`;
		if (!source || !viewer.width) return `${z}; opacity: 0; width: ${px(viewer.width)}; height: ${px(viewer.height)}; transform: translate(-50%, -50%)`;
		const b = boxCss(placed(l), source, viewer, fills);
		return `${z}; width: ${px(b.width)}; height: ${px(b.height)}; transform: ${b.transform};${b.clip === 'none' ? '' : ` clip-path: ${b.clip};`} opacity: ${Math.round(covering(l, now) * 1000) / 1000}`;
	}
	/** A title as the export draws it: at its own size, its font a share of the frame's height. */
	function titleOf(l: Layer, index: number): string {
		const look = titleLook(l.title, viewer);
		const t = placed(l);
		const b = boxCss(t, { width: 1, height: 1 }, viewer, fills, true);
		const on = covers(l, now, fps);
		return [
			`z-index: ${index + 2}`,
			`font-family: ${TITLE_FONT}`,
			`font-size: ${px(look.font)}`,
			`line-height: 1.21`,
			`padding: ${px(look.pad)}`,
			`max-width: ${px(look.maxWidth)}`,
			`color: ${look.colour}`,
			`font-weight: ${look.weight}`,
			`text-align: ${look.align}`,
			look.box ? `background: rgb(0 0 0 / 0.55); border-radius: ${px(look.radius)}` : '',
			`transform: ${b.transform}`,
			b.clip === 'none' ? '' : `clip-path: ${b.clip}`,
			`opacity: ${on ? Math.round(covering(l, now) * 1000) / 1000 : 0}`,
			on ? '' : 'visibility: hidden'
		]
			.filter(Boolean)
			.join('; ');
	}
	/** The playing preview inside its layer's box, turned as the clip is shown (Immich's encode is upright already, a
	 *  graded preview turned and cropped as the clip's frames through its edit): turned a quarter, it is laid as wide as
	 *  the box is high, then turned into it. */
	function filmOf(l: Layer, src: string | undefined): string {
		const [c, e] = [clips[l.key], edits[l.key]];
		const turns = c && e && !isGraded(src) ? playTurns(c, e.edit, previews[l.key]) : 0;
		const box = sourceOf(l);
		const size = turns % 2 && box ? `width: ${(100 * box.height) / box.width}%; height: ${(100 * box.width) / box.height}%` : 'width: 100%; height: 100%';
		return `${size}; transform: translate(-50%, -50%) rotate(${turns * 90}deg)`;
	}
</script>

<div class="relative flex size-full min-h-0 min-w-0 items-center justify-center" bind:clientWidth={box.width} bind:clientHeight={box.height}>
	<div class="relative shrink-0" style="width: {px(viewer.width)}; height: {px(viewer.height)}">
		<div
			class="absolute inset-0 isolate overflow-hidden rounded-card bg-black"
			role="button"
			tabindex="0"
			aria-label={label}
			title="Plays or pauses"
			data-viewer="picture"
			onclick={() => total > 0 && ontoggle?.()}
			onkeydown={(e) => {
				if (e.key !== 'Enter' || e.target !== e.currentTarget) return;
				e.preventDefault();
				if (total > 0) ontoggle?.();
			}}
		>
			<!-- The frame's black: over the clips whose time hasn't come, under those showing. -->
			<div class="absolute inset-0 z-[1] bg-black"></div>
			{#each laid as l (l.id)}
				{@const index = all.indexOf(l)}
				{#if l.kind === 'title'}
					<div class="pointer-events-none absolute top-1/2 left-1/2 w-max break-words whitespace-pre-wrap" style={titleOf(l, index)} data-layer={l.id} use:measure={`t:${l.id}`}>{l.title?.text ?? ''}</div>
				{:else if l.kind === 'picture'}
					<div class="pointer-events-none absolute top-1/2 left-1/2" style={boxOf(l, index)} data-layer={l.id}>
						<img src={pictureUrl(l.key, Math.max(viewer.width, 320) * (globalThis.devicePixelRatio || 1))} alt="" class="absolute inset-0 size-full" draggable="false" onload={(e) => sized(`p:${l.key}`, e.currentTarget as HTMLImageElement)} />
					</div>
				{:else}
					{@const on = covers(l, now, fps)}
					<!-- Its still, too, while it plays and its film shows no frame yet (a film still coming, or one a phone
					loads only once it plays, would leave the viewer black, or let through what lies under it): where
					playing began, or its first frame where its time came since. Not where nothing of it is seen. -->
					{@const coming = going && !player.showing[`v:${l.id}`] && !veils(all, index, full).some((v) => now >= v.from && now < v.to)}
					{@const poster = on && (rest !== null || !ready(l.key) || coming) ? frameOf(l, rest ?? (going ? (covers(l, playedFrom, fps) ? playedFrom : Math.max(l.start, playedFrom)) : rested)) : ''}
					<!-- Its box is black under its film and its still: a film with no frame yet (still loading) hides what
					lies under it, as it will once it shows, rather than let it through. -->
					<div class="pointer-events-none absolute top-1/2 left-1/2 overflow-hidden bg-black" style={boxOf(l, index)} data-layer={l.id}>
						{#if ready(l.key)}
							{@const src = far(l) ? undefined : address(`v:${l.id}`, l.key, l, l)}
							<!-- A film of one's own has no captions to give. -->
							<!-- svelte-ignore a11y_media_has_caption -->
							<video {src} class="absolute top-1/2 left-1/2 max-w-none object-cover" style={filmOf(l, src)} data-graded={isGraded(src) ? '' : undefined} playsinline disablepictureinpicture preload="auto" onerror={(e) => failed(e, l.key)} use:media={`v:${l.id}`}></video>
						{/if}
						{#if poster}
							<img
								src={poster}
								alt=""
								class="absolute inset-0 size-full"
								style="opacity: {arrived[l.id] === poster ? 1 : 0}"
								draggable="false"
								onload={(e) => {
									arrived[l.id] = poster;
									sized(`v:${l.key}`, e.currentTarget as HTMLImageElement);
								}}
							/>
						{/if}
					</div>
				{/if}
			{/each}
			{#each apart as s (s.id)}
				<audio src={address(`a:${s.id}`, s.key, s)} preload="auto" onerror={(e) => failed(e, s.key)} use:media={`a:${s.id}`}></audio>
			{/each}
			{#if all.length === 0}
				<p class="absolute inset-0 flex items-center justify-center p-4 text-center text-sm text-fg-2">Add a clip to start the timeline.</p>
			{/if}
			{#if debugging}
				<pre class="pointer-events-none fixed inset-x-0 top-0 z-[2000] m-0 max-h-[70vh] overflow-hidden bg-black/75 p-1 font-mono text-[8px] leading-[1.25] whitespace-pre-wrap text-fg" data-viewer="debug">{debugLines.join('\n')}</pre>
			{/if}
			{#if going && laid.some((l) => l.kind === 'video' && unseen[l.key] && covers(l, now, fps))}
				<p class="absolute bottom-2 left-2 z-[1000] rounded-control bg-ground/55 px-2 py-0.5 text-xs text-fg backdrop-blur-sm" role="status" data-viewer="unseen">This browser can’t show this clip’s picture: its sound plays on.</p>
			{:else if going && making}
				<p class="absolute bottom-2 left-2 z-[1000] rounded-control bg-ground/55 px-2 py-0.5 text-xs text-fg tabular-nums backdrop-blur-sm" role="status">{making.state === 'making' ? `Making this clip’s preview · ${Math.round(making.progress * 100)} %` : 'This clip’s preview is queued'}</p>
			{:else if going && player.stuck}
				<p class="absolute bottom-2 left-2 z-[1000] rounded-control bg-ground/55 px-2 py-0.5 text-xs text-fg backdrop-blur-sm" role="status">This clip isn’t loading: playing on without it.</p>
			{:else if going && player.waiting}
				<p class="absolute bottom-2 left-2 z-[1000] rounded-control bg-ground/55 px-2 py-0.5 text-xs text-fg backdrop-blur-sm" role="status">Loading the clip…</p>
			{/if}
		</div>
		{#if target && transforming && !going && viewer.width > 0}
			{@const source = sourceOf(target)}
			{#if source}
				<TransformOverlay transform={live?.id === target.id ? live.transform : target.transform} {source} {frame} {viewer} fill={fills} natural={target.kind === 'title'} {cropping} onchange={dragged} />
			{/if}
		{/if}
	</div>
</div>
