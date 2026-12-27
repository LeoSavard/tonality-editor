<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Export: saves the edit first, creates a job, and follows it over Server-Sent Events, then hands the finished
file to this device: on a desktop it downloads as soon as it is made; on a phone or tablet "Save to this device"
opens the share sheet, which only a tap may open. The render runs whether or not this page stays open. The format,
quality and size chosen are kept for the next export on this device; the colour space follows the editor's. -->
<script lang="ts">
	import { chipLook } from '$lib/ui/kit/look';
	import Info from '$lib/ui/kit/Info.svelte';
	import ExportDestination from '$lib/modules/immich/ExportDestination.svelte';
	type Settings = { format: 'jpeg' | 'png' | 'tiff'; quality: number; longEdge: number | null; colorSpace: 'srgb' | 'display-p3' | 'rec2020' };
	type Props = { assetKey: string; colorSpace: Settings['colorSpace']; prepare: () => Promise<string | null>; onclose: () => void };
	let { assetKey, colorSpace, prepare, onclose }: Props = $props();

	const SIZES: [string, number | null][] = [['Full size', null], ['4096 px', 4096], ['2048 px', 2048], ['1024 px', 1024]];
	const STAGES: Record<string, string> = { decode: 'Reading the RAW', demosaic: 'Demosaicing', develop: 'Developing', resample: 'Resizing', encode: 'Encoding', metadata: 'Copying metadata', upload: 'Uploading to Immich', stack: 'Stacking with the original' };
	/** Where the render goes besides this device, where a module offers somewhere (`immich`); none in the core. */
	let destination = $state<'immich' | 'device' | 'both' | undefined>(undefined);

	let settings = $state<Settings>(load());
	let phase = $state<'idle' | 'running' | 'done' | 'failed'>('idle');
	let stage = $state('');
	let overall = $state(0);
	let result = $state<{ file: string; download?: string | null; immichAssetId?: string | null } | null>(null);
	let error = $state('');
	let warning = $state('');
	let saving = $state(false);
	/** A desktop (a mouse that hovers): the file downloads by itself when it is made, with no share sheet. */
	const desktop = typeof matchMedia === 'function' && matchMedia('(hover: hover) and (pointer: fine)').matches;
	// Set when the render was started on a desktop: the file downloads as soon as it is made, instead of asking for
	// another click on a button that has just appeared.
	let thenSave = $state(false);
	/** The file was downloaded by itself: the button then offers it again. */
	let saved = $state(false);
	let source: EventSource | null = null;

	// The space comes from the editor (the settings page choice), so the export matches what was on screen;
	// the picker below still overrides it for one export.
	function load(): Settings {
		const base: Settings = { format: 'jpeg', quality: 92, longEdge: null, colorSpace };
		try {
			const s = JSON.parse(localStorage.getItem('tonality.export') ?? '');
			if (s && typeof s === 'object') return { ...base, ...s, colorSpace };
		} catch {}
		return base;
	}

	function follow(jobId: string) {
		source?.close();
		source = new EventSource(`/api/exports/${jobId}/events`);
		source.addEventListener('progress', (e) => {
			const d = JSON.parse((e as MessageEvent).data);
			stage = STAGES[d.stage] ?? d.stage;
			overall = d.overall;
		});
		source.addEventListener('done', (e) => {
			result = JSON.parse((e as MessageEvent).data);
			overall = 1;
			phase = 'done';
			source?.close();
			if (thenSave) {
				thenSave = false;
				saveToDevice(false);
			}
		});
		// The render succeeded, but something after them didn't — recording the version in the
		// sidecar, most often. Worth saying, not worth throwing the export away over.
		source.addEventListener('warning', (e) => {
			warning = JSON.parse((e as MessageEvent).data).message;
		});
		source.addEventListener('failed', (e) => {
			error = JSON.parse((e as MessageEvent).data).message;
			phase = 'failed';
			source?.close();
		});
	}

	/** Export with the sheet's settings; on a desktop the file is downloaded the moment it is made. */
	async function start() {
		try {
			localStorage.setItem('tonality.export', JSON.stringify(settings));
		} catch {}
		thenSave = desktop;
		saved = false;
		phase = 'running';
		stage = 'Saving your edit';
		overall = 0;
		error = '';
		warning = '';
		result = null;
		const etag = await prepare();
		if (!etag) {
			phase = 'failed';
			error = "The edit couldn't be saved, so there's nothing to export yet.";
			return;
		}
		const r = await fetch('/api/exports', {
			method: 'POST',
			headers: { 'content-type': 'application/json', 'idempotency-key': crypto.randomUUID() },
			body: JSON.stringify({ assetKey, editEtag: etag, ...settings, ...(destination ? { destination } : {}) })
		});
		if (!r.ok) {
			phase = 'failed';
			error = (await r.text()) || r.statusText;
			return;
		}
		const { jobId } = await r.json();
		follow(jobId);
	}

	/**
	 * Put the finished file on the device this page is running on. The share sheet is the one that ends in
	 * "Save Image" on a phone, so it's tried first (`share`, from a tap; never on a desktop); a browser without it —
	 * or one that refuses because the fetch cost us the user gesture — falls back to an ordinary download of the
	 * same URL.
	 */
	async function saveToDevice(share = !desktop) {
		if (!result?.download) return;
		saving = true;
		error = '';
		try {
			const r = await fetch(result.download);
			if (!r.ok) throw new Error((await r.text()) || r.statusText);
			const blob = await r.blob();
			const file = new File([blob], result.file, { type: blob.type || 'application/octet-stream' });
			if (share && navigator.canShare?.({ files: [file] })) {
				await navigator.share({ files: [file], title: result.file });
				return;
			}
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = result.file;
			a.click();
			saved = true;
			setTimeout(() => URL.revokeObjectURL(url), 30_000);
		} catch (e) {
			// Dismissing the share sheet is a choice, not a failure.
			if (e instanceof DOMException && e.name === 'AbortError') return;
			if (e instanceof DOMException && e.name === 'NotAllowedError') {
				window.location.href = result.download;
				return;
			}
			error = e instanceof Error ? e.message : String(e);
		} finally {
			saving = false;
		}
	}

	$effect(() => () => source?.close());
