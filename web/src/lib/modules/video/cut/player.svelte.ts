// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The viewer's player (module `video-editor`; docs/VIDEO.md, "The pages"): the whole timeline played from its
 * clips' previews, as the phone's player plays its composition. One clock says where the timeline is; every clip
 * lying there is a media element kept to it: sought to its own time while paused, and while playing started a
 * moment before its cut (running, unseen and unheard, so the cut shows no gap). The clip on screen plays as a film
 * plays alone, its speed never touched and never sought but where the playhead is moved, and the clock keeps to its
 * picture (`follow`): it stands while that film stalls or has no frame to show. The other clips are nudged faster or
 * slower where they stray from the clock, and sought again only where they stray far. Where a film covers another
 * whose sound is the one heard, the one on screen is the one that covers: the film under it is kept to the clock for
 * its sound, as a sound apart is (`leader`). Each sound is at its clip's
 * level with its piece's own added, through its fades. A clip with no frame to show is asked to play at once and waited for as it plays (a
 * phone's browser loads nothing of a paused film), the viewer keeping its still over it (`showing`); one that can't
 * be had is said (`stuck`).
 *
 * Its sound is mixed in the page (`mixer.ts`) once a tap has let the browser run it: each film through a gain of its
 * own, which is how its level is set (on an iPhone, the only way), into the mix the level meter reads.
 */
import { soundOnly } from '../copies';
import { covers, cue, follow, leading, level, type Sound } from './compose';
import { Mixer } from './mixer';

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
	/** What it is heard at: its clip's own level and mute with the piece's own added (`gain.ts`'s `heard`). */
	edit: { volumeDb: number; muted: boolean } | undefined;
	/** Its picture is seen: the clock waits for its frames. */
	seen: boolean;
	/** When nothing of its picture is seen, seconds of the timeline: a clip over it covers the whole frame, opaque
	 *  (`veils`). Silent too, it rests there: not played, not waited for (a phone decodes few films at once). */
	veiled?: { from: number; to: number }[];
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
/** How far a clip heard under the film on screen (veiled, playing on for its sound) may stray before it is nudged,
 *  seconds, and the steps its speed is then changed by: its picture unseen, only its sound says where it is, against
 *  another film's picture, and a sound left at its own speed is a sound unharmed. Under a film that keeps the page's
 *  time its speed is never touched, as when it led. */
const UNDER = 0.08;
const UNDER_STEP = 0.02;
/** How long the clock waits for the clips under the playhead to start turning over when Play is pressed, ms. */
const START = 400;
/** How long the clock waits for a clip that has no frame, or whose film has stalled, before going on without it
 *  (and saying so): long, a film on a slow line being a film still coming. */
const PATIENCE = 20000;
/** A film is never sent to a time while it is still going to another (`Player.seek`): on a phone's browser a seek
 *  asked over one under way leaves the film at its seek for good, its sound playing and its picture not (the owner's
 *  recording, 2026-12-20: four seeks in 50 ms as the playhead was dragged, then Play). The last place asked waits,
 *  and is asked when the one under way ends.
 *
 *  While the playhead is dragged, a paused film is sent somewhere new this often at most, ms, and roughly (the
 *  nearest frame it can show at once, `fastSeek`, where the browser has it; where it hasn't, each is to the very
 *  frame, and a little oftener, `SCRUB_EXACT`); once the playhead has rested this long, to the very frame. */
const SCRUB = 200;
const SCRUB_EXACT = 80;
const REST = 150;
/** A film playing, with frames to show, still at its seek after this long, or whose time has moved less than a
 *  fifth of this, ms, is wedged: it is loaded afresh (`reload`), sent to its place, and played if it should be. Not
 *  more often than `RELOADS` times in `RELOADS_IN` ms: past that the clock goes on without it. Only one that plays:
 *  a phone's browser ends no seek of a paused film while another plays (the owner's second recording, 2026-12-21:
 *  each clip waiting at its cut was taken for wedged and loaded afresh, a stumble at every cut, and after two the
 *  clock went on without it, the viewer black). */
const WEDGE = 2000;
/** A paused film sent to a place this long ago, ms, and still going there, is played all the same when its time
 *  comes: its seek ends once it plays, and its place is asked then. */
const SEEK_WAIT = 300;
/** The page's frames further apart than this, ms, say the page was away (hidden, or held up): nothing is read of
 *  how long a film has been at anything across it. */
const AWAY = 500;
const RELOADS = 2;
const RELOADS_IN = 15000;
/** Nothing of a film has come yet (a phone's browser loads nothing of a film until it plays, and ends no seek of
 *  one): asked to play, it isn't waited for to end its seek first. */
const unloaded = (el: HTMLMediaElement) => el.buffered.length === 0;
/** How long after a film was asked to play, its time moving and no frame of it told, it is taken for one whose
 *  frames aren't told, ms. */
const UNTOLD = 400;
/** A film waited for and not coming is asked to play once more, after this long, ms. */
const URGE = 400;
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

