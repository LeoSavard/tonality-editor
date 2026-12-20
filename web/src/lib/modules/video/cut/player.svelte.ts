// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The viewer's player (module `video-editor`; docs/VIDEO.md, "The pages"): the whole timeline played from its
 * clips' previews, as the phone's player plays its composition. One clock says where the timeline is; every clip
 * lying there is a media element kept to it: sought to its own time while paused, and while playing started a
 * moment before its cut (running, unseen and unheard, so the cut shows no gap). The clip on screen plays as a film
 * plays alone, its speed never touched and never sought but where the playhead is moved, and the clock keeps to its
 * picture (`follow`): it stands while that film stalls or has no frame to show. The other clips are nudged faster or
 * slower where they stray from the clock, and sought again only where they stray far. Each sound is at its clip's
 * level through its fades. A clip with no frame to show is asked to play at once and waited for as it plays (a
 * phone's browser loads nothing of a paused film), the viewer keeping its still over it (`showing`); one that can't
 * be had is said (`stuck`).
 */
import { covers, cue, follow, level, type Sound } from './compose';

/** A clip the player keeps to the clock: a layer's film (seen, and heard where `sound` is its own), or a sound apart
 *  (an element never seen). */
export type Track = {
	id: string;
	start: number;
	end: number;
	inS: number;
	outS: number;
	speed: number;
	/** What is heard of it; none where its picture is silent. */
	sound: Sound | null;
	/** Its clip's own level and mute. */
	edit: { volumeDb: number; muted: boolean } | undefined;
	/** Its picture is seen: the clock waits for its frames. */
	seen: boolean;
};

/** How long before its cut a clip starts running, seconds: it is at speed when its time comes. */
export const PREROLL = 0.5;
/** How long before its time a clip's element is made and sought to its first frame, seconds. */
export const AHEAD = 4;
/** How far a playing clip may stray from the clock before it is nudged (seconds of the timeline), and before it is
 *  sought again. */
const NUDGE = 0.008;
const SEEK = 0.3;
/** How hard a clip that strays is brought back (its speed changed by this much of its straying, each second), and
 *  the most its speed is changed for it: gently, so neither its picture nor its sound shows it. */
const GAIN = 2;
const MOST = 0.12;
/** How long the clock waits for the clips under the playhead to start turning over when Play is pressed, ms. */
const START = 400;
/** How long the clock waits for a clip that has no frame, or whose film has stalled, before going on without it
 *  (and saying so): long, a film on a slow line being a film still coming. */
const PATIENCE = 20000;
/** How long a paused film's seek is left to end before another is asked over it, and how long a film asked to play
 *  waits for a seek under way to somewhere else before it is sent to its own place, ms. Asked over a seek the browser
 *  is working on, a seek may show the first one's frame before its own (WebKit), so a seek is left to end; but a
 *  phone's browser loads nothing of a film until it plays and never ends a paused film's seek, and the seeks asked
 *  after it waited for ever: so not where nothing of the film has come (`unloaded`), and not for longer than this. */
const SETTLE = 1000;
/** Nothing of a film has come yet: a seek has nothing to work on, and may be asked over another at once. */
const unloaded = (el: HTMLMediaElement) => el.buffered.length === 0;
/** How long after a film was asked to play, its time moving and no frame of it told, it is taken for one whose
 *  frames aren't told, ms. */
const UNTOLD = 400;
/** A film waited for and not coming is asked again, each time harder (`urge`): after these waits, ms. */
const URGE = [400, 900, 2500, 5000];
/** The media events the debug overlay keeps. */
const EVENTS = ['play', 'playing', 'pause', 'waiting', 'seeking', 'seeked', 'stalled', 'suspend', 'canplay', 'loadeddata', 'loadedmetadata', 'emptied', 'ended', 'error'];
/** How long the clock stands for the film on screen before the other clips are stopped to wait with it, ms. */
const STALL = 250;
/** How long after a film's last frame shown its picture is still taken to be turning over, ms: past it, the film has
 *  stalled (or its frames are no longer told), and the clock keeps to what the film itself says. */
const FRESH = 80;
/** A playing clip's level where it is silent: next to nothing (−80 dB) rather than nothing. A browser that refuses
 *  sound without a tap (Safari) lets a film at no level start, then pauses it the moment its level is raised (at its
 *  cut, or as it fades in), which showed as a stumble at each cut; asked to play at a level, it is refused there
 *  and then, before its cut, and plays on muted (`refused`). */
const WHISPER = 0.0001;

/** Whether this browser sets a film's level: a phone's (iOS) plays every film at its full level whatever is asked,
 *  and a film is silenced there by muting it. Found once, by asking. */
let levelled: boolean | null = null;
function levels(): boolean {
	if (levelled === null) {
		try {
			const probe = document.createElement('video');
			probe.volume = 0.5;
			levelled = probe.volume === 0.5;
		} catch {
			levelled = true;
		}
	}
	return levelled;
}

/** What the dev page measures while playing (`Player.measure`). */
export type Measured = {
	/** Frames of the page drawn while playing, and the longest between two, ms. */
	ticks: number;
	longestTick: number;
	/** Every film frame presented while its clip was under the playhead: how far its own time was from the
	 *  clock's, in ms of the timeline (positive: the picture ahead). */
	drift: { at: number; id: string; ms: number }[];
	/** Each cut: the clock's time when the incoming clip's first frame was presented, less the cut's, ms. */
	cuts: { id: string; at: number; lateMs: number }[];
	/** Page frames in which a clip under the playhead had no frame to show. */
	gaps: { at: number; id: string }[];
	/** Times the clock waited for a clip, and times a clip was sought again while playing. */
	waits: number;
	seeks: number;
};

type Slot = { id: string; el: HTMLMediaElement; track: Track | null; pending: number | null; waitingSince: number | null; gaveUp: boolean; rate: number; first: boolean; /** Its film is turning over. */ rolling: boolean; /** When it was last asked to play (the page's time). */ asked: number; /** A film whose frames are told as they are shown: the last one's own time, and when it was shown (the page's). */ frames: boolean; shown: { media: number; at: number } | null; boost?: GainNode; /** Muted because the browser refused to start its sound without a tap: heard again at the next one. */ hushed?: boolean; /** The level last asked of it. */ level: number; /** A tap has played it: the browser lets its sound come and go from then on. */ unlocked: boolean; /** When its last seek was asked while paused (the page's time); and since when, asked to play, it has waited for a seek under way to somewhere else, else 0. */ soughtAt: number; turnedAt: number; /** What the debug overlay reads (`Player.debug`): its last media events with their times, how its last `play()` ended, the frames told since Play, and how often it was asked again while waited for (`urge`). */ log: string[]; played: string; told: number; urged: number };

export class Player {
	/** Where the timeline is, seconds: the clock's while playing, else where it was last shown. */
	now = $state(0);
	/** Waiting for a clip under the playhead to have a frame. */
	waiting = $state(false);
	/** A clip under the playhead isn't coming (its film can't be played, or was waited for too long): the clock has
	 *  gone on without it. */
	stuck = $state(false);
	/** The films with a frame of this playing on show, by id: until one has, the viewer keeps its still over it. */
	showing = $state<Record<string, boolean>>({});

	/** What a film did and what the player decided, for the diagnostic log (`$lib/debuglog`), where one listens.
	 *  `again`: said over and over, it is one thing. */
	onsay: ((kind: 'film' | 'player', what: string, again?: string) => void) | null = null;
	ontime: (t: number) => void = () => {};
	onended: () => void = () => {};

	private slots = new Map<string, Slot>();
	private tracks = new Map<string, Track>();
	private total = 0;
	private fps = 30;
	private playing = false;
	/** The clock: the timeline's time `t0` at the page's time `p0` (ms). */
	private t0 = 0;
	private p0 = 0;
	private raf = 0;
	private lastTick = 0;
	/** Since Play was pressed (the page's time), while the clips under the playhead start turning over; else 0. */
	private starting = 0;
	/** A clip under the playhead has no frame to show: every clip is stopped, and the clock stands. */
	private lacking = false;
	/** Since the clock has stood for the film on screen (the page's time), else 0; and the other clips stopped for it. */
	private held = 0;
	private frozen = false;
	/** How long a film takes to start turning over once asked, seconds, as this browser has shown so far. */
	private latency = 0.08;
	private audio: AudioContext | null = null;
	/** When Play was last pressed (the page's time), and what the clock stands for, if it does: the debug overlay's. */
	private pressed = 0;
	private why = '';
	private whyOf = '';
	private leading = '';
	/** What the clock stands for, said to the log when it changes (not at each ms more it has waited). */
	private stands(why: string) {
		this.why = why;
		const of = why.replace(/\d+ ms$/, '').replace(/ct=[\d.]+/, '');
		if (of === this.whyOf) return;
		this.whyOf = of;
		this.onsay?.('player', why ? `waits: ${why}` : 'goes on');
	}
	measured: Measured | null = null;

	/** The clips to keep to the clock, the timeline's length and its rate. */
	scene(tracks: Track[], total: number, fps: number) {
		this.tracks = new Map(tracks.map((t) => [t.id, t]));
		this.total = total;
		this.fps = fps;
		for (const [id, slot] of this.slots) slot.track = this.tracks.get(id) ?? null;
		if (!this.playing) this.settle();
	}

	/** A clip's element left the page. */
	detach(id: string, el: HTMLMediaElement) {
		el.pause();
		if (this.slots.get(id)?.el === el) {
			this.slots.delete(id);
			this.show1(id, false);
		}
	}

	/** A clip's element, once it is on the page. */
	attach(id: string, el: HTMLMediaElement) {
		const had = this.slots.get(id);
		if (had?.el === el) return;
		const slot: Slot = { id, level: 0, unlocked: false, soughtAt: 0, turnedAt: 0, log: [], played: '', told: 0, urged: 0, el, track: this.tracks.get(id) ?? null, pending: null, waitingSince: null, gaveUp: false, rate: 1, first: true, rolling: false, asked: 0, frames: 'requestVideoFrameCallback' in el, shown: null };
		this.slots.set(id, slot);
		el.preservesPitch = true;
		el.addEventListener('seeked', () => {
			// What was shown before a seek says nothing of where the picture is now.
			slot.shown = null;
			if (slot.pending !== null && !this.playing) {
				const next = slot.pending;
				slot.pending = null;
				this.seekTo(slot, next);
			}
		});
		el.addEventListener('error', () => (slot.gaveUp = true));
		// Its film was changed for another copy of it (the device's, once whole; `clipstore.ts`): put at its time again.
		el.addEventListener('loadedmetadata', () => {
			slot.gaveUp = false;
			if (!this.playing) this.place(slot, this.now);
		});
		// A sound, or a film in a browser that doesn't tell its frames: turning over once it says it plays.
		el.addEventListener('playing', () => {
			if (slot.frames) return;
			this.turning(slot, performance.now());
			if (this.playing) this.show1(id, true);
		});
		// A film that says its frames are told, and plays on with none told (a phone's browser, after a seek): its time
		// moving says it plays, as for a browser that tells none.
		el.addEventListener('timeupdate', () => {
			if (!slot.frames || !this.playing || el.paused || el.seeking || slot.told > 0) return;
			if (slot.asked && performance.now() - slot.asked < UNTOLD) return;
			slot.frames = false;
			this.note(slot, 'no frames told: by its time');
			this.turning(slot, performance.now());
			this.show1(id, true);
		});
		for (const e of EVENTS) el.addEventListener(e, () => this.note(slot, e === 'error' ? `error ${el.error?.code ?? ''}` : e));
		for (const stopped of ['pause', 'waiting', 'emptied']) el.addEventListener(stopped, () => (slot.rolling = false));
		if (slot.frames) this.watch(id, slot);
		this.place(slot, this.now);
	}

	/** A clip's film is turning over (its first frame since it was asked to play is shown, or it says it plays): how
	 *  long that took is learnt, for the clips started cold after it. */
	private turning(slot: Slot, page: number) {
		if (slot.el.paused) return;
		slot.rolling = true;
		if (!slot.asked) return;
		const took = (page - slot.asked) / 1000;
		slot.asked = 0;
		if (took > 0 && took < 1) this.latency = 0.6 * this.latency + 0.4 * took;
	}

	/** Start measuring (the dev page's): what `measured` holds from here on. */
	measure() {
		this.measured = { ticks: 0, longestTick: 0, drift: [], cuts: [], gaps: [], waits: 0, seeks: 0 };
	}

	/** Each frame the film shows, against the clock at the moment it is shown. */
	private watch(id: string, slot: Slot) {
		const video = slot.el as HTMLVideoElement;
		const seen = (_: number, frame: { mediaTime: number; expectedDisplayTime: number }) => {
			if (this.slots.get(id) !== slot) return;
			if (!video.paused) slot.told++;
			slot.shown = video.seeking ? null : { media: frame.mediaTime, at: frame.expectedDisplayTime };
			// One the clock went on without (it had stalled too long) is followed again once its frames come.
			if (slot.gaveUp && !video.paused && !video.error) slot.gaveUp = false;
			if (this.playing && !video.paused && !video.seeking) this.show1(id, true);
			if (!slot.rolling || slot.asked) this.turning(slot, frame.expectedDisplayTime);
			const m = this.measured;
			const track = slot.track;
			if (m && track && this.playing && !this.waiting && !this.starting) {
				const at = this.clock(frame.expectedDisplayTime);
				if (covers(track, at, this.fps)) {
					// A frame holds until the next: one shown on time reads from a film frame behind to none.
					m.drift.push({ at, id, ms: ((frame.mediaTime - cue(track, at).at) / track.speed) * 1000 });
					if (slot.first && track.start > 0) m.cuts.push({ id, at: track.start, lateMs: (at - track.start) * 1000 });
					slot.first = false;
				}
			}
			video.requestVideoFrameCallback(seen);
		};
		video.requestVideoFrameCallback(seen);
	}

	/** Films muted because the browser refused their sound without a tap, heard again: called within a tap (Play, or
	 *  any tap or key on the page), where the browser allows it; one playing is asked to play again, unmuted. And every
	 *  film on the page is played by the tap, for a moment where it is paused: a browser that refuses sound to a film
	 *  no tap has played (Safari) then lets the clock start it, at its cut, with its sound. */
	unhush() {
		for (const slot of this.slots.values()) {
			const el = slot.el;
			if (slot.hushed) {
				slot.hushed = false;
				// Where a film is silenced by muting it, one that is silent now stays so.
				if (levels() || slot.level >= 0.001) el.muted = false;
				if (!el.paused) this.ask(slot).catch(() => {});
			}
			if (slot.unlocked || el.error) continue;
			slot.unlocked = true;
			const refused = (e: unknown) => {
				// Not a tap the browser counts (a finger going down): the next one.
				if ((e as DOMException)?.name === 'NotAllowedError') slot.unlocked = false;
			};
			if (!el.paused) {
				if (!el.muted) this.ask(slot).catch(refused);
				else slot.unlocked = false;
				continue;
			}
			const muted = el.muted;
			el.muted = false;
			this.ask(slot).catch(refused);
			el.pause();
			el.muted = muted;
		}
	}

	/** A film asked to play; how that ended is kept for the debug overlay. */
	private ask(slot: Slot): Promise<void> {
		slot.played = 'asked';
		const asked = slot.el.play();
		this.note(slot, 'play() asked');
		asked.then(
			() => {
				slot.played = 'ok';
				this.note(slot, 'play() ok');
			},
			(e: unknown) => {
				slot.played = (e as DOMException)?.name ?? 'refused';
				this.note(slot, `play() ${slot.played}`);
			}
		);
		return asked;
	}

	/** Something that happened to a film, kept (the last few) for the debug overlay, with its time since Play, ms. */
	private note(slot: Slot, what: string) {
		slot.log.push(`${what}@${Math.round(performance.now() - this.pressed)}`);
		if (slot.log.length > 10) slot.log.shift();
		const el = slot.el;
		this.onsay?.('film', `${slot.id.slice(0, 10)} ${what} ct=${el.currentTime.toFixed(2)} rs${el.readyState} ns${el.networkState}${el.paused ? ' paused' : ''}${el.seeking ? ' seeking' : ''}${el.muted ? ' muted' : ''}`);
	}

	/** A film the clock has waited for `waited` ms, playing and not coming, is asked again, each time harder: to play;
	 *  then sent to its place again and asked to play; then loaded afresh (and sent and played by `keep`, being
	 *  paused). A phone's browser may leave a film sought while paused for ever at its seek, though asked to play
	 *  (the owner's report: the playhead moved, then Play, "Loading the clip…" and nothing more). The harder asks are
	 *  for a film on the device, or one the browser isn't fetching: for one coming over a slow line, each would begin
	 *  its loading again. */
	private urge(slot: Slot, waited: number, t: number) {
		const { el, track } = slot;
		if (!track || slot.urged >= URGE.length || waited < URGE[slot.urged] || el.error) return;
		const step = slot.urged++;
		const hard = el.currentSrc.startsWith('blob:') || el.networkState !== 2;
		if (step === 0 || !hard) {
			this.note(slot, 'urged: play');
			this.ask(slot).catch(() => {});
		} else if (step === 2) {
			this.note(slot, 'urged: load');
			el.load();
		} else {
			this.note(slot, 'urged: seek');
			el.currentTime = cue(track, t).at;
			slot.shown = null;
			this.ask(slot).catch(() => {});
		}
	}

	/** What the debug overlay shows (`?debug=1` on the timeline's page): the player's state, and each film's. `kind`
	 *  says where a film comes from, by its id. */
	debug(kind: (id: string, src: string) => string = (_, src) => (src.startsWith('blob:') ? 'blob' : src ? 'server' : 'none')): string[] {
		const t = this.now;
		const lead = this.playing ? this.leader(t) : null;
		const n = (v: number) => (Number.isFinite(v) ? v.toFixed(2) : String(v));
		const out = [
			`${this.playing ? 'PLAYING' : 'paused'} t=${n(t)}/${n(this.total)}${this.starting ? ' starting' : ''}${this.lacking ? ' lacking' : ''}${this.frozen ? ' frozen' : ''}${this.waiting ? ' WAITING' : ''}${this.stuck ? ' STUCK' : ''} lead=${lead?.slot.id ?? '-'} levels=${levels()} +${Math.round(performance.now() - this.pressed)}ms`,
			`why: ${this.why || '-'}`
		];
		for (const slot of this.slots.values()) {
			const { el, track } = slot;
			const want = track ? (covers(track, t, this.fps) ? cue(track, t).at : track.inS) : NaN;
			const on = track && covers(track, t, this.fps) ? '*' : ' ';
			out.push(
				`${on}${slot.id.slice(0, 10)} ${kind(slot.id, el.currentSrc)} rs${el.readyState} ns${el.networkState}${el.paused ? ' paused' : ' PLAY'}${el.seeking ? ' SEEKING' : ''}${el.ended ? ' ended' : ''} ct=${n(el.currentTime)} want=${n(want)} dur=${n(el.duration)} buf=${el.buffered.length ? `${n(el.buffered.start(0))}-${n(el.buffered.end(el.buffered.length - 1))}` : '-'}`,
				`   ${el.muted ? 'MUTED' : 'sound'} vol=${n(el.volume)} rate=${n(el.playbackRate)} err=${el.error ? el.error.code : '-'} play()=${slot.played || '-'} rvfc=${slot.frames ? slot.told : `off(${slot.told})`}${slot.rolling ? ' rolling' : ''}${slot.gaveUp ? ' GAVEUP' : ''}${slot.hushed ? ' hushed' : ''}${slot.unlocked ? ' unlocked' : ''} urged=${slot.urged}`,
				`   ${slot.log.slice(-8).join(' ')}`
			);
		}
		return out;
	}

	private show1(id: string, on: boolean) {
		if (!!this.showing[id] === on) return;
		if (on) this.showing[id] = true;
		else delete this.showing[id];
	}

	private clock(page: number): number {
		return Math.min(this.t0 + (page - this.p0) / 1000, this.total);
	}

	/** Play from `from` (from the start where that is the end). */
	play(from: number) {
		if (this.total <= 0) {
			this.onended();
			return;
		}
		const at = from >= this.total - 0.05 ? 0 : Math.max(from, 0);
		this.pressed = performance.now();
		this.why = this.whyOf = this.leading = '';
		this.onsay?.('player', `play from ${from.toFixed(2)} of ${this.total.toFixed(2)}, ${this.slots.size} films, levels ${levels()}`);
		this.unhush();
		this.playing = true;
		this.showing = {};
		this.stuck = false;
		this.t0 = at;
		this.p0 = performance.now();
		this.lastTick = 0;
		this.starting = this.p0;
		this.lacking = false;
		this.held = 0;
		this.frozen = false;
		this.now = at;
		for (const slot of this.slots.values()) {
			slot.gaveUp = slot.el.error !== null;
			slot.waitingSince = null;
			slot.told = 0;
			slot.urged = 0;
			slot.frames = 'requestVideoFrameCallback' in slot.el;
			slot.first = true;
		}
		cancelAnimationFrame(this.raf);
		this.raf = requestAnimationFrame(this.tick);
		this.tick(this.p0);
	}

	pause() {
		if (!this.playing) return;
		this.onsay?.('player', `pause at ${this.now.toFixed(2)}`);
		this.playing = false;
		this.waiting = false;
		this.stuck = false;
		this.lacking = false;
		this.held = 0;
		this.frozen = false;
		cancelAnimationFrame(this.raf);
		for (const slot of this.slots.values()) slot.el.pause();
		// Every clip at its own frame for where the playhead stopped: one the clock had moved away from (a scrub while
		// playing) is not left where it was.
		this.settle();
	}

	/** While paused: the timeline shown at `time`, every clip at its own frame there. While playing: the clock moved. */
	show(time: number) {
		this.now = time;
		this.onsay?.('player', `show ${time.toFixed(2)}${this.playing ? ' while playing' : ''}`, 'show');
		if (this.playing) {
			this.t0 = time;
			this.p0 = performance.now();
			for (const slot of this.slots.values()) slot.first = true;
			return;
		}
		this.settle();
	}

	destroy() {
		this.pause();
		this.slots.clear();
		this.audio?.close().catch(() => {});
	}

	private settle() {
		for (const slot of this.slots.values()) this.place(slot, this.now);
	}

	/** A paused clip at its own time for `time` on the timeline (its first frame where its time hasn't come). */
	private place(slot: Slot, time: number) {
		const track = slot.track;
		if (!track || this.playing) return;
		if (!slot.el.paused) slot.el.pause();
		// One far from its time is left as it is (it is on the page for the tap to play it, `unhush`): its seek would
		// take the decoder and the line from the ones at the playhead.
		if (time < track.start - AHEAD) return;
		this.seekTo(slot, covers(track, time, this.fps) ? cue(track, time).at : track.inS);
	}

	/** One seek at a time, the last asked winning (the phone's `seek`). */
	private seekTo(slot: Slot, at: number) {
		const el = slot.el;
		const now = performance.now();
		// (A seek that hasn't ended in a while is one the browser isn't working on: asked over.)
		if (el.seeking && !unloaded(el) && now - slot.soughtAt < SETTLE) {
			slot.pending = at;
			return;
		}
		slot.pending = null;
		if (Math.abs(el.currentTime - at) > 0.001) {
			this.onsay?.('film', `${slot.id.slice(0, 10)} sought to ${at.toFixed(2)} paused`, `seek:${slot.id}`);
			slot.soughtAt = now;
			el.currentTime = at;
		}
	}

	private tick = (page: number) => {
		if (!this.playing) return;
		this.raf = requestAnimationFrame(this.tick);
		const m = this.measured;
		const since = this.lastTick ? page - this.lastTick : 0;
		this.lastTick = page;
		if (m && since) {
			m.ticks++;
			m.longestTick = Math.max(m.longestTick, since);
		}
		// The clock stands still while it waits, and while the clips under the playhead start turning over.
		if (this.lacking || this.starting) this.p0 += since;
		let t = this.clock(page);
		if (this.starting) {
			let turning = true;
			for (const slot of this.slots.values()) {
				this.keep(slot, t);
				if (slot.track && !slot.gaveUp && covers(slot.track, t, this.fps) && !slot.rolling && !slot.el.ended) turning = false;
			}
			this.stands(turning ? '' : 'starting: a film under the playhead is not turning over yet');
			if (!turning && page - this.starting < START) return;
			this.starting = 0;
			// The clips began turning over at their own moments, a little before now: the clock takes up where the
			// picture is.
			const ahead: number[] = [];
			for (const slot of this.slots.values()) {
				const track = slot.track;
				if (!track?.seen || !slot.rolling || !covers(track, t, this.fps)) continue;
				// Where its picture is now: its last frame shown and the time since, or what it says.
				const at = slot.shown ? slot.shown.media + (Math.max(page - slot.shown.at, 0) / 1000) * track.speed : slot.el.currentTime;
				ahead.push((at - cue(track, t).at) / track.speed);
			}
			ahead.sort((a, b) => a - b);
			const lead = ahead.length ? ahead[Math.floor(ahead.length / 2)] : 0;
			if (lead > -0.2 && lead < 0.5) this.t0 = Math.max(this.t0 + lead, 0);
			return;
		}

		// A clip under the playhead with no frame to show: the clock waits for it (not for ever).
		const lackers = new Set<Slot>();
		let stuck = false;
		for (const [id, slot] of this.slots) {
			const track = slot.track;
			if (!track?.seen || !covers(track, t, this.fps)) {
				slot.waitingSince = null;
				continue;
			}
			if (slot.gaveUp) {
				stuck = true;
				slot.waitingSince = null;
				continue;
			}
			if (slot.el.readyState >= 3 || (slot.el.readyState >= 2 && !slot.el.seeking)) {
				slot.waitingSince = null;
				continue;
			}
			m?.gaps.push({ at: t, id });
			slot.waitingSince ??= page;
			this.stands(`no frame: ${id.slice(0, 10)} rs${slot.el.readyState}${slot.el.seeking ? ' seeking' : ''}${slot.el.paused ? ' paused' : ''}, waited ${Math.round(page - slot.waitingSince)} ms`);
			this.urge(slot, page - slot.waitingSince, t);
			if (page - slot.waitingSince > PATIENCE) {
				slot.gaveUp = stuck = true;
				this.note(slot, 'given up: no frame');
			}
			else lackers.add(slot);
		}
		if (stuck !== this.stuck) this.stuck = stuck;
		const lacking = lackers.size > 0;
		if (lacking !== this.lacking) {
			this.lacking = lacking;
			if (lacking && m) m.waits++;
		}
		if (this.lacking) {
			// The clip waited for is asked to play at once and left to it, at the one place: a phone's browser loads
			// nothing of a paused film, so one waited for paused never came, and the viewer stayed black (the owner's
			// report: Play after the playhead was put in a later clip). The others stop, and wait with the clock.
			for (const slot of this.slots.values()) {
				if (lackers.has(slot)) this.keep(slot, t, 'near');
				else if (!slot.el.paused) slot.el.pause();
			}
			this.held = 0;
			this.frozen = false;
			this.waiting = true;
			return;
		}

		// The clip on screen leads: the clock keeps to its picture, and the picture plays at its own rate, untouched.
		// Only the other clips are nudged to it. (A clock of the page's own, every clip nudged to it, never let a
		// film settle at its rate: its speed changed many times a second, and browsers drop or repeat frames when it
		// does, so playing looked choppy; the owner, 2026-12-19.)
		const lead = this.leader(t);
		if ((lead?.slot.id ?? '') !== this.leading) {
			this.leading = lead?.slot.id ?? '';
			this.onsay?.('player', `leader ${this.leading.slice(0, 10) || 'none'} at t=${t.toFixed(2)}`);
		}
		let far = false;
		if (lead) {
			const { slot, track } = lead;
			const el = slot.el;
			// Where its picture is now: its last frame shown and the time since, where it is turning over (what it
			// says, in a browser that doesn't tell its frames); else where it stands.
			const turning = slot.rolling && !el.paused && !el.seeking;
			const live = turning && (slot.frames ? slot.shown !== null && page - slot.shown.at < FRESH : true);
			const at = live && slot.shown ? slot.shown.media + (Math.max(page - slot.shown.at, 0) / 1000) * track.speed : el.currentTime;
			// Not back over its cut: the clip before it is over.
			const to = follow(Math.max(this.now, track.start), t, track.start + (at - track.inS) / track.speed, 1 / this.fps, live, SEEK);
			if (to === null) far = true;
			else {
				t = to;
				this.t0 = t;
				this.p0 = page;
			}
		}
		// The clock standing for the film on screen (it stalls, or is slow to start): after a moment the other clips
		// stop and wait with it, rather than run on and be brought back; and not for ever.
		if (lead && !far && t <= this.now && t < this.total) this.held ||= page;
		else {
			this.held = 0;
			if (lead) lead.slot.urged = 0;
		}
		this.frozen = this.held !== 0 && page - this.held > STALL;
		if (lead && this.frozen) {
			this.stands(`picture not moving: ${lead.slot.id.slice(0, 10)} ct=${lead.slot.el.currentTime.toFixed(2)}${lead.slot.el.paused ? ' paused' : ''}${lead.slot.el.seeking ? ' seeking' : ''}, held ${Math.round(page - this.held)} ms`);
			this.urge(lead.slot, page - this.held, t);
		} else this.stands('');
		if (lead && this.held && page - this.held > PATIENCE) {
			lead.slot.gaveUp = true;
			this.note(lead.slot, 'given up: not moving');
			this.held = 0;
			this.frozen = false;
		}
		if (this.waiting !== this.frozen) this.waiting = this.frozen;
		for (const slot of this.slots.values()) this.keep(slot, t, slot !== lead?.slot ? 'no' : far ? 'far' : 'near');

		if (t >= this.total) {
			this.playing = false;
			cancelAnimationFrame(this.raf);
			for (const slot of this.slots.values()) slot.el.pause();
			this.now = this.total;
			this.ontime(this.total);
			this.onended();
			return;
		}
		this.now = t;
		this.ontime(t);
	};

	/** The clip the clock follows at `t`, the one on screen: seen under the playhead, past its cut, with more of its
	 *  film to play; the one heard first, then the earliest; none in a gap. It leads whether or not its film is turning
	 *  over: while it stalls or starts, the clock stands for it. */
	private leader(t: number): { slot: Slot; track: Track } | null {
		let best: { slot: Slot; track: Track } | null = null;
		for (const slot of this.slots.values()) {
			const track = slot.track;
			const el = slot.el;
			if (!track?.seen || slot.gaveUp || !covers(track, t, this.fps) || t < track.start) continue;
			// At its film's end its last frame is held: nothing to follow.
			if (el.ended || (Number.isFinite(el.duration) && track.inS + (t - track.start) * track.speed >= el.duration - 0.04)) continue;
			if (!best) best = { slot, track };
			else if (!!track.sound !== !!best.track.sound ? !!track.sound : track.start < best.track.start) best = { slot, track };
		}
		return best;
	}

	/** A playing clip kept to the clock at `t`. The one the clock follows (`leads`) runs at its own rate, and is
	 *  sought only where the playhead was moved away from it (`far`). */
	private keep(slot: Slot, t: number, leads: 'no' | 'near' | 'far' = 'no') {
		const { el, track } = slot;
		if (!track) return;
		if (t >= track.end || t < track.start - PREROLL) {
			if (!el.paused) el.pause();
			// Waiting for its time where it will start running from.
			const from = Math.max(track.inS - PREROLL * track.speed, 0);
			if (t < track.start && t >= track.start - AHEAD && !el.seeking && Math.abs(el.currentTime - from) > 0.02) el.currentTime = from;
			return;
		}
		// Before its cut it runs unheard and unseen.
		const early = t < track.start;
		// (Where a film is silenced by muting it, one started by the tap keeps its sound as it starts: unmuted a
		// moment later, outside the tap, the browser might refuse it.)
		this.sound(slot, early || (this.starting && levels()) ? 0 : level(track.sound ?? NONE, t, track.edit));
		// The clock stands for the film on screen: the others wait with it.
		if (this.frozen && leads === 'no') {
			if (!el.paused) el.pause();
			return;
		}
		const raw = track.inS + (t - track.start) * track.speed;
		// At its film's end there is no more to play: its last frame is held.
		if (el.ended || (Number.isFinite(el.duration) && raw >= el.duration - 0.04)) return;
		// Nothing to run up through (a clip cut at its very start): it is started as long before its cut as a film
		// takes to start here, so it is turning over about when its time comes.
		if (raw < 0 && raw < -this.latency * track.speed) return;
		const want = Math.min(Math.max(raw, 0), Math.max(track.outS, track.inS));
		if (el.paused) {
			if (el.error) return;
			// Started before its cut, it is put where it will be once it turns over, so it needs no catching up.
			const from = early && !this.starting ? Math.min(want + this.latency * track.speed, Math.max(track.outS, track.inS)) : want;
			// The one the clock follows, started again as it plays (after a wait): from where it stands, the clock
			// keeping to it; a seek there would only stall it again. A seek still under way (the pause's own, a
			// scrub's) says where it is going. To another place: it is left to end (`SETTLE`), then the film is sent
			// here (played on from wherever that seek left it, the first frame showed later at each play: the owner's
			// report). To this one: the film is asked to play over it, not waited for (a phone's browser ends no seek
			// of a film it hasn't played).
			if (Math.abs(el.currentTime - from) > (leads === 'near' && !this.starting ? SEEK : 0.02)) {
				if (el.seeking && !unloaded(el)) {
					slot.turnedAt ||= performance.now();
					if (performance.now() - slot.turnedAt < SETTLE) return;
				}
				slot.pending = null;
				this.note(slot, `sought to ${from.toFixed(2)} to play`);
				el.currentTime = from;
				slot.shown = null;
			}
			slot.turnedAt = 0;
			this.rate(slot, track.speed);
			slot.asked = performance.now();
			this.ask(slot).catch((e: unknown) => {
				// Only where the browser refuses sound without a tap (Safari, a clip started by the clock rather than the
				// tap): its picture plays, unheard, until the next tap (`unhush`). A play cut short by a pause or a seek
				// (a scrub) is tried again at the next tick, as it is: it used to be muted for good (the owner's report:
				// no sound after scrubbing and playing again).
				if ((e as DOMException)?.name === 'NotAllowedError') this.refused(slot);
			});
			return;
		}
		// Starting, or started ahead of its first frame's time: it runs as it is.
		if (this.starting || raw < 0) return;
		if (el.seeking) return;
		// One the clock went on without is left to come where it is: sought after the clock, each seek began its
		// loading again, and it never came. Once its frames come it is followed again.
		if (slot.gaveUp) return;
		if (leads !== 'no') {
			// The playhead moved away from it (a scrub as it plays, its cut changed): the one seek it is given.
			if (leads === 'far') {
				this.note(slot, `sought to ${want.toFixed(2)}: the playhead moved`);
				el.currentTime = want;
				slot.shown = null;
				this.show1(slot.id, false);
				if (this.measured) this.measured.seeks++;
			}
			this.rate(slot, track.speed);
			return;
		}
		// How far it has strayed, in the timeline's seconds: sought where far, else nudged back.
		const drift = (el.currentTime - want) / track.speed;
		if (Math.abs(drift) > SEEK) {
			this.note(slot, `sought to ${want.toFixed(2)}: strayed ${drift.toFixed(2)}`);
			el.currentTime = want;
			slot.shown = null;
			this.show1(slot.id, false);
			if (this.measured) this.measured.seeks++;
			return;
		}
		this.rate(slot, Math.abs(drift) > NUDGE ? track.speed * (1 - Math.min(Math.max(drift * GAIN, -MOST), MOST)) : track.speed);
	}

	/** The browser refused a film's sound (no tap started it): it plays on muted, until the next tap (`unhush`). */
	private refused(slot: Slot) {
		this.note(slot, 'sound refused: muted');
		slot.el.muted = true;
		slot.hushed = true;
		this.ask(slot).catch(() => {});
	}

	private rate(slot: Slot, to: number) {
		if (Math.abs(to - slot.rate) <= 0.002 && Math.abs(slot.el.playbackRate - to) <= 0.002) return;
		slot.rate = to;
		this.onsay?.('film', `${slot.id.slice(0, 10)} rate ${to.toFixed(3)}`, `rate:${slot.id}`);
		const el = slot.el;
		const playing = !el.paused;
		try {
			el.playbackRate = to;
		} catch {
			/* A speed this browser doesn't play: its own. */
		}
		// A browser that un-mutes a film as its speed is set (WebKit on Linux) then pauses it, its sound being
		// refused: muted again, and on.
		if (slot.hushed && !el.muted) {
			el.muted = true;
			if (playing && el.paused) this.ask(slot).catch(() => {});
		}
	}

	/** A clip's level: the element's own up to its full level; above it (a clip raised over 0 dB), through a gain of
	 *  its own, where the browser gives one. Silence is a level of nothing, not the element muted: a muted film's
	 *  sound is put aside by the browser, and the film stumbles when it is heard again at its cut. */
	private sound(slot: Slot, to: number) {
		const el = slot.el;
		slot.level = to;
		if (to > 1 && !slot.boost) {
			try {
				this.audio ??= new AudioContext();
				const gain = this.audio.createGain();
				this.audio.createMediaElementSource(el).connect(gain).connect(this.audio.destination);
				slot.boost = gain;
			} catch {
				/* No gain to give: its full level. */
			}
		}
		if (slot.boost) {
			if (this.audio?.state === 'suspended') this.audio.resume().catch(() => {});
			slot.boost.gain.value = to;
			if (el.volume !== 1) el.volume = 1;
			return;
		}
		if (!levels()) {
			// No level to set (a phone's browser): silent is muted. Heard again outside a tap only where a tap has
			// played this film (the browser pauses any other as it is unmuted): else at the next tap.
			if (to < 0.001 || slot.hushed) {
				if (!el.muted) el.muted = true;
				return;
			}
			if (!el.muted) return;
			if (!slot.unlocked) {
				slot.hushed = true;
				return;
			}
			const playing = !el.paused;
			el.muted = false;
			if (playing && el.paused) this.refused(slot);
			return;
		}
		// Muted by the browser's refusal, its level is as it should be for when it is heard again.
		const volume = Math.min(Math.max(to, slot.hushed ? 0 : WHISPER), 1);
		if (Math.abs(el.volume - volume) <= 0.004 && (volume < 0.001) === (el.volume < 0.001)) return;
		const playing = !el.paused;
		el.volume = volume;
		// Paused by the browser for the level raised (a film it let start at none): on at once, muted.
		if (playing && el.paused) this.refused(slot);
	}
}

/** No sound: a silent picture's. */
const NONE: Sound = { id: '', key: '', of: null, start: 0, end: 0, inS: 0, outS: 0, speed: 1, fadeIn: 0, fadeOut: 0 };
