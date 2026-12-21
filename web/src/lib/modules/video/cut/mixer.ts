// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline's sound, mixed in the page (module `video-editor`): every film and sound the player plays goes through
 * one Web Audio context, each through a gain of its own (its clip's level through its fades, `player.svelte.ts`),
 * into one mix that is heard, and that the level meter reads (`LevelMeter.svelte`, `meter.ts`): split into its left
 * and right, each read by an analyser.
 *
 * A film handed to the context is heard only through it, for as long as it is on the page. So a film is handed over
 * only once the context runs: a browser starts one suspended until a tap (iPhone Safari, Chromium), and a film
 * handed to one that never ran would be silent. The context is woken by each tap (`wake`, from the player's
 * `unhush`). A film this can't take (a browser with no Web Audio, one the context refused, or a film from another
 * site with no leave to read it, whose sound would come through as silence) plays as before, heard as it is and not
 * measured: the meter says so (`unmeasured`).
 *
 * This is also the only way to set a film's level on an iPhone, where a film's `volume` can't be changed.
 */

import { peakOf } from './meter';

/** A film or sound handed to the context: its own gain, into the mix. */
type Strip = { source: MediaElementAudioSourceNode; gain: GainNode; /** The gain last asked of it. */ target: number };

/** How many samples each analyser reads at a time: about 43 ms at 48 kHz, as long as a page frame or two. */
const WINDOW = 2048;
/** A stretch the same as it was this long ago, ms, is old: nothing new came. */
const STALE = 150;

export class Mixer {
	private context: AudioContext | null = null;
	private mix: GainNode | null = null;
	private left: AnalyserNode | null = null;
	private right: AnalyserNode | null = null;
	private buffer = new Float32Array(WINDOW);
	/** Each side's last stretch read: a few of its samples summed (the same again says nothing new came), when it
	 *  came, and its peak. */
	private last = [0, 1].map(() => ({ mark: NaN, at: 0, peak: 0 }));
	private strips = new Map<HTMLMediaElement, Strip>();
	/** Films that can't be handed over, and why: kept so they aren't tried again. */
	private refused = new Map<HTMLMediaElement, string>();
	/** No Web Audio here at all, or the context couldn't be made; or the page's address asks for none (`?mix=off`:
	 *  every film heard as it is, as before the mix, to tell whether the mix is what changed something). */
	private none = typeof location !== 'undefined' && new URLSearchParams(location.search).get('mix') === 'off';
	/** Said when the context starts or stops running (the player hands its films over then). */
	onstate: ((running: boolean) => void) | null = null;
	/** What the mixer did, for the diagnostic log. */
	onsay: ((what: string) => void) | null = null;