</script>

<div class="fixed inset-0 z-20 flex items-end justify-center bg-ground/60 lg:items-center" role="presentation" onclick={(e) => e.target === e.currentTarget && phase !== 'running' && onclose()}>
	<div class="w-full max-w-md rounded-t-xl bg-panel p-5 pb-[max(1.25rem,env(safe-area-inset-bottom))] lg:rounded-xl" role="dialog" aria-modal="true" aria-labelledby="export-title">
		<div class="mb-4 flex items-center justify-between">
			<h2 id="export-title" class="text-base font-medium">Export</h2>
			<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2 py-1 text-sm text-fg-2 hover:bg-raised" onclick={onclose}>{phase === 'running' ? 'Hide' : 'Close'}</button>
		</div>

		{#if phase === 'idle' || phase === 'failed'}
			<div class="grid gap-4 text-sm">
				<fieldset class="grid gap-2">
					<legend class="mb-1 text-xs text-fg-2">Format</legend>
					<div class="grid grid-cols-3 gap-2">
						{#each [['jpeg', 'JPEG'], ['png', 'PNG'], ['tiff', 'TIFF, 16-bit']] as [value, label] (value)}
							<button type="button" aria-pressed={settings.format === value} class="min-h-control rounded-control {chipLook(settings.format === value)}" onclick={() => (settings.format = value as Settings['format'])}>{label}</button>
						{/each}
					</div>
				</fieldset>
				{#if settings.format === 'jpeg'}
					<label class="grid gap-1" for="export-quality">
						<span class="flex justify-between text-xs text-fg-2"><span>Quality</span><span class="text-fg tabular-nums">{settings.quality}</span></span>
						<input id="export-quality" type="range" min="60" max="100" bind:value={settings.quality} class="h-8 accent-fg-2" />
					</label>
				{/if}
				<fieldset class="grid gap-2">
					<legend class="mb-1 text-xs text-fg-2">Size</legend>
					<div class="grid grid-cols-4 gap-2">
						{#each SIZES as [label, value] (label)}
							<button type="button" aria-pressed={settings.longEdge === value} class="min-h-control rounded-control text-xs {chipLook(settings.longEdge === value)}" onclick={() => (settings.longEdge = value)}>{label}</button>
						{/each}
					</div>
				</fieldset>
				<fieldset class="grid gap-2">
					<legend class="mb-1 text-xs text-fg-2">Colour</legend>
					<div class="grid grid-cols-3 gap-2">
						{#each [['srgb', 'sRGB'], ['display-p3', 'Display P3'], ['rec2020', 'Rec.2020']] as [value, label] (value)}
							<button type="button" aria-pressed={settings.colorSpace === value} class="min-h-control rounded-control {chipLook(settings.colorSpace === value)}" onclick={() => (settings.colorSpace = value as Settings['colorSpace'])}>{label}</button>
						{/each}
					</div>
					{#if settings.colorSpace === 'rec2020'}
						<p class="text-xs text-fg-2">Widest: for print or further editing. Best in a 16-bit TIFF. <Info term="colour-space" label="Rec.2020" /></p>
					{/if}
				</fieldset>
				<ExportDestination bind:value={destination} />
				{#if phase === 'failed'}<p class="text-danger">{error}</p>{/if}
				<button type="button" class="h-control rounded-control bg-fg font-medium text-ground" onclick={() => start()}>{phase === 'failed' ? 'Try again' : 'Export'}</button>
			</div>
		{:else if phase === 'running'}
			<div class="grid gap-2 text-sm" aria-live="polite">
				<p>{stage}…</p>
				<div class="h-1.5 overflow-hidden rounded-full bg-raised" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(overall * 100)}>
					<div class="h-full bg-fg transition-[width]" style:width="{Math.round(overall * 100)}%"></div>
				</div>
				<p class="text-xs text-fg-2">The render continues if you leave this page.</p>
			</div>
		{:else if result}
			<div class="grid gap-3 text-sm" aria-live="polite">
				<p>Exported <span class="font-mono">{result.file}</span>{result.immichAssetId ? ', into Immich, stacked with the original' : ''}.{saved ? ' Downloaded.' : ''}</p>
				{#if warning}<p class="text-warning">{warning}</p>{/if}
				{#if error}<p class="text-danger">{error}</p>{/if}
				{#if result.download}
					<button type="button" class="h-control rounded-control bg-fg font-medium text-ground disabled:opacity-60" disabled={saving} onclick={() => saveToDevice()}>
						{saving ? 'Preparing…' : saved ? 'Download again' : 'Save to this device'}
					</button>
				{/if}
			</div>
		{/if}
	</div>
</div>
