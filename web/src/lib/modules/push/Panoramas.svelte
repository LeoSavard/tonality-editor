<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The phone's panoramas kept on this server (`tonality_api::panoramas`; docs/DEVICES.md, "Panoramas"; docs/UI.md, "Send
footage"), on the Send footage page: each package with where its merge stands, and, once that first picture (the one
the phone made, or would make) is filed, the choice of more from the same frames: the same picture at the frames' own
size, this server's own merge (flat, its lines kept straight, wherever your phone's is), and that merge on a cylinder
where the flat picture is wide, each said with the memory it needs before it is asked for. Each is a photo of its own beside the first; nothing is replaced. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import { mergePanorama, panorama, panoramas, shownWays, size, stopPanorama, type Panorama, type PanoramaWay, type WayName } from './push';

	/** Changed by the page when something was sent: the panoramas are read again. */
	let { arrivals = 0 }: { arrivals?: number } = $props();

	/** How many are shown: each is asked for singly, for the ways on offer. */
	const SHOWN = 6;
	let list = $state<Panorama[]>([]);
	let older = $state(0);
	let error = $state('');
	/** The ways just asked for or stopped, `id/way`, until the server answers. */
	let asking = $state<Record<string, boolean>>({});
	let timer: ReturnType<typeof setTimeout> | null = null;
	let gone = false;
	onDestroy(() => {
		gone = true;
		if (timer) clearTimeout(timer);
	});

	const underWay = (s: string) => s === 'queued' || s === 'merging';
	const going = (p: Panorama) => underWay(p.state) || p.ways.some((w) => underWay(w.state));

	/** Read again in a moment while a merge is under way. */
	function follow() {
		if (timer) clearTimeout(timer);
		timer = !gone && list.some(going) ? setTimeout(read, 1500) : null;
	}

	async function read() {
		try {
			const all = await panoramas();
			older = Math.max(0, all.length - SHOWN);
			list = await Promise.all(all.slice(0, SHOWN).map((p) => panorama(p.id).catch(() => p)));
			error = '';
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		follow();
	}

	$effect(() => {
		void arrivals;
		read();
	});

	async function act(p: Panorama, way: WayName, what: (id: string, way: WayName) => Promise<Panorama>) {
		const key = `${p.id}/${way}`;
		asking[key] = true;
		error = '';
		try {
			const now = await what(p.id, way);
			list = list.map((x) => (x.id === now.id ? now : x));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			asking[key] = false;
		}
		follow();
	}

	const n = (x: number) => x.toLocaleString('en-US');
	const dims = (w: PanoramaWay) => (w.width && w.height ? `${n(w.width)} × ${n(w.height)}` : '');

	const names: Record<WayName, string> = {
		phone: 'As your phone merges it',
		larger: 'The same picture, larger',
		server: "This server's own merge",
		cylinder: "This server's own merge, on a cylinder"
	};

	/** What a way is, or would be, in a sentence. */
	function about(w: PanoramaWay, p: Panorama): string {
		const made = w.state === 'merged';
		const memory = w.needs ? `about ${size(w.needs)} of memory` : '';
		const free = p.memoryFree ? `; ${size(p.memoryFree)} is free now` : '';
		if (w.way === 'phone') return made ? dims(w) : [dims(w), memory && `${memory} to merge`].filter(Boolean).join(' · ');
		if (w.way === 'larger') {
			const times = w.times ? `${w.times.toFixed(2)} times the size` : '';
			if (made) return [dims(w), times].filter(Boolean).join(' · ');
			return `The same merge drawn from the frames at their own size${dims(w) ? `: ${dims(w)}` : ''}${times ? `, ${times}` : ''}.${memory ? ` It takes ${memory}.` : ''}`;
		}
		if (made) return dims(w);
		if (w.way === 'cylinder') {
			return `This server's own merge on a cylinder: it takes less memory and its picture is a smaller file, but lines other than verticals bow toward the picture's edges, where the merge above keeps them straight${memory ? `. It takes ${memory}${free}` : ''}.`;
		}
		return `The same frames matched again by this server, its seams cut around what moved and blended across: another picture, to compare with your phone's. It takes several times the memory and the time${memory ? `: ${memory}${free}` : ''}.`;
	}

	/** Where a way's merge is, while it is under way. */
	function standing(w: PanoramaWay): string {
		if (w.state === 'queued') return 'Waiting its turn';
		return `${w.stage ?? 'Merging'} · ${Math.floor((w.progress ?? 0) * 100)} %`;
	}

	function headline(p: Panorama): string {
		if (p.state === 'receiving') return `Arriving: ${p.missing.length} of its files still to come.`;
		// A direction's frame is `001-main.dng`; its burst's kept frames, `001-main-b01.dng`, are not counted.
		const frames = p.files.filter((f) => /^\d+-[^-]+\.dng$/i.test(f.name)).length;
		if (!frames && p.finished) return `Merged on your phone · ${p.day}`;
		return `${frames ? `${frames} ${frames === 1 ? 'frame' : 'frames'}` : `${p.files.length} files`} · ${p.day}`;
	}
</script>

{#if list.length || error}
	<section class="mt-8" aria-label="Panoramas here" data-testid="panoramas">
		<h2 class="text-base">Panoramas here</h2>
		<p class="mt-1 max-w-prose text-sm text-fg-2">
			A panorama is first the picture your phone made of it, or would make. Once that is filed, you can ask for more from the same frames; each is a photo of its own beside the first.
		</p>
		{#if error}<p class="mt-2 text-sm text-danger" role="alert">{error}</p>{/if}
		<ul class="mt-3 space-y-3">
			{#each list as p (p.id)}
				<li class="rounded-card bg-panel p-4" data-testid="panorama" data-panorama={p.id}>
					<h3 class="text-sm font-medium">{p.id}</h3>
					<p class="text-xs text-muted">{headline(p)}</p>
					{#if p.state === 'failed' && !p.ways.length}<p class="mt-2 text-sm text-danger">{p.error}</p>{/if}
					<ul class="mt-2 divide-y divide-line">
						{#each shownWays(p.ways) as w (w.way)}
							{@const busy = asking[`${p.id}/${w.way}`]}
							<li class="flex flex-wrap items-center gap-x-3 gap-y-1 py-2" data-testid="way" data-way={w.way} data-state={w.state}>
								<div class="min-w-0 flex-1 basis-64">
									<p class="text-sm">{names[w.way]}</p>
									<p class="text-xs text-fg-2">{about(w, p)}</p>
									{#if w.state === 'failed' && w.error}<p class="text-xs text-danger">{w.error}</p>{/if}
									{#if w.fits === false && w.state !== 'merged'}
										<p class="text-xs text-danger">This server may not have the memory for it now. It says so before it starts, and nothing is lost.</p>
									{/if}
								</div>
								{#if underWay(w.state)}
									<span class="text-xs tabular-nums text-fg-2" aria-live="polite">{standing(w)}</span>
									<Button disabled={busy} aria-label="Stop: {names[w.way]}, {p.id}" onclick={() => act(p, w.way, stopPanorama)}>Stop</Button>
								{:else if w.state === 'merged'}
									{#if w.result?.key}
										<a href="/edit/{w.result.key}?back={encodeURIComponent('/send')}" class="inline-flex min-h-control items-center rounded-control border border-line bg-raised px-3 text-sm text-fg" aria-label="Open: {names[w.way]}, {p.id}">Open</a>
									{:else}
										<span class="text-xs text-fg-2">Filed{w.result?.path ? ` at ${w.result.path}` : ''}</span>
									{/if}
								{:else}
									<Button variant={w.way === 'phone' ? 'primary' : 'secondary'} disabled={busy} aria-label="{w.state === 'failed' ? 'Try again' : 'Make it'}: {names[w.way]}, {p.id}" onclick={() => act(p, w.way, mergePanorama)}>
										{w.state === 'failed' ? 'Try again' : w.way === 'phone' ? 'Merge it' : 'Make it'}
									</Button>
								{/if}
							</li>
						{/each}
					</ul>
					{#if p.unsent?.length && p.state === 'merged'}
						<p class="mt-2 text-xs text-fg-2">Your phone sent its picture, not its frames. Where it had to draw it smaller than they allow, it offers to send them too, and this server can then draw it larger.</p>
					{/if}
				</li>
			{/each}
		</ul>
		{#if older}<p class="mt-3 text-xs text-muted">{older} older {older === 1 ? 'panorama is' : 'panoramas are'} kept here too.</p>{/if}
	</section>
{/if}
