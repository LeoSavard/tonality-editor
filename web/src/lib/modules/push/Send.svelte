<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Send footage (`$lib/modules/push`, docs/VIDEO.md, "Send footage"; docs/UI.md): a folder from this computer — a camera's
card, the phone's library drive, any folder — dropped or chosen, planned by the server (what each file is, where it
goes, what is already there), then sent file by file, with each file's progress and the whole's, paused and resumed,
and at the end what was sent, skipped or refused; under it, the phone's panoramas kept here and what can be made of
each (`Panoramas.svelte`); and the command-line tool that does the same from a computer's Terminal
(`Terminal.svelte`). Mostly a computer's page, laid out phone first as every page. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import Panoramas from './Panoramas.svelte';
	import Terminal from './Terminal.svelte';
	import { count, fromDrop, fromInput, plan as makePlan, PlanGone, send, size, type Chosen, type Plan, type Planned } from './push';

	let { back = '/' }: { back?: string } = $props();

	type Phase = 'choose' | 'reading' | 'planning' | 'planned' | 'sending' | 'paused' | 'done';
	let phase = $state<Phase>('choose');
	let error = $state('');
	let chosen: Chosen[] = [];
	let plan = $state<Plan | null>(null);
	let dragging = $state(false);
	let picker = $state<HTMLInputElement | null>(null);
	/** Whether the phone's exports are sent too: offered, not ticked (the owner's call). */
	let exports = $state(false);
	/** Whether the panoramas sent are merged here as soon as each is whole (the default), or later when asked. */
	let mergeOnArrival = $state(true);
	/** Whether "Where each file goes" is open: it opens as sending starts, where each file's share shows. */
	let listOpen = $state(false);
	/** Counts each send that ended or paused: the panoramas kept here are read again. */
	let arrivals = $state(0);

	/** Each file's progress while sending, by its path. */
	type Progress = { bytes: number; state: 'waiting' | 'sending' | 'sent' | 'here' | 'failed'; message?: string; dest?: string };
	let progress = $state<Record<string, Progress>>({});
	let controller: AbortController | null = null;
	onDestroy(() => controller?.abort());

	const byPath = $derived(new Map((plan?.files ?? []).map((f) => [f.path, f])));
	/** Whether a file of the plan is to be sent, with the exports' choice: a sidecar goes with its photo or clip. */
	function wanted(f: Planned): boolean {
		if (f.state !== 'send') return false;
		if (f.kind === 'export') return exports;
		if (f.kind === 'sidecar' && f.of) {
			const of = byPath.get(f.of);
			return of ? of.kind !== 'export' || exports : f.ticked;
		}
		return f.ticked;
	}
	const toSend = $derived((plan?.files ?? []).filter(wanted));
	const total = $derived(toSend.reduce((n, f) => n + f.size, 0));
	const sent = $derived(toSend.reduce((n, f) => n + Math.min(progress[f.path]?.bytes ?? 0, f.size), 0));

	/** The plan in a sentence: "12 photos, 3 videos, 1 phone take to send · 4 already here · 2 not readable here". */
	const summary = $derived.by(() => {
		if (!plan) return '';
		const c = plan.counts;
		const takes = new Set(toSend.filter((f) => f.kind === 'take').map((f) => `${f.day}/${f.take}`)).size;
		const what = [
			toSend.filter((f) => f.kind === 'photo').length && count(toSend.filter((f) => f.kind === 'photo').length, 'photo'),
			toSend.filter((f) => f.kind === 'video' || f.kind === 'export').length && count(toSend.filter((f) => f.kind === 'video' || f.kind === 'export').length, 'video'),
			toSend.filter((f) => f.kind === 'picture').length && count(toSend.filter((f) => f.kind === 'picture').length, "phone's picture", "phone's pictures"),
			takes && count(takes, 'phone take'),
			c.panoramas && count(c.panoramas, 'panorama')
		].filter(Boolean);
		const parts = [what.length ? `${what.join(', ')} to send` : 'Nothing to send'];
		if (c.here) parts.push(`${c.here} already here`);
		if (c.unreadable) parts.push(`${c.unreadable} not readable here`);
		if (c.refused) parts.push(`${c.refused} refused`);
		if (c.skipped) parts.push(`${c.skipped} left out`);
		return parts.join(' · ');
	});

	/** The plan's files by where they go: a folder each, then those not sent. */
	const groups = $derived.by(() => {
		const out = new Map<string, Planned[]>();
		for (const f of plan?.files ?? []) {
			let label: string;
			if (f.state === 'send' || f.state === 'here') {
				const dir = f.dest && f.to !== 'immich' ? f.dest.split('/').slice(0, -1).join('/') : '';
				label =
					f.to === 'immich'
						? 'Your Immich library'
						: f.to === 'panoramas'
							? `Panoramas · ${f.package ?? ''}`
							: `${f.folder ?? (f.to === 'photos' ? 'Photos' : 'Videos')}${dir ? ` · ${dir}` : ''}`;
			} else label = f.state === 'skipped' ? 'Left out' : 'Not sent';
			if (!out.has(label)) out.set(label, []);
			out.get(label)!.push(f);
		}
		return [...out.entries()].sort(([a], [b]) => (a.startsWith('Not') || a.startsWith('Left') ? 1 : 0) - (b.startsWith('Not') || b.startsWith('Left') ? 1 : 0) || a.localeCompare(b));
	});

	async function planFor(files: Chosen[]) {
		chosen = files;
		error = '';
		progress = {};
		if (!files.length) {
			phase = 'choose';
			error = 'That folder has no files.';
			return;
		}
		phase = 'planning';
		try {
			plan = await makePlan(files);
			exports = false;
			phase = 'planned';
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
			phase = 'choose';
		}
	}

	async function dropped(e: DragEvent) {
		e.preventDefault();
		dragging = false;
		if (!e.dataTransfer || phase === 'sending') return;
		phase = 'reading';
		try {
			await planFor(await fromDrop(e.dataTransfer.items));
		} catch (err) {
			error = err instanceof Error ? err.message : String(err);
			phase = 'choose';
		}
	}

	function picked(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const files = input.files ? fromInput(input.files) : [];
		input.value = '';
		planFor(files);
	}

	const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

	/** Send one file, again after a lost connection (up to five times), and after the plan went (made again). */
	async function one(f: Planned, signal: AbortSignal) {
		const c = chosen.find((x) => x.path === f.path);
		if (!c || !plan) return;
		progress[f.path] = { ...(progress[f.path] ?? { bytes: 0 }), state: 'sending' };
		for (let attempt = 0; ; attempt++) {
			try {
				const r = await send(plan.plan, c, plan.piece, (bytes) => (progress[f.path] = { ...progress[f.path], bytes }), signal, mergeOnArrival ? 'arrival' : 'later');
				progress[f.path] = { bytes: f.size, state: r.here ? 'here' : 'sent', dest: r.to === 'immich' ? 'Immich' : r.path };
				return;
			} catch (e) {
				if (signal.aborted) {
					progress[f.path] = { ...progress[f.path], state: 'waiting' };
					throw e;
				}
				if (e instanceof PlanGone) {
					const again = await makePlan(chosen);
					plan = { ...again, files: plan.files };
					continue;
				}
				const message = e instanceof Error ? e.message : String(e);
				const lost = /connection/.test(message);
				if (lost && attempt < 5) {
					await wait(2000 * (attempt + 1));
					continue;
				}
				progress[f.path] = { ...progress[f.path], state: 'failed', message };
				return;
			}
		}
	}

	/** A panorama's record, `panorama.json`: the server takes a package for whole once every file its record names is
	 * there, and what the phone's merge decided (`merge.json`) is not one of them. Sent last, the record finds it there. */
	const isRecord = (f: Planned) => f.kind === 'panorama' && f.name === 'panorama.json';

	/** Send what is left: photos, films and takes first, three at a time; then their sidecars, beside them; then each
	 * panorama's record, which makes its package whole. */
	async function run() {
		if (!plan) return;
		error = '';
		phase = 'sending';
		listOpen = true;
		controller = new AbortController();
		const signal = controller.signal;
		const left = (f: Planned) => !['sent', 'here', 'failed'].includes(progress[f.path]?.state ?? '');
		for (const f of toSend) if (!progress[f.path]) progress[f.path] = { bytes: 0, state: 'waiting' };
		try {
			for (const pass of [(f: Planned) => f.kind !== 'sidecar' && !isRecord(f), (f: Planned) => f.kind === 'sidecar', isRecord]) {
				const queue = toSend.filter((f) => pass(f) && left(f));
				const worker = async () => {
					for (let f = queue.shift(); f; f = queue.shift()) await one(f, signal);
				};
				await Promise.all([worker(), worker(), worker()]);
			}
			phase = 'done';
		} catch (e) {
			if (!signal.aborted) {
				error = e instanceof Error ? e.message : String(e);
				phase = 'paused';
			}
		}
		arrivals++;
	}

	function pause() {
		controller?.abort();
		phase = 'paused';
	}

	function again() {
		plan = null;
		chosen = [];
		progress = {};
		listOpen = false;
		phase = 'choose';
	}

	const tally = $derived.by(() => {
		const states = Object.values(progress);
		return {
			sent: states.filter((p) => p.state === 'sent').length,
			here: states.filter((p) => p.state === 'here').length + (plan?.counts.here ?? 0),
			failed: states.filter((p) => p.state === 'failed').length,
			refused: (plan?.counts.refused ?? 0) + (plan?.counts.unreadable ?? 0)
		};
	});
	const failures = $derived(Object.entries(progress).filter(([, p]) => p.state === 'failed'));

	function rowState(f: Planned): string {
		const p = progress[f.path];
		if (p?.state === 'sending') return `${Math.floor((100 * p.bytes) / Math.max(1, f.size))} %`;
		if (p?.state === 'sent') {
			// Filed by its own date, read once it arrived: say where, when it isn't the folder shown.
			const dir = (d?: string) => d?.split('/').slice(0, -1).join('/') ?? '';
			return p.dest && p.dest !== 'Immich' && dir(p.dest) !== dir(f.dest) ? `Sent to ${dir(p.dest)}` : 'Sent';
		}
		if (p?.state === 'here') return 'Already here';
		if (p?.state === 'failed') return 'Not sent';
		if (p?.state === 'waiting') return phase === 'paused' && p.bytes ? `Paused at ${Math.floor((100 * p.bytes) / Math.max(1, f.size))} %` : 'Waiting';
		if (f.state === 'here') return 'Already here';
		if (f.state === 'send') return wanted(f) ? size(f.size) : 'Not ticked';
		return '';
	}
	const share = $derived(total ? Math.min(1, sent / total) : 0);
