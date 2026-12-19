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
 * level through its fades.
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
/** How long the clock waits for a clip that has no frame, or whose film has stalled, before going on without it. */
const PATIENCE = 4000;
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

type Slot = { el: HTMLMediaElement; track: Track | null; pending: number | null; waitingSince: number | null; gaveUp: boolean; rate: number; first: boolean; /** Its film is turning over. */ rolling: boolean; /** When it was last asked to play (the page's time). */ asked: number; /** A film whose frames are told as they are shown: the last one's own time, and when it was shown (the page's). */ frames: boolean; shown: { media: number; at: number } | null; boost?: GainNode; /** Muted because the browser refused to start its sound without a tap: heard again at the next one. */ hushed?: boolean };

export class Player {
	/** Where the timeline is, seconds: the clock's while playing, else where it was last shown. */
	now = $state(0);
	/** Waiting for a clip under the playhead to have a frame. */
	waiting = $state(false);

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
		if (this.slots.get(id)?.el === el) this.slots.delete(id);
	}

	/** A clip's element, once it is on the page. */
	attach(id: string, el: HTMLMediaElement) {
		const had = this.slots.get(id);
		if (had?.el === el) return;
		const slot: Slot = { el, track: this.tracks.get(id) ?? null, pending: null, waitingSince: null, gaveUp: false, rate: 1, first: true, rolling: false, asked: 0, frames: 'requestVideoFrameCallback' in el, shown: null };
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
		// A sound, or a film in a browser that doesn't tell its frames: turning over once it says it plays.
		el.addEventListener('playing', () => !slot.frames && this.turning(slot, performance.now()));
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
			slot.shown = video.seeking ? null : { media: frame.mediaTime, at: frame.expectedDisplayTime };
			// One the clock went on without (it had stalled too long) is followed again once its frames come.
			if (slot.gaveUp && !video.paused && !video.error) slot.gaveUp = false;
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
	 *  any tap or key on the page), where the browser allows it; one playing is asked to play again, unmuted. */
	unhush() {
		for (const slot of this.slots.values()) {
			if (!slot.hushed) continue;
			slot.hushed = false;
			slot.el.muted = false;
			if (!slot.el.paused) slot.el.play().catch(() => {});
		}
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
		this.unhush();
		this.playing = true;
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
			slot.first = true;
		}
		cancelAnimationFrame(this.raf);
		this.raf = requestAnimationFrame(this.tick);
		this.tick(this.p0);
	}

	pause() {
		if (!this.playing) return;
		this.playing = false;
		this.waiting = false;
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
		this.seekTo(slot, covers(track, time, this.fps) ? cue(track, time).at : track.inS);
	}

	/** One seek at a time, the last asked winning (the phone's `seek`). */
	private seekTo(slot: Slot, at: number) {
		const el = slot.el;
		if (el.seeking) {
			slot.pending = at;
			return;
		}
		slot.pending = null;
		if (Math.abs(el.currentTime - at) > 0.001) el.currentTime = at;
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
		let lacking = false;
		for (const [id, slot] of this.slots) {
			const track = slot.track;
			if (!track?.seen || slot.gaveUp || !covers(track, t, this.fps)) {
				slot.waitingSince = null;
				continue;
			}
			if (slot.el.readyState >= 3 || (slot.el.readyState >= 2 && !slot.el.seeking)) {
				slot.waitingSince = null;
				continue;
			}
			m?.gaps.push({ at: t, id });
			slot.waitingSince ??= page;
			if (page - slot.waitingSince > PATIENCE) slot.gaveUp = true;
			else lacking = true;
		}
		if (lacking !== this.lacking) {
			this.lacking = lacking;
			if (lacking && m) m.waits++;
			if (lacking) for (const slot of this.slots.values()) slot.el.pause();
		}
		if (this.lacking) {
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
		if (lead && this.held && page - this.held > PATIENCE) {
			lead.slot.gaveUp = true;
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
			if (t < track.start && !el.seeking && Math.abs(el.currentTime - from) > 0.02) el.currentTime = from;
			return;
		}
		// Before its cut it runs unheard and unseen.
		const early = t < track.start;
		this.sound(slot, early || this.starting ? 0 : level(track.sound ?? NONE, t, track.edit));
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
			// A seek still under way (the pause's own, a scrub's) is waited for: started over it, a browser played on
			// from wherever that seek left the film, so the first frame showed later at each play (the owner's report).
			if (el.seeking) return;
			// Started before its cut, it is put where it will be once it turns over, so it needs no catching up.
			const from = early && !this.starting ? Math.min(want + this.latency * track.speed, Math.max(track.outS, track.inS)) : want;
			// The one the clock follows, started again as it plays (after a wait): from where it stands, the clock
			// keeping to it; a seek there would only stall it again.
			if (Math.abs(el.currentTime - from) > (leads === 'near' && !this.starting ? SEEK : 0.02)) {
				el.currentTime = from;
				slot.shown = null;
			}
			this.rate(slot, track.speed);
			slot.asked = performance.now();
			el.play().catch((e: unknown) => {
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
		if (leads !== 'no') {
			// The playhead moved away from it (a scrub as it plays, its cut changed): the one seek it is given.
			if (leads === 'far') {
				el.currentTime = want;
				slot.shown = null;
				if (this.measured) this.measured.seeks++;
			}
			this.rate(slot, track.speed);
			return;
		}
		// How far it has strayed, in the timeline's seconds: sought where far, else nudged back.
		const drift = (el.currentTime - want) / track.speed;
		if (Math.abs(drift) > SEEK) {
			el.currentTime = want;
			slot.shown = null;
			if (this.measured) this.measured.seeks++;
			return;
		}
		this.rate(slot, Math.abs(drift) > NUDGE ? track.speed * (1 - Math.min(Math.max(drift * GAIN, -MOST), MOST)) : track.speed);
	}

	/** The browser refused a film's sound (no tap started it): it plays on muted, until the next tap (`unhush`). */
	private refused(slot: Slot) {
		slot.el.muted = true;
		slot.hushed = true;
		slot.el.play().catch(() => {});
	}

	private rate(slot: Slot, to: number) {
		if (Math.abs(to - slot.rate) <= 0.002 && Math.abs(slot.el.playbackRate - to) <= 0.002) return;
		slot.rate = to;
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
			if (playing && el.paused) el.play().catch(() => {});
		}
	}

	/** A clip's level: the element's own up to its full level; above it (a clip raised over 0 dB), through a gain of
	 *  its own, where the browser gives one. Silence is a level of nothing, not the element muted: a muted film's
	 *  sound is put aside by the browser, and the film stumbles when it is heard again at its cut. */
	private sound(slot: Slot, to: number) {
		const el = slot.el;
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