/** Whether this browser plays the sound of one film at a time: a phone's (iOS) pauses a film that is heard the moment
 *  another that is heard is asked to play, whatever their levels, and the asking holds the page up most of a second
 *  (the owner's second recording: the clip running up to its cut, at next to no level, stopped the one on screen, and
 *  two clips one over the other stopped each other in turn). There, one film is heard (`Player.voice`) and every
 *  other plays muted. Told by the browser's name; and learnt, where a film is paused, unasked, as another is asked
 *  to play. */
let alone: boolean | null = null;
function single(): boolean {
	if (alone === null) {
		const n = typeof navigator === 'undefined' ? null : navigator;
		alone = !!n && (/iPhone|iPad|iPod/.test(n.userAgent) || (/Macintosh/.test(n.userAgent) && n.maxTouchPoints > 1));
	}
	return alone;
}

/** The stretch of `track` veiled at `t`, if any. */
const veil = (track: Track, t: number) => track.veiled?.find((v) => t >= v.from && t < v.to) ?? null;
/** Whether anything of `track` is heard. */
const sounding = (track: Track) => !!track.sound && !!track.edit && !track.edit.muted;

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

type Slot = { id: string; el: HTMLMediaElement; track: Track | null; /** Where it is to be sent once the seek under way ends (or, while the playhead is dragged, once it rests); `rough`: it was last sent roughly, to `roughAt`, and its very frame is owed. */ pending: number | null; rough: boolean; roughAt: number; /** Watches for a seek that never ends; when it was loaded afresh, lately; and where its time was a moment ago, to tell one that creeps. */ guard?: ReturnType<typeof setTimeout>; reloads: number[]; mark: { at: number; ct: number } | null; /** Since when, playing, it has been at a seek with frames to show (the page's time), else 0; and when it was last paused by the player itself. */ seekingSince: number; stopped: number; waitingSince: number | null; gaveUp: boolean; rate: number; first: boolean; /** Its film is turning over. */ rolling: boolean; /** When it was last asked to play (the page's time). */ asked: number; /** A film whose frames are told as they are shown: the last one's own time, and when it was shown (the page's). */ frames: boolean; shown: { media: number; at: number } | null; /** Muted because the browser refused to start its sound without a tap: heard again at the next one. */ hushed?: boolean; /** The level last asked of it. */ level: number; /** A tap has played it: the browser lets its sound come and go from then on. */ unlocked: boolean; /** When its last seek was asked while paused (the page's time); and since when, asked to play, it has waited for a seek under way to somewhere else, else 0. */ soughtAt: number; /** Its film came with no picture (`soundOnly`): nothing of it is ever on show. */ blind: boolean; /** What the debug overlay reads (`Player.debug`): its last media events with their times, how its last `play()` ended, the frames told since Play, and how often it was asked again while waited for (`urge`). */ log: string[]; played: string; told: number; urged: number; /** How far it has strayed from the clock lately, seconds of the timeline, where it is heard under the film on screen (`UNDER`). */ astray: number };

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
	/** A film came with no picture, its sound alone (`soundOnly`: a codec this browser doesn't decode, of which it
	 *  says nothing): the viewer plays another copy of it where there is one. */
	onblind: ((id: string, src: string) => void) | null = null;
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
	/** The sound, mixed in the page, and read by the level meter. */
	readonly mixer = new Mixer();
	/** When Play was last pressed (the page's time), and what the clock stands for, if it does: the debug overlay's. */
	private pressed = 0;
	/** When the playhead was last moved while paused (the page's time), and the wait for it to rest. */
	private shownAt = 0;
	private resting: ReturnType<typeof setTimeout> | undefined;
	private why = '';
	private whyOf = '';
	private leading = '';
	/** Where one film is heard at a time (`single`): the one heard now; the last film asked to play unmuted, and
	 *  when films were lately paused by the browser for it (`crowded`). */
	private voice: Slot | null = null;
	private loud: { slot: Slot; at: number } | null = null;
	private crowds: number[] = [];
	private scened = '';
	/** What the clock stands for, said to the log when it changes (not at each ms more it has waited). */
	private stands(why: string) {
		this.why = why;
		const of = why.replace(/\d+ ms$/, '').replace(/ct=[\d.]+/, '');
		if (of === this.whyOf) return;
		this.whyOf = of;
		this.onsay?.('player', why ? `waits: ${why}` : 'goes on');
	}
	measured: Measured | null = null;

	constructor() {
		this.mixer.onsay = (what) => this.onsay?.('player', `sound: ${what}`);
		// The context runs (a tap woke it): every film on the page is heard through it from now on.
		this.mixer.onstate = (running) => {
			if (running) for (const slot of this.slots.values()) this.mixed(slot);
		};
	}

	/** A film handed to the mix, where it runs, at the level it is to be heard at now. */
	private mixed(slot: Slot) {
		if (this.mixer.has(slot.el)) return;
		const heard = !single() || this.voice === slot;
		if (this.mixer.take(slot.el, heard ? slot.level : 0)) this.note(slot, 'mixed: heard through the page');
	}

	/** What the level meter can read of the sound playing: all of it (`on`); nothing yet, the browser not having let
	 *  the page's sound run (`off`: a tap starts it); or not all, a film being heard that couldn't be mixed
	 *  (`partial`), or no Web Audio here at all (`none`). */
	metering(): 'on' | 'off' | 'partial' | 'none' {
		if (this.mixer.unavailable) return 'none';
		if (!this.mixer.running) return 'off';
		for (const slot of this.slots.values()) {
			const el = slot.el;
			if (!el.paused && !el.muted && slot.level >= 0.001 && !this.mixer.has(el)) return 'partial';
		}
		return 'on';
	}

	/** The clips to keep to the clock, the timeline's length and its rate. */
	scene(tracks: Track[], total: number, fps: number) {
		this.tracks = new Map(tracks.map((t) => [t.id, t]));
		this.total = total;
		this.fps = fps;
		for (const [id, slot] of this.slots) slot.track = this.tracks.get(id) ?? null;
		// What the timeline holds, for the diagnostic log: each clip's place, cut, sound and veils.
		const n = (v: number) => String(Math.round(v * 100) / 100);
		const each = tracks.map((t) => `${t.id.slice(0, 10)} ${n(t.start)}-${n(t.end)} in ${n(t.inS)}${t.speed !== 1 ? ` x${n(t.speed)}` : ''}${sounding(t) ? '' : ' silent'}${t.veiled?.length ? ` veiled ${t.veiled.map((v) => `${n(v.from)}-${n(v.to)}`).join(',')}` : ''}`);
		const said = each.join('; ');
		if (said !== this.scened) {
			this.scened = said;
			// (A few to a line: the log keeps a line's first 300 letters.)
			for (let i = 0; i < Math.max(each.length, 1); i += 5) this.onsay?.('player', `scene ${n(total)} s${each.length > 5 ? ` (${i / 5 + 1})` : ''}: ${each.slice(i, i + 5).join('; ') || 'nothing'}`);
		}
		if (!this.playing) this.settle();
	}

	/** A clip's element left the page. */
	detach(id: string, el: HTMLMediaElement) {
		el.pause();
		this.mixer.drop(el);
		clearTimeout(this.slots.get(id)?.guard);
		if (this.voice?.el === el) this.voice = null;
		if (this.loud?.slot.el === el) this.loud = null;
		if (this.slots.get(id)?.el === el) {
			this.slots.delete(id);
			this.show1(id, false);
		}
	}

	/** A clip's element, once it is on the page. */
	attach(id: string, el: HTMLMediaElement) {
		const had = this.slots.get(id);
		if (had?.el === el) return;
		const slot: Slot = { id, astray: 0, blind: false, level: 0, unlocked: false, soughtAt: 0, rough: false, roughAt: 0, reloads: [], mark: null, seekingSince: 0, stopped: 0, log: [], played: '', told: 0, urged: 0, el, track: this.tracks.get(id) ?? null, pending: null, waitingSince: null, gaveUp: false, rate: 1, first: true, rolling: false, asked: 0, frames: 'requestVideoFrameCallback' in el, shown: null };
		this.slots.set(id, slot);
		el.preservesPitch = true;
		el.addEventListener('seeked', () => {
			// What was shown before a seek says nothing of where the picture is now.
			slot.shown = null;
			slot.mark = null;
			clearTimeout(slot.guard);
			if (slot.pending !== null) this.land(slot);
		});
		el.addEventListener('error', () => (slot.gaveUp = true));
		// Its film was changed for another copy of it (the device's, once whole; `clipstore.ts`): put at its time again.
		el.addEventListener('loadedmetadata', () => {
			slot.gaveUp = false;
			// (Loaded afresh for a wedge, while it plays: to its place; `keep` plays it, being paused.)
			if (!this.playing) this.place(slot, this.now);
			else if (slot.pending !== null) this.land(slot);
		});
		// A film that came with its sound and no picture: said, once (the viewer has another copy played, or says so).
		// Nothing of it is on show, and its still stays over it.
		if ('videoWidth' in el) {
			el.addEventListener('emptied', () => (slot.blind = false));
			for (const come of ['loadeddata', 'playing'])
				el.addEventListener(come, () => {
					if (slot.blind || !soundOnly(el as HTMLVideoElement)) return;
					slot.blind = true;
					this.show1(id, false);
					this.note(slot, 'no picture: this browser plays its sound alone');
					this.onblind?.(id, el.currentSrc);
				});
		}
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
		// (How long it has been at anything is counted afresh.)
		for (const turn of ['pause', 'play', 'waiting', 'seeking', 'emptied']) el.addEventListener(turn, () => (slot.mark = null));
		el.addEventListener('pause', () => this.crowded(slot));
		if (slot.frames) this.watch(id, slot);
		this.mixed(slot);
		this.place(slot, this.now);
	}

	/** A film stopped by the player itself (not by the browser: `crowded`), and silent in the mix. */
	private halt(slot: Slot) {
		slot.stopped = performance.now();
		slot.el.pause();
		// Silent in the mix until it plays again, when its level comes up from nothing (no click; nor, in WebKit, the
		// end of what it was playing heard again at the level it had).
		this.mixer.gain(slot.el, 0);
	}

	/** A film was paused. By the browser, as it played heard, a moment after another that is heard was asked to play,
	 *  and twice: this browser plays the sound of one film at a time (`single`), learnt here where its name didn't
	 *  say so. */
	private crowded(slot: Slot) {
		const now = performance.now();
		if (alone || !this.playing || slot.el.ended || slot.el.muted || slot.hushed || now - slot.stopped < 250) return;
		if (typeof document !== 'undefined' && document.hidden) return;
		if (!this.loud || this.loud.slot === slot || now - this.loud.at > 1500) return;
		this.crowds = this.crowds.filter((at) => now - at < 4000);
		this.crowds.push(now);
		if (this.crowds.length < 2) return;
		alone = true;
		this.onsay?.('player', 'one film heard at a time here: the others play muted');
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
			// (Not a frame of where it was before a place it is still to be sent to.)
			if (this.playing && !video.paused && !video.seeking && slot.pending === null) this.show1(id, true);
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
		// (The page's sound too: a browser lets it run only from a tap.)
		this.mixer.wake();
		for (const slot of this.slots.values()) {
			const el = slot.el;
			if (slot.hushed) {
				slot.hushed = false;
				// Where a film is silenced by muting it, one that is silent now stays so; where one film is heard at a
				// time, every one but that.
				if (single() ? this.voice === slot && slot.level >= 0.001 : levels() || slot.level >= 0.001) el.muted = false;
				if (!el.paused) this.ask(slot).catch(() => {});
			}
			// (Not one going to a place: played and paused over its seek, a phone's browser may leave it there. The next tap.)
			if (slot.unlocked || el.error || el.seeking || slot.pending !== null) continue;
			// (Nor, where one film is heard at a time, as the timeline plays: played for the tap, it would stop the one
			// heard.)
			if (single() && this.playing) continue;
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
			this.halt(slot);
			el.muted = muted;
		}
	}

	/** A film asked to play; how that ended is kept for the debug overlay. */
	private ask(slot: Slot): Promise<void> {
		slot.played = 'asked';
		if (!slot.el.muted) this.loud = { slot, at: performance.now() };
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

	/** A film the clock has waited for `waited` ms, playing and not coming, is asked to play once more. */
	private urge(slot: Slot, waited: number) {
		if (slot.urged || waited < URGE || slot.el.error || slot.el.seeking) return;
		slot.urged = 1;
		this.note(slot, 'urged: play');
		this.ask(slot).catch(() => {});
	}

	/** The one place a film is sent to a time. Never while it is going to another: `at` then waits (`pending`), and
	 *  is asked when the seek under way ends (`land`). `rough`: to the nearest frame the browser can show at once,
	 *  where it can, its very frame owed. Whether it was sent now. */
	private seek(slot: Slot, at: number, why: string, rough = false): boolean {
		const el = slot.el;
		if (el.seeking) {
			if (slot.pending === null) this.note(slot, `to ${at.toFixed(2)} once its seek ends (${why})`);
			slot.pending = at;
			return false;
		}
		slot.pending = null;
		if (!slot.rough && Math.abs(el.currentTime - at) <= 0.001) return true;
		slot.soughtAt = performance.now();
		slot.shown = null;
		slot.mark = null;
		slot.astray = 0;
		const fast = rough && typeof el.fastSeek === 'function';
		if (fast) {
			el.fastSeek(at);
			slot.rough = true;
			slot.roughAt = at;
			slot.pending = at;
		} else {
			el.currentTime = at;
			slot.rough = false;
		}
		// (A drag's every step is one line of the log.)
		if (rough) this.onsay?.('film', `${slot.id.slice(0, 10)} sought ${fast ? 'roughly ' : ''}to ${at.toFixed(2)} (${why})`, `seek:${slot.id}`);
		else this.note(slot, `sought to ${at.toFixed(2)} (${why})`);
		this.watchSeek(slot);
		return true;
	}

	/** The seek under way ended (or the film was loaded afresh): the place that waited is asked. While the playhead
	 *  is dragged, as `step` says. */
	private land(slot: Slot) {
		if (slot.pending === null) return;
		if (!this.playing) return this.step(slot);
		// (One that plays already, asked to over its seek: to where the clock is by now.)
		const track = slot.track;
		const on = track && !slot.el.paused && this.now >= track.start - PREROLL && this.now < track.end;
		const to = on ? Math.min(cue(track, this.now).at, Math.max(track.outS, track.inS)) : slot.pending;
		// (About there already: it is nudged the rest of the way, as any that strays a little.)
		if (on && !slot.rough && Math.abs(slot.el.currentTime - to) <= 0.1 * track.speed) slot.pending = null;
		else this.seek(slot, to, 'the place that waited');
	}

	/** A paused film on its way to `pending`: sent there now, unless it is going somewhere, or the playhead is being
	 *  dragged and it was sent somewhere a moment ago (the playhead resting, it is sent to the very frame). */
	private step(slot: Slot) {
		if (slot.pending === null || slot.el.seeking) return;
		const now = performance.now();
		if (now - this.shownAt >= REST) {
			this.seek(slot, slot.pending, 'the playhead rests');
			return;
		}
		const fast = typeof slot.el.fastSeek === 'function';
		if (now - slot.soughtAt < (fast ? SCRUB : SCRUB_EXACT) || (slot.rough && slot.roughAt === slot.pending)) return;
		this.seek(slot, slot.pending, 'the playhead dragged', true);
	}

	/** A seek just asked is watched while a place waits for it: ended with nothing said of it, that place is asked.
	 *  (One that never ends is not this watch's: a paused film's may not, on a phone, until it plays; one that
	 *  plays is seen to by `wedged`.) */
	private watchSeek(slot: Slot) {
		clearTimeout(slot.guard);
		slot.guard = setTimeout(() => {
			if (this.slots.get(slot.id) !== slot || slot.pending === null) return;
			if (!slot.el.seeking) this.land(slot);
			else this.watchSeek(slot);
		}, 400);
	}

	/** A film that plays, with frames to show, at its seek for `WEDGE` on end is wedged: loaded afresh. */
	private wedged(slot: Slot, page: number) {
		const el = slot.el;
		if (el.paused || !el.seeking || el.readyState < 3 || el.error) {
			slot.seekingSince = 0;
			return;
		}
		slot.seekingSince ||= page;
		if (page - slot.seekingSince < WEDGE) return;
		slot.seekingSince = 0;
		this.reload(slot, `at its seek ${Math.round(WEDGE)} ms as it plays`);
	}

	/** Where one film is heard at a time: the one heard at `t`, the loudest lying there; every other is muted before
	 *  it is heard. */
	private choose(t: number) {
		if (!single()) return;
		let best: Slot | null = null;
		let most = 0.001;
		for (const slot of this.slots.values()) {
			const track = slot.track;
			if (!track || slot.el.error || t < track.start || t >= track.end) continue;
			const at = level(track.sound ?? NONE, t, track.edit);
			if (at > most || (at === most && best === null)) [best, most] = [slot, at];
		}
		if (best === this.voice) return;
		this.voice = best;
		this.onsay?.('player', `heard: ${best ? best.id.slice(0, 10) : 'none'} at t=${t.toFixed(2)}`);
		for (const slot of this.slots.values()) if (slot !== best && !slot.el.muted) slot.el.muted = true;
	}

	/** A wedged film loaded afresh: the same film, from nothing, then sent to its place (`loadedmetadata`), and
	 *  played if it should be (`keep`, which finds it paused). */
	private reload(slot: Slot, why: string) {
		const { el, track } = slot;
		const now = performance.now();
		slot.reloads = slot.reloads.filter((at) => now - at < RELOADS_IN);
		if (slot.reloads.length >= RELOADS) {
			if (!slot.gaveUp) this.note(slot, `wedged again (${why}): given up`);
			slot.gaveUp = true;
			return;
		}
		slot.reloads.push(now);
		const to = this.playing && track ? cue(track, this.now).at : (slot.pending ?? el.currentTime);
		this.note(slot, `wedged (${why}): loaded afresh, to ${to.toFixed(2)}`);
		clearTimeout(slot.guard);
		slot.pending = to;
		slot.rough = false;
		slot.shown = null;
		slot.mark = null;
		slot.rolling = false;
		el.load();
	}

	/** What the debug overlay shows (`?debug=1` on the timeline's page): the player's state, and each film's. `kind`
	 *  says where a film comes from, by its id. */
	debug(kind: (id: string, src: string) => string = (_, src) => (src.startsWith('blob:') ? 'blob' : src ? 'server' : 'none')): string[] {
		const t = this.now;
		const lead = this.playing ? this.leader(t) : null;
		const n = (v: number) => (Number.isFinite(v) ? v.toFixed(2) : String(v));
		const out = [
			`${this.playing ? 'PLAYING' : 'paused'} t=${n(t)}/${n(this.total)}${this.starting ? ' starting' : ''}${this.lacking ? ' lacking' : ''}${this.frozen ? ' frozen' : ''}${this.waiting ? ' WAITING' : ''}${this.stuck ? ' STUCK' : ''} lead=${lead?.slot.id ?? '-'} levels=${levels()} mix=${this.metering()} +${Math.round(performance.now() - this.pressed)}ms`,
			`why: ${this.why || '-'}`
		];
		for (const slot of this.slots.values()) {
			const { el, track } = slot;
			const want = track ? (covers(track, t, this.fps) ? cue(track, t).at : track.inS) : NaN;
			const on = track && covers(track, t, this.fps) ? '*' : ' ';
			out.push(
				`${on}${slot.id.slice(0, 10)} ${kind(slot.id, el.currentSrc)} rs${el.readyState} ns${el.networkState}${el.paused ? ' paused' : ' PLAY'}${el.seeking ? ' SEEKING' : ''}${el.ended ? ' ended' : ''} ct=${n(el.currentTime)} want=${n(want)} dur=${n(el.duration)}${'videoWidth' in el ? ` pic=${(el as HTMLVideoElement).videoWidth}x${(el as HTMLVideoElement).videoHeight}` : ''} buf=${el.buffered.length ? `${n(el.buffered.start(0))}-${n(el.buffered.end(el.buffered.length - 1))}` : '-'}`,
				`   ${el.muted ? 'MUTED' : 'sound'}${this.mixer.has(el) ? ' mixed' : ''} level=${n(slot.level)} vol=${n(el.volume)} rate=${n(el.playbackRate)} err=${el.error ? el.error.code : '-'} play()=${slot.played || '-'} rvfc=${slot.frames ? slot.told : `off(${slot.told})`}${slot.rolling ? ' rolling' : ''}${slot.gaveUp ? ' GAVEUP' : ''}${slot.hushed ? ' hushed' : ''}${slot.unlocked ? ' unlocked' : ''} urged=${slot.urged}${slot.pending !== null ? ` pending=${n(slot.pending)}` : ''}${slot.rough ? ' rough' : ''}${slot.reloads.length ? ` reloads=${slot.reloads.length}` : ''}`,
				`   ${slot.log.slice(-8).join(' ')}`
			);
		}
		return out;
	}

	private show1(id: string, on: boolean) {
		if (on && this.slots.get(id)?.blind) return;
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
			slot.mark = null;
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
		for (const slot of this.slots.values()) this.halt(slot);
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
		// The playhead moved: each film on its way there, roughly while it is dragged, to its very frame once it rests.
		this.shownAt = performance.now();
		this.settle();
		clearTimeout(this.resting);
		this.resting = setTimeout(() => {
			if (!this.playing) for (const slot of this.slots.values()) this.step(slot);
		}, REST + 10);
	}

	destroy() {
		this.pause();
		clearTimeout(this.resting);
		for (const slot of this.slots.values()) clearTimeout(slot.guard);
		this.slots.clear();
		this.mixer.close();
	}

	private settle() {
		for (const slot of this.slots.values()) this.place(slot, this.now);
	}

	/** A paused clip at its own time for `time` on the timeline (its first frame where its time hasn't come). */
	private place(slot: Slot, time: number) {
		const track = slot.track;
		if (!track || this.playing) return;
		if (!slot.el.paused) this.halt(slot);
		// One far from its time is left as it is (it is on the page for the tap to play it, `unhush`): its seek would
		// take the decoder and the line from the ones at the playhead.
		if (time < track.start - AHEAD) return;
		this.seekTo(slot, covers(track, time, this.fps) ? cue(track, time).at : track.inS);
	}

	/** A paused film to be at `at`: one seek at a time, the last place asked winning (the phone's `seek`). */
	private seekTo(slot: Slot, at: number) {
		if (!slot.rough && !slot.el.seeking && Math.abs(slot.el.currentTime - at) <= 0.001) {
			slot.pending = null;
			return;
		}
		slot.pending = at;
		this.step(slot);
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
		// (A seek ended with nothing said of it: the place that waited is asked now.)
		for (const slot of this.slots.values()) {
			if (slot.pending !== null && !slot.el.seeking) this.land(slot);
			if (since > AWAY) {
				slot.seekingSince = 0;
				slot.mark = null;
			} else this.wedged(slot, page);
		}
		let t = this.clock(page);
		this.choose(t);
		if (this.starting) {
			let turning = true;
			for (const slot of this.slots.values()) {
				this.keep(slot, t);
				if (slot.track && !slot.gaveUp && covers(slot.track, t, this.fps) && !this.rests(slot.track, t) && !slot.rolling && !slot.el.ended) turning = false;
			}
			this.stands(turning ? '' : 'starting: a film under the playhead is not turning over yet');
			if (!turning && page - this.starting < START) return;
			this.starting = 0;
			// The clips began turning over at their own moments, a little before now: the clock takes up where the
			// picture is.
			// (The pictures seen: one playing under another says where it is only where no other does.)
			let ahead: number[] = [];
			const under: number[] = [];
			for (const slot of this.slots.values()) {
				const track = slot.track;
				if (!track?.seen || !slot.rolling || !covers(track, t, this.fps)) continue;
				// Where its picture is now: its last frame shown and the time since, or what it says.
				const at = slot.shown ? slot.shown.media + (Math.max(page - slot.shown.at, 0) / 1000) * track.speed : slot.el.currentTime;
				(veil(track, t) ? under : ahead).push((at - cue(track, t).at) / track.speed);
			}
			if (!ahead.length) ahead = under;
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
			// (One nothing is seen of is not waited for.)
			if (!track?.seen || !covers(track, t, this.fps) || veil(track, t)) {
				slot.waitingSince = null;
				continue;
			}
			if (slot.gaveUp) {
				stuck = true;
				slot.waitingSince = null;
				continue;
			}
			// (One still to be sent to its place has no frame of it.)
			if (slot.pending === null && (slot.el.readyState >= 3 || (slot.el.readyState >= 2 && !slot.el.seeking))) {
				slot.waitingSince = null;
				continue;
			}
			m?.gaps.push({ at: t, id });
			slot.waitingSince ??= page;
			this.stands(`no frame: ${id.slice(0, 10)} rs${slot.el.readyState}${slot.el.seeking ? ' seeking' : ''}${slot.el.paused ? ' paused' : ''}${slot.pending !== null ? ' its place waits' : ''}, waited ${Math.round(page - slot.waitingSince)} ms`);
			this.urge(slot, page - slot.waitingSince);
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
				else if (!slot.el.paused) this.halt(slot);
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
		else this.held = 0;
		this.frozen = this.held !== 0 && page - this.held > STALL;
		if (lead && this.frozen) {
			this.stands(`picture not moving: ${lead.slot.id.slice(0, 10)} ct=${lead.slot.el.currentTime.toFixed(2)}${lead.slot.el.paused ? ' paused' : ''}${lead.slot.el.seeking ? ' seeking' : ''}, held ${Math.round(page - this.held)} ms`);
			this.urge(lead.slot, page - this.held);
		} else this.stands('');
		// A film playing with frames to show whose time creeps is wedged: loaded afresh.
		if (lead && !lead.slot.el.paused && !lead.slot.el.seeking && lead.slot.el.readyState >= 3 && !lead.slot.gaveUp) {
			const { slot, track } = lead;
			const ct = slot.el.currentTime;
			slot.mark ??= { at: page, ct };
			if (page - slot.mark.at >= WEDGE) {
				if (ct - slot.mark.ct < 0.2 * ((page - slot.mark.at) / 1000) * track.speed) this.reload(slot, `its time crept ${(ct - slot.mark.ct).toFixed(2)} s in ${Math.round(page - slot.mark.at)} ms`);
				slot.mark = { at: page, ct };
			}
		} else if (lead) lead.slot.mark = null;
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
			for (const slot of this.slots.values()) this.halt(slot);
			this.now = this.total;
			this.ontime(this.total);
			this.onended();
			return;
		}
		this.now = t;
		this.ontime(t);
	};

	/** The clip the clock follows at `t`, the one on screen: seen under the playhead, past its cut, with more of its
	 *  film to play; one of which something is seen before one veiled there, then the one heard, then the earliest
	 *  (`leading`); none in a gap. It leads whether or not its film is turning over: while it stalls or starts, the
	 *  clock stands for it.
	 *
	 *  A clip veiled by the film over it never leads while that film can: playing on under it for its sound (on a
	 *  phone the one film heard, the film over it muted), it is not the one on screen. It led once, being the one
	 *  heard (the owner's recording, 2026-12-25, a storyline clip under a clip on the lane above for nine seconds):
	 *  the film on screen was then the one kept to the clock, its speed changed many times a second and held at the
	 *  most allowed, falling behind all the same (a phone decoding two films), and sought as it played, each seek
	 *  leaving it behind again and putting its still over it: the picture stuttered and jumped until the clip under
	 *  it was alone again. The film on screen now plays as a film plays alone; the one under it is nudged and, far
	 *  off, sought, unseen, as a sound apart is. Where the film on screen stalls the clock stands with it and, after
	 *  a moment, the sound waits too (`frozen`), as a clip's own sound does when its film stalls: a clock kept to the
	 *  sound would run on past the picture, and the picture be sought after it on screen, which is the fault. */
	private leader(t: number): { slot: Slot; track: Track } | null {
		const able: { slot: Slot; track: Track; start: number; sound: Sound | null; veiled: Track['veiled'] }[] = [];
		for (const slot of this.slots.values()) {
			const track = slot.track;
			const el = slot.el;
			if (!track?.seen || slot.gaveUp || !covers(track, t, this.fps) || t < track.start || this.rests(track, t)) continue;
			// At its film's end its last frame is held: nothing to follow.
			if (el.ended || (Number.isFinite(el.duration) && track.inS + (t - track.start) * track.speed >= el.duration - 0.04)) continue;
			able.push({ slot, track, start: track.start, sound: track.sound, veiled: track.veiled });
		}
		return leading(able, t);
	}

	/** Whether a clip rests at `t`: nothing of it seen (`Track.veiled`) nor heard, and not about to be seen again. */
	private rests(track: Track, t: number): boolean {
		if (!track.seen || sounding(track)) return false;
		const v = veil(track, t);
		return !!v && (t < v.to - 2 * PREROLL || v.to >= track.end);
	}

	/** A playing clip kept to the clock at `t`. The one the clock follows (`leads`) runs at its own rate, and is
	 *  sought only where the playhead was moved away from it (`far`). */
	private keep(slot: Slot, t: number, leads: 'no' | 'near' | 'far' = 'no') {
		const { el, track } = slot;
		if (!track) return;
		if (t >= track.end || t < track.start - PREROLL) {
			if (!el.paused) this.halt(slot);
			// Waiting for its time where it will start running from (`from`, below).
			const from = Math.min(Math.max(track.inS - PREROLL * track.speed, 0) + this.latency * track.speed, Math.max(track.outS, track.inS));
			if (t < track.start && t >= track.start - AHEAD && !el.seeking && Math.abs(el.currentTime - from) > 0.02) this.seek(slot, from, 'before its cut');
			return;
		}
		// Nothing of it is seen or heard here: it rests, and starts running a moment before it is seen again.
		if (this.rests(track, t)) {
			if (!el.paused) {
				this.note(slot, 'rests: nothing of it is seen');
				this.halt(slot);
			}
			return;
		}
		// Before its cut it runs unheard and unseen.
		const early = t < track.start;
		// (Where a film is silenced by muting it, one started by the tap keeps its sound as it starts: unmuted a
		// moment later, outside the tap, the browser might refuse it.)
		this.sound(slot, early || (this.starting && levels() && !single()) ? 0 : level(track.sound ?? NONE, t, track.edit));
		// The clock stands for the film on screen: the others wait with it.
		if (this.frozen && leads === 'no') {
			if (!el.paused) this.halt(slot);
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
			// (So too one about to be seen again from under another, `rests`.)
			const under = track.seen && !!veil(track, t);
			const unseen = early || under;
			const from = unseen && !this.starting ? Math.min(want + this.latency * track.speed, Math.max(track.outS, track.inS)) : want;
			// The one the clock follows, started again as it plays (after a wait): from where it stands, the clock
			// keeping to it; a seek there would only stall it again. Elsewhere, it is sent to its place; going
			// somewhere still (a drag's seek), its place waits for that seek to end, and it is not played until it has
			// (played on from wherever that seek left it, the first frame showed later at each play: the owner's
			// report), unless nothing of it has come: a phone's browser ends no seek of a film it hasn't played.
			// One whose seek has gone on a while is played over it all the same: a phone's browser ends no seek of a
			// paused film while another plays, and the clip waiting at its cut never came (taken for wedged, it was
			// loaded afresh at every cut: the owner's second recording). Its place is asked once that seek ends (`land`).
			// (Where it waited for its cut is where it starts from, give or take a page frame.)
			// One heard under the film on screen, stopped as the clock stood for that film, goes on from where it stands
			// too, and is nudged the rest of the way: sought back the little it ran on, its sound would say again what
			// it had just said.
			const loose = !this.starting && (leads === 'near' || (under && !early && sounding(track)));
			if (slot.rough || Math.abs(el.currentTime - from) > (loose ? SEEK : early && !this.starting ? 0.05 * track.speed : 0.02)) {
				if (!this.seek(slot, from, 'to play') && !unloaded(el) && performance.now() - slot.soughtAt < SEEK_WAIT) return;
			} else if (slot.pending !== null) {
				// Going there already.
				slot.pending = null;
			}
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
				this.seek(slot, want, 'the playhead moved');
				this.show1(slot.id, false);
				if (this.measured) this.measured.seeks++;
			}
			this.rate(slot, track.speed);
			return;
		}
		// How far it has strayed, in the timeline's seconds: sought where far, else nudged back.
		const drift = (el.currentTime - want) / track.speed;
		if (Math.abs(drift) > SEEK) {
			// (Its film stays on show as it goes: a moment off, where its still would be of where playing began. Each
			// such seek of a film on screen put that still over it and took it away again.)
			this.seek(slot, want, `strayed ${drift.toFixed(2)}`);
			if (this.measured) this.measured.seeks++;
			return;
		}
		// One heard under the film on screen: left alone a little way off, and brought back from past that, by how far
		// it has been lately (a frame's reading is rough), in steps, each kept until it is a whole step out: its speed
		// changes a few times in all, not at every frame.
		if (veil(track, t) && sounding(track)) {
			slot.astray += (drift - slot.astray) * 0.1;
			const past = Math.sign(slot.astray) * Math.max(Math.abs(slot.astray) - UNDER, 0);
			const by = Math.min(Math.max(past * GAIN, -MOST), MOST);
			const had = 1 - slot.rate / track.speed;
			this.rate(slot, track.speed * (1 - (by !== 0 && Math.abs(by - had) < UNDER_STEP - 1e-6 ? had : Math.round(by / UNDER_STEP) * UNDER_STEP)));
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

	/** A clip's level: through its gain in the page's mix, where it is mixed (`mixer.ts`); else the element's own,
	 *  up to its full level. Silence is a level of nothing, not the element muted: a muted film's sound is put aside
	 *  by the browser, and the film stumbles when it is heard again at its cut. */
	private sound(slot: Slot, to: number) {
		const el = slot.el;
		slot.level = to;
		const mixed = this.mixer.has(el);
		if (single()) {
			// One film is heard at a time here: this one if it is the one (`choose`), else it plays muted (heard, it
			// would stop the one that is). Unmuted outside a tap, the browser may pause it: then it plays on muted
			// until the next tap. Mixed, its gain is its level (an iPhone sets no film's own), nothing where it isn't
			// the one heard.
			if (mixed) this.mixer.gain(el, this.voice === slot ? to : 0);
			else if (levels()) {
				const volume = Math.min(Math.max(to, WHISPER), 1);
				if (Math.abs(el.volume - volume) > 0.004) el.volume = volume;
			}
			if (this.voice !== slot || to < 0.001 || slot.hushed) {
				if (!el.muted) el.muted = true;
				return;
			}
			if (!el.muted) return;
			const playing = !el.paused;
			el.muted = false;
			if (playing && el.paused) this.refused(slot);
			return;
		}
		if (mixed) {
			// Its level is its gain's, the element itself at full and never muted but where the browser refused its
			// sound (until the next tap, `unhush`).
			this.mixer.gain(el, to);
			if (!el.muted || slot.hushed) return;
			const playing = !el.paused;
			el.muted = false;
			if (playing && el.paused) this.refused(slot);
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
const NONE: Sound = { id: '', key: '', of: null, start: 0, end: 0, inS: 0, outS: 0, speed: 1, fadeIn: 0, fadeOut: 0, level: { volumeDb: 0, muted: false } };