</script>

<svelte:head><title>Send footage · Tonalité</title></svelte:head>

<svelte:window ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()} />

<main class="mx-auto min-h-dvh max-w-3xl bg-ground px-4 pt-[max(1.5rem,env(safe-area-inset-top))] pb-[max(1.5rem,env(safe-area-inset-bottom))] text-fg">
	<a href={back} class="inline-flex min-h-control items-center text-sm text-fg-2">← Tonalité</a>
	<h1 class="text-xl">Send footage</h1>
	<p class="mt-2 max-w-prose text-sm text-fg-2">
		Send a folder from this computer to this server: a camera's card, your phone's library drive, or any folder. Photos go to the photo folder, filed by the day they were taken; films and the phone's takes go to the videos folder; the phone's panoramas are kept whole here and merged into one photo.
		Then edit them here or on your phone.
	</p>
	<p class="mt-1 text-xs text-muted">Where each kind goes is set in <a class="underline" href="/settings#storage-heading">Settings → Storage</a>.</p>
	{#if error}<p class="mt-3 text-sm text-danger" role="alert">{error}</p>{/if}

	{#if phase === 'choose' || phase === 'reading' || phase === 'planning'}
		<section
			aria-label="Choose a folder"
			class="mt-6 grid place-items-center gap-3 rounded-card border border-dashed p-8 text-center {dragging ? 'border-pick bg-pick-ground' : 'border-line bg-panel'}"
			ondragenter={(e) => {
				e.preventDefault();
				dragging = true;
			}}
			ondragover={(e) => e.preventDefault()}
			ondragleave={() => (dragging = false)}
			ondrop={dropped}
		>
			{#if phase === 'reading'}
				<p class="text-sm" aria-live="polite">Reading the folder…</p>
			{:else if phase === 'planning'}
				<p class="text-sm" aria-live="polite">Asking the server what it has already…</p>
			{:else}
				<p class="text-sm">Drop a folder here</p>
				<Button variant="primary" onclick={() => picker?.click()}>Choose a folder…</Button>
				<input bind:this={picker} type="file" webkitdirectory multiple class="hidden" onchange={picked} data-testid="folder-input" />
				<p class="text-xs text-muted">Nothing is sent until you say so.</p>
			{/if}
		</section>
	{/if}

	{#if plan && phase !== 'choose' && phase !== 'reading' && phase !== 'planning'}
		<section class="mt-6 rounded-card bg-panel p-4" aria-label="The plan">
			<p class="text-base" data-testid="summary">{summary}</p>
			{#if plan.counts.exports}
				<label class="mt-3 flex min-h-control items-center gap-2 text-sm">
					<input type="checkbox" class="size-5 shrink-0 accent-pick" bind:checked={exports} disabled={phase === 'sending'} />
					Exports from the phone ({count(plan.counts.exports, 'film')}): films it rendered, sent too
				</label>
			{/if}
			{#if plan.counts.panoramas}
				<label class="mt-3 flex min-h-control items-center gap-2 text-sm">
					<input type="checkbox" class="size-5 shrink-0 accent-pick" bind:checked={mergeOnArrival} disabled={phase === 'sending'} data-testid="merge-on-arrival" />
					Merge each panorama into one photo as soon as all of it is here
				</label>
			{/if}
			{#if total}
				<p class="mt-2 text-sm text-fg-2">{size(total)} to send{plan.space ? ` · ${size(plan.space.free)} free in the videos folder` : ''}</p>
			{/if}

			{#if phase === 'sending' || phase === 'paused' || phase === 'done'}
				<div class="mt-4" aria-live="polite">
					<div class="h-2 overflow-hidden rounded-photo bg-raised" role="progressbar" aria-label="Sent so far" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(share * 100)}>
						<div class="h-full bg-pick transition-[width]" style="width: {share * 100}%"></div>
					</div>
					<p class="mt-2 text-sm tabular-nums text-fg-2">
						{#if phase === 'done'}
							Done.
						{:else if phase === 'paused'}
							Paused at {size(sent)} of {size(total)}.
						{:else}
							{size(sent)} of {size(total)} · {Math.floor(share * 100)} %
						{/if}
					</p>
				</div>
			{/if}

			{#if phase === 'done'}
				<p class="mt-3 text-sm" data-testid="result">
					{[`${count(tally.sent, 'file')} sent`, `${tally.here} already here, skipped`, ...(tally.refused + tally.failed ? [`${tally.refused + tally.failed} refused or not readable here`] : [])].join(' · ')}.
				</p>
				{#if failures.length}
					<ul class="mt-2 space-y-1 text-sm text-danger">
						{#each failures as [path, p] (path)}<li>{path}: {p.message}</li>{/each}
					</ul>
				{/if}
			{/if}

			<div class="mt-4 flex flex-wrap gap-2">
				{#if phase === 'planned'}
					{#if toSend.length}<Button variant="primary" onclick={run}>Send {count(toSend.length, 'file')}</Button>{/if}
					<Button onclick={again}>Choose another folder</Button>
				{:else if phase === 'sending'}
					<Button onclick={pause}>Pause</Button>
				{:else if phase === 'paused'}
					<Button variant="primary" onclick={run}>Resume</Button>
					<Button onclick={again}>Stop</Button>
				{:else if phase === 'done'}
					<Button variant="primary" onclick={again}>Send another folder</Button>
				{/if}
			</div>
		</section>

		<details class="mt-4 rounded-card bg-panel" bind:open={listOpen}>
			<summary class="flex min-h-control cursor-pointer items-center px-4 text-sm">Where each file goes</summary>
			<div class="space-y-4 px-4 pb-4">
				{#if phase === 'planned' && toSend.some((f) => f.kind === 'photo' || f.kind === 'video' || f.kind === 'export')}
					<p class="text-xs text-muted">Photos and clips are shown under the day their files were last changed. Each is filed by the day it says it was taken, read once it has arrived.</p>
				{/if}
				{#each groups as [label, files] (label)}
					<div>
						<h2 class="text-xs text-muted">{label}</h2>
						<ul class="mt-1 divide-y divide-line">
							{#each files as f (f.path)}
								<li class="flex items-baseline gap-2 py-1.5 text-sm">
									<span class="min-w-0 flex-1 truncate" title={f.path}>{f.name}</span>
									{#if f.why}<span class="hidden min-w-0 flex-1 truncate text-xs text-muted sm:block" title={f.why}>{f.why}</span>{/if}
									<span class="shrink-0 tabular-nums text-xs {progress[f.path]?.state === 'failed' ? 'text-danger' : 'text-fg-2'}">{rowState(f)}</span>
								</li>
								{#if f.why}<li class="pb-1.5 text-xs text-muted sm:hidden">{f.why}</li>{/if}
							{/each}
						</ul>
					</div>
				{/each}
			</div>
		</details>
	{/if}

	<Terminal />

	<Panoramas {arrivals} />
</main>