	/** The context, made where it isn't yet, and asked to run: called within a tap, where a browser allows it. On an
	 *  iPhone the page's sound is also asked to play as media does (`navigator.audioSession`, Safari 16.4 and later),
	 *  so the ring/silent switch doesn't silence it as it silences a web page's other sounds. */
	wake() {
		if (this.none) return;
		if (!this.context) {
			const Context = globalThis.AudioContext ?? (globalThis as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
			if (!Context) {
				this.none = true;
				this.onsay?.('no Web Audio in this browser: the sound is heard, not measured');
				return;
			}
			try {
				const session = (navigator as Navigator & { audioSession?: { type: string } }).audioSession;
				if (session && session.type !== 'playback') session.type = 'playback';
			} catch {
				/* Not offered: the switch has its say. */
			}
			try {
				const context = new Context({ latencyHint: 'playback' });
				const mix = context.createGain();
				const split = context.createChannelSplitter(2);
				const [left, right] = [context.createAnalyser(), context.createAnalyser()];
				for (const a of [left, right]) {
					a.fftSize = WINDOW;
					a.smoothingTimeConstant = 0;
				}
				mix.connect(context.destination);
				mix.connect(split);
				split.connect(left, 0);
				split.connect(right, 1);
				Object.assign(this, { context, mix, left, right });
				context.addEventListener('statechange', () => {
					this.onsay?.(`context ${context.state}`);
					this.onstate?.(context.state === 'running');
				});
				this.onsay?.(`context made, ${context.state}, ${context.sampleRate} Hz`);
			} catch (e) {
				this.none = true;
				this.onsay?.(`no context: ${e instanceof Error ? e.message : String(e)}`);
				return;
			}
		}
		if (this.context && this.context.state !== 'running' && this.context.state !== 'closed') this.context.resume().catch(() => {});
	}

	/** The context runs: films can be handed to it and are heard. */
	get running(): boolean {
		return this.context?.state === 'running';
	}

	/** Whether `el` is heard through the mix. */
	has(el: HTMLMediaElement): boolean {
		return this.strips.has(el);
	}

	/** `el` handed to the context, where it runs and the film can be: heard through its own gain (at `gain`) from
	 *  now on, for good. Whether it is. */
	take(el: HTMLMediaElement, gain: number): boolean {
		if (this.strips.has(el)) return true;
		const context = this.context;
		if (!context || !this.mix || context.state !== 'running' || this.refused.has(el)) return false;
		// A film from another site, not fetched with leave to read it, would come through as silence.
		const src = el.currentSrc || el.src;
		if (src && !src.startsWith('blob:') && !src.startsWith('data:') && !el.crossOrigin) {
			try {
				if (new URL(src, location.href).origin !== location.origin) {
					this.refused.set(el, 'from another site');
					this.onsay?.(`not taken (from another site): ${src.slice(0, 60)}`);
					return false;
				}
			} catch {
				/* An address it can't read: tried. */
			}
		}
		try {
			const source = context.createMediaElementSource(el);
			const node = context.createGain();
			node.gain.value = gain;
			source.connect(node).connect(this.mix);
			this.strips.set(el, { source, gain: node, target: gain });
			// Its level is the gain's from now on: the film's own at full (where it can be set).
			try {
				if (el.volume !== 1) el.volume = 1;
			} catch {
				/* Not settable (iPhone): it is at full already. */
			}
			return true;
		} catch (e) {
			const why = e instanceof Error ? e.message : String(e);
			this.refused.set(el, why);
			this.onsay?.(`not taken: ${why}`);
			return false;
		}
	}

	/** A film's gain, where it is in the mix: changed over a few ms, so a step makes no click. */
	gain(el: HTMLMediaElement, to: number) {
		const strip = this.strips.get(el);
		if (!strip || !this.context) return;
		// (Its own record, not the gain's `value`: a browser may not move that on while nothing plays.)
		if (Math.abs(strip.target - to) < 1e-4) return;
		strip.target = to;
		strip.gain.gain.setTargetAtTime(to, this.context.currentTime, 0.01);
	}

	/** A film left the page: let go. (Its source can't be undone; the element goes with it.) */
	drop(el: HTMLMediaElement) {
		const strip = this.strips.get(el);
		this.refused.delete(el);
		if (!strip) return;
		this.strips.delete(el);
		strip.source.disconnect();
		strip.gain.disconnect();
	}

	/** The mix's peak in its left and right since the last read, shares of full scale; null where nothing is read
	 *  (no context, or one not running). A mono mix is the same on both. */
	peaks(): { left: number; right: number } | null {
		if (!this.running || !this.left || !this.right) return null;
		// A stretch read again after a while is old: an analyser fed nothing (WebKit's, while the films are paused)
		// keeps the last it had, which would show a sound long gone as Play is pressed again. (Read again at once, it
		// is only that the browser hands the analyser its sound in large blocks.)
		const now = performance.now();
		const read = (a: AnalyserNode, side: number) => {
			a.getFloatTimeDomainData(this.buffer);
			const mark = this.mark();
			const last = this.last[side];
			if (mark !== last.mark) Object.assign(last, { mark, at: now, peak: peakOf(this.buffer) });
			return now - last.at > STALE ? 0 : last.peak;
		};
		return { left: read(this.left, 0), right: read(this.right, 1) };
	}

	/** A few samples of the stretch just read, summed: its mark. */
	private mark(): number {
		return this.buffer[0] + 2 * this.buffer[WINDOW >> 1] + 3 * this.buffer[WINDOW - 1];
	}

	/** What the analysers hold now is old (the meter starts reading as Play is pressed): only what comes after it
	 *  is read. */
	forget() {
		if (!this.left || !this.right) return;
		for (const [side, a] of [this.left, this.right].entries()) {
			a.getFloatTimeDomainData(this.buffer);
			this.last[side] = { mark: this.mark(), at: -Infinity, peak: 0 };
		}
	}

	/** Why the meter can't read the whole sound: no Web Audio here, or a film that couldn't be handed over. */
	get unavailable(): boolean {
		return this.none;
	}

	close() {
		for (const el of [...this.strips.keys()]) this.drop(el);
		this.context?.close().catch(() => {});
		this.context = null;
	}
}
