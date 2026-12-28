<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Thumb-first slider:
- the whole row is the target; touching it never jumps the value, dragging moves it from where it is
- sliding the finger up off the row lowers the gain (full, ½, ¼) for fine adjustment
- the default is a detent: crossing it catches there, and pushing on releases it without a jump
  (iOS Safari exposes no haptics; Android also vibrates)
- press and hold for fine mode: the row spans a fifth of the range around the value, in tenths of a step;
  hold again, press Escape or touch anywhere else to leave it
- double-tap resets; tap the value to type one; arrow keys step, Shift ×10
Upright (`orientation="vertical"`, the timeline's Level beside its meter): the control's width, a short caption over the
track and the value's figure under it; the same gestures up and down, the finger moved off to either side for the finer
gain, and no gesture left to the browser, so a drag on it never scrolls the page. -->
<script lang="ts">
	type Props = {
		id: string;
		label: string;
		value: number;
		min: number;
		max: number;
		step?: number;
		defaultValue?: number;
		bipolar?: boolean;
		trackGradient?: string;
		disabled?: boolean;
		format?: (v: number) => string;
		onchange: (v: number) => void;
		oncommit?: () => void;
		/** The glossary entry its ⓘ opens (`$lib/glossary`): precise terms stay, each explained a tap away. */
		term?: string;
		/** Upright, in a column the control's width: `caption` over the track (`label` stays its name, said whole), the
		 *  value under it as `figure` says it (`format` stays its spoken value). No ⓘ: the column has no room for one. */
		orientation?: 'horizontal' | 'vertical';
		caption?: string;
		figure?: (v: number) => string;
	};
	let { id, label, value, min, max, step = 1, defaultValue = min, bipolar = false, trackGradient, disabled = false, format = (v) => String(v), onchange, oncommit, term, orientation = 'horizontal', caption, figure }: Props = $props();
	import Info from '$lib/ui/kit/Info.svelte';

	// Bound in whichever form is drawn, so kept as state.
	let row = $state() as HTMLDivElement;
	let root = $state() as HTMLDivElement;
	/** An upright slider's travel: the track's length, inside the row so the thumb at an end stays in it. */
	let rail = $state<HTMLDivElement>();
	let active = $state(false);
	let flash = $state(false);
	let editing = $state(false);
	let fine = $state(false);
	/** Low end of the window fine mode shows; the window is `FINE` of the range wide. */
	let windowLo = $state(0);
	let lastX = 0;
	let lastY = 0;
	let raw = 0;
	let moved = false;
	let lastTapAt = 0;
	let engaged = false;
	let slack = 0;
	let held = false;
	let holdTimer: ReturnType<typeof setTimeout> | undefined;
	/** Caught in the default's detent, and how far the finger has pushed against it since. */
	let caught = false;
	let push = 0;
	/**
	 * How far the finger is ahead of the thumb, in value units: the travel a detent consumed. Repaid by moving
	 * the thumb a little faster than the finger until it is under it again, so leaving a detent neither jumps
	 * nor leaves the thumb trailing for the rest of the drag.
	 */
	let lag = 0;

	/** Sideways travel that turns a touch into a slider drag rather than a scroll. */
	const ENGAGE_PX = 4;
	/** Press this long without moving to toggle fine mode. */
	const HOLD_MS = 450;
	/** Fine mode's share of the range across the row: five times the precision. */
	const FINE = 0.2;

	const vertical = $derived(orientation === 'vertical');
	const range = $derived(max - min);
	const span = $derived(fine ? range * FINE : range);
	const lo = $derived(fine ? windowLo : min);
	const unit = $derived(fine ? step / 10 : step);
	const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
	const pct = (v: number) => clamp(((v - lo) / span) * 100, 0, 100);
	/** Round to a multiple of `s`, without the float noise `0.1 * 3` would leave in a sidecar. */
	const snap = (v: number, s: number) => clamp(Number((Math.round(v / s) * s).toFixed(6)), min, max);

	function centreWindow(v: number) {
		windowLo = clamp(v - (range * FINE) / 2, min, max - range * FINE);
	}

	// A value that leaves the fine window — typed, reset, or pushed past its edge — brings the window along.
	$effect(() => {
		if (fine && (value < windowLo || value > windowLo + range * FINE)) centreWindow(value);
	});

	function setFine(on: boolean) {
		fine = on;
		if (on) centreWindow(value);
		navigator.vibrate?.(10);
	}

	// Fine mode ends when the person moves on to something else.
	$effect(() => {
		if (!fine) return;
		const away = (e: PointerEvent) => !root.contains(e.target as Node) && (fine = false);
		document.addEventListener('pointerdown', away, true);
		return () => document.removeEventListener('pointerdown', away, true);
	});

	function emit(v: number) {
		const next = snap(v, unit);
		if (next !== value) onchange(next);
	}

	function down(e: PointerEvent) {
		if (disabled || editing) return;
		row.setPointerCapture(e.pointerId);
		lastX = e.clientX;
		lastY = e.clientY;
		raw = value;
		moved = false;
		engaged = false;
		held = false;
		caught = false;
		slack = 0;
		lag = 0;
		active = true;
		clearTimeout(holdTimer);
		holdTimer = setTimeout(() => {
			if (!active || engaged) return;
			held = true;
			setFine(!fine);
		}, HOLD_MS);
	}

	function move(e: PointerEvent) {
		if (!active) return;
		// Along the track: rightward, or upward on an upright slider. A row allows vertical panning, so a drag only counts
		// as a slider drag once it has travelled far enough sideways; until then the browser can still take the gesture
		// and scroll the panel. An upright one takes no gesture of the browser's (`touch-none`): the same wait tells a
		// drag from a tap or a hold.
		let along = vertical ? lastY - e.clientY : e.clientX - lastX;
		lastX = e.clientX;
		lastY = e.clientY;
		if (!engaged) {
			slack += along;
			if (Math.abs(slack) < ENGAGE_PX) return;
			engaged = true;
			clearTimeout(holdTimer);
			// The travel spent deciding this was a drag counts, or the thumb trails the finger by it.
			along = slack;
		}
		const rect = row.getBoundingClientRect();
		// The finger off the track for the finer gain: above a row, to either side of an upright one.
		const off = vertical ? Math.max(0, rect.left - e.clientX, e.clientX - rect.right) : Math.max(0, rect.top - e.clientY);
		const gain = off < 44 ? 1 : off < 88 ? 0.5 : 0.25;
		if (along === 0) return;
		moved = true;
		const length = vertical ? (rail?.getBoundingClientRect().height ?? rect.height) : rect.width;
		let delta = (along / Math.max(length, 1)) * span * gain;
		// Catching up after a detent: up to half as much again as the finger moved, until the lag is repaid.
		if (lag !== 0 && !caught) {
			const repay = Math.sign(lag) * Math.min(Math.abs(lag), Math.abs(delta) * 0.5);
			delta += repay;
			lag -= repay;
		}
		// The detent: `push` is travel spent against it. Leaving costs that travel but never jumps the value,
		// so the first step off the default is one step — not the width of the magnetic zone, as it was.
		const zone = span * 0.02;
		if (caught) {
			push += delta;
			if (Math.abs(push) <= zone) return;
			caught = false;
			raw = defaultValue + push - Math.sign(push) * zone;
			lag = Math.sign(push) * zone;
		} else {
			const next = clamp(raw + delta, min, max);
			const from = raw - defaultValue;
			const to = next - defaultValue;
			if (from !== 0 && (to === 0 || Math.sign(to) !== Math.sign(from))) {
				caught = true;
				// What the finger travelled past the default in this step already pushes against it.
				push = to;
				raw = defaultValue;
				flash = true;
				setTimeout(() => (flash = false), 180);
				navigator.vibrate?.(8);
			} else raw = next;
		}
		emit(raw);
	}

	function up() {
		if (!active) return;
		active = false;
		clearTimeout(holdTimer);
		if (held) return;
		const now = performance.now();
		if (!moved) {
			if (now - lastTapAt < 320) {
				onchange(defaultValue);
				oncommit?.();
				lastTapAt = 0;
				return;
			}
			lastTapAt = now;
			return;
		}
		oncommit?.();
	}

	function key(e: KeyboardEvent) {
		const k = e.shiftKey ? unit * 10 : unit;
		const delta = { ArrowRight: k, ArrowUp: k, ArrowLeft: -k, ArrowDown: -k }[e.key];
		if (delta !== undefined) {
			e.preventDefault();
			onchange(snap(value + delta, unit));
			oncommit?.();
		} else if (e.key === 'Home' || e.key === 'End') {
			e.preventDefault();
			onchange(e.key === 'Home' ? min : max);
			oncommit?.();
		} else if (e.key === 'Escape' && fine) {
			fine = false;
		}
	}

	function typed(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const v = Number(input.value.replace(',', '.').replace(/[^\d.+-]/g, ''));
		if (Number.isFinite(v)) {
			// Typed values keep fine precision whatever mode the slider is in.
			onchange(snap(v, step / 10));
			oncommit?.();
		}
		editing = false;
	}

	const fillLeft = $derived(bipolar ? Math.min(pct(value), pct(defaultValue)) : 0);
	const fillWidth = $derived(bipolar ? Math.abs(pct(value) - pct(defaultValue)) : pct(value));
	// Every slider catches at its default, so every slider marks it — unless it is an end of the track.
	const showDefaultTick = $derived(defaultValue > lo && defaultValue < lo + span);
</script>

<!-- The value: tap to type one. `shown` is the figure drawn; the button's name says the value whole. -->
{#snippet valueBox(shown: string, buttonClass: string, inputClass: string)}
	{#if editing}
		<input
			class="h-5 rounded-control bg-raised px-1 text-fg tabular-nums outline-none pointer-coarse:text-base {inputClass}"
			value={value}
			inputmode="decimal"
			aria-label="{label} value"
			onblur={typed}
			onkeydown={(e) => e.key === 'Enter' && (e.currentTarget as HTMLInputElement).blur()}
			{@attach (el) => el.focus()}
		/>
	{:else}
		<button type="button" class="relative inline-flex shrink-0 items-center text-fg tabular-nums transition-colors after:absolute after:content-[''] {buttonClass} {flash ? 'text-white underline' : ''}" aria-label="{label}: {format(value)}. Type a value" disabled={disabled} onclick={() => (editing = true)}>{shown}</button>
	{/if}
{/snippet}

{#if vertical}
	<!-- Upright: the control's width (its touch target 4 px wider on each side, as every touch control's), a 16 px caption
	     over the track and the value's figure under it, the track as tall as the column leaves it. -->
	<div bind:this={root} class="grid h-full min-h-0 w-control grid-cols-[minmax(0,1fr)] grid-rows-[1rem_minmax(0,1fr)_1rem] gap-1 select-none {disabled ? 'opacity-40' : ''}" data-orientation="vertical">
		<span id="{id}-label" class="truncate text-center text-xs leading-4 {fine ? 'text-fg uppercase' : 'text-fg-2'}" title={label}>{fine ? 'Fine' : (caption ?? label)}</span>
		<div
			bind:this={row}
			{id}
			class="relative min-h-0 cursor-ns-resize touch-none outline-none pointer-coarse:-mx-1"
			role="slider"
			tabindex={disabled ? -1 : 0}
			aria-label={label}
			aria-orientation="vertical"
			aria-valuemin={min}
			aria-valuemax={max}
			aria-valuenow={value}
			aria-valuetext={fine ? `${format(value)}, fine` : format(value)}
			aria-disabled={disabled}
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={up}
			onkeydown={key}
		>
			<!-- Inset by half the thumb, so at either end it stays off the caption and the figure. -->
			<div bind:this={rail} class="absolute inset-x-0 inset-y-3 pointer-fine:inset-y-2">
				<div class="absolute inset-y-0 left-1/2 w-1 -translate-x-1/2 rounded-full bg-raised" style:background={fine ? undefined : trackGradient}>
					<div class="absolute inset-x-0 rounded-full bg-fg-2" style:bottom="{fillLeft}%" style:height="{fillWidth}%" style:opacity={trackGradient && !fine ? 0.35 : 1}></div>
					{#if showDefaultTick}<div class="absolute left-1/2 h-px w-3 -translate-x-1/2 translate-y-1/2 bg-muted" style:bottom="{pct(defaultValue)}%"></div>{/if}
				</div>
				<div
					class="absolute left-1/2 size-6 -translate-x-1/2 translate-y-1/2 rounded-full border border-ground bg-fg shadow transition-transform pointer-fine:size-4 {active ? 'scale-110' : ''}"
					style:bottom="{pct(value)}%"
				></div>
			</div>
		</div>
		<!-- The figure answers from the column's sides and 12 px below it on touch, never over the track's foot. -->
		<div class="relative flex justify-center text-xs leading-4">
			{@render valueBox((figure ?? format)(value), 'h-4 w-full justify-center after:-inset-x-1 after:top-0 after:-bottom-1 pointer-coarse:after:-bottom-3', 'absolute bottom-0 left-1/2 z-10 w-16 -translate-x-1/2 text-center')}
		</div>
	</div>
{:else}
<!-- One height for every row, whatever it holds (docs/STYLE.md, "slider"): a 20 px line for the label, its ⓘ and the
     value, and the track under it. -->
<div bind:this={root} class="grid h-slider min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[20px_1fr] select-none {disabled ? 'opacity-40' : ''}">
	<div class="flex h-5 items-center justify-between text-sm leading-5 pointer-fine:text-xs">
		<!-- In a narrow column the words give way, never the ⓘ or the value. -->
		<!-- The id on the line's left part, so the value stays its next sibling (the smoke scripts find it so). -->
		<span id="{id}-label" class="flex min-w-0 items-center text-fg-2"><span class="truncate">{label}</span>{#if term}<Info {term} {label} />{/if}{#if fine}<span class="ml-1.5 shrink-0 rounded-control bg-raised px-1 text-xs tracking-wide text-fg uppercase">Fine</span>{/if}</span>
		{@render valueBox(format(value), 'h-5 min-w-10 justify-end after:-inset-1 pointer-coarse:after:-inset-3', 'w-20 text-right')}
	</div>
	<div
		bind:this={row}
		{id}
		class="relative h-full cursor-ew-resize touch-pan-y outline-none"
		role="slider"
		tabindex={disabled ? -1 : 0}
		aria-label={label}
		aria-valuemin={min}
		aria-valuemax={max}
		aria-valuenow={value}
		aria-valuetext={fine ? `${format(value)}, fine` : format(value)}
		aria-disabled={disabled}
		onpointerdown={down}
		onpointermove={move}
		onpointerup={up}
		onpointercancel={up}
		onkeydown={key}
	>
		<div class="absolute inset-x-0 top-1/2 h-1 -translate-y-1/2 rounded-full bg-raised" style:background={fine ? undefined : trackGradient}>
			<div class="absolute inset-y-0 rounded-full bg-fg-2" style:left="{fillLeft}%" style:width="{fillWidth}%" style:opacity={trackGradient && !fine ? 0.35 : 1}></div>
			{#if showDefaultTick}<div class="absolute top-1/2 h-3 w-px -translate-y-1/2 bg-muted" style:left="{pct(defaultValue)}%"></div>{/if}
		</div>
		<div
			class="absolute top-1/2 size-6 -translate-x-1/2 -translate-y-1/2 rounded-full border border-ground bg-fg shadow transition-transform pointer-fine:size-4 {active ? 'scale-110' : ''}"
			style:left="{pct(value)}%"
		></div>
		{#if fine}
			<!-- The window's ends, inside the track's area so fine mode never makes the row taller. -->
			<div class="pointer-events-none absolute inset-x-0 bottom-0 flex justify-between text-xs leading-3 text-muted tabular-nums" aria-hidden="true">
				<span>{format(snap(lo, unit))}</span>
				<span>{format(snap(lo + span, unit))}</span>
			</div>
		{/if}
	</div>
</div>
{/if}
