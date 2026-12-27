<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Settings → Storage (`./storage.ts`; docs/UI.md, "Storage"; docs/VIDEO.md, "Storage settings"): where each kind of what is
sent here is filed — photos, a camera's clips, the phone's takes, the phone's films and pictures. Each kind is a row with
where its next file would land; opened, its folder (chips), its scheme (By day, By month, By year, All in one folder,
each with its example, or Custom), the months' language where the scheme names months, and the example as it is
edited, which the server renders. Save sends what changed. Read only, with who may change them, for anyone else; a kind
Immich files is shown, never changed. Nothing where the server files nothing sent to it. -->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import { example, load, namesMonths, save, type Kind, type Scheme, type StorageSettings, type Stored } from './storage';

	let settings = $state<StorageSettings | null>(null);
	/** Each kind's scheme as it is being edited. */
	let drafts = $state<Partial<Record<Kind, Scheme>>>({});
	/** Whether a kind's scheme is written by hand rather than chosen. */
	let custom = $state<Partial<Record<Kind, boolean>>>({});
	/** What the server says of each draft: its example, or why it can't be saved; and each preset's example. */
	let shown = $state<Partial<Record<Kind, { example: string | null; why: string | null; presets: (string | null)[] }>>>({});
	let status = $state<'idle' | 'saving' | 'saved' | 'failed'>('idle');
	let error = $state('');

	const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

	function take(s: StorageSettings) {
		settings = s;
		drafts = {};
		custom = {};
		shown = {};
		for (const k of s.kinds) {
			if (k.immich && k.template === null) continue;
			// A kind with no folder yet starts from the first preset, its folder to choose.
			const template = k.template ?? k.presets[0]?.template ?? '{{filename}}';
			drafts[k.kind] = { folder: k.folder, template, monthLocale: k.monthLocale ?? 'en' };
			custom[k.kind] = !k.presets.some((p) => p.template === template);
		}
	}

	onMount(async () => {
		try {
			const s = await load();
			if (s) take(s);
		} catch (e) {
			error = message(e);
		}
	});

	const timers: Partial<Record<Kind, ReturnType<typeof setTimeout>>> = {};
	const asking: Partial<Record<Kind, AbortController>> = {};
	onDestroy(() => {
		for (const t of Object.values(timers)) clearTimeout(t);
		for (const c of Object.values(asking)) c?.abort();
	});

	/** A kind's draft changed: its example is asked of the server once the typing stops. A folder Immich files keeps
	 * Immich's scheme. */
	function edit(k: Stored, change: Partial<Scheme>) {
		const d = { ...drafts[k.kind]!, ...change };
		const own = k.folders.find((f) => f.name === d.folder)?.own;
		drafts[k.kind] = own ? { ...own } : d;
		clearTimeout(timers[k.kind]);
		timers[k.kind] = setTimeout(() => ask(k, drafts[k.kind]!), 250);
	}

	async function ask(k: Stored, d: Scheme) {
		asking[k.kind]?.abort();
		const c = new AbortController();
		asking[k.kind] = c;
		// The presets' examples change with the folder and the months' language.
		const same = d.folder === k.folder && d.monthLocale === (k.monthLocale ?? 'en');
		const presets = same
			? Promise.resolve(k.presets.map((p) => p.example))
			: Promise.all(k.presets.map((p) => example(k.kind, { ...d, template: p.template }, c.signal).then((x) => x.example, () => null)));
		try {
			const [one, each] = await Promise.all([example(k.kind, d, c.signal), presets]);
			shown[k.kind] = { example: one.example, why: null, presets: each };
		} catch (e) {
			if (c.signal.aborted) return;
			shown[k.kind] = { example: null, why: message(e), presets: await presets.catch(() => k.presets.map((p) => p.example)) };
		}
	}

	function changed(k: Stored): boolean {
		const d = drafts[k.kind];
		if (!d || !d.folder) return false;
		return d.folder !== k.folder || d.template !== k.template || d.monthLocale !== (k.monthLocale ?? 'en');
	}
	const edited = $derived(settings?.kinds.filter(changed) ?? []);
	const refused = $derived(edited.some((k) => shown[k.kind]?.why));

	async function store(kinds: Partial<Record<Kind, Scheme | null>>) {
		status = 'saving';
		error = '';
		try {
			take(await save(kinds));
			status = 'saved';
			setTimeout(() => status === 'saved' && (status = 'idle'), 1500);
		} catch (e) {
			error = message(e);
			status = 'failed';
		}
	}
</script>

{#if settings}
	<section class="mt-8" aria-labelledby="storage-heading" data-testid="storage">
		<h2 id="storage-heading" class="flex items-center gap-1 text-sm font-medium">Storage <Info term="storage-scheme" label="where files go" /></h2>
		<p class="mt-1 text-sm text-fg-2">Where files sent to this server are filed, for each kind.</p>
		{#if !settings.mayChange}<p class="mt-1 text-xs text-muted" data-testid="storage.who">{settings.who}</p>{/if}
		<ul class="mt-3 grid gap-2" aria-label="Where each kind goes">
			{#each settings.kinds as k (k.kind)}
				{@const d = drafts[k.kind]}
				{@const s = shown[k.kind]}
				{@const own = d ? k.folders.find((f) => f.name === d.folder)?.own : null}
				{@const lands = d && changed(k) ? (s ? (s.example ?? '') : '…') : k.example}
				<li class="rounded-card border border-line bg-raised text-sm" data-testid="storage.{k.kind}">
					{#if settings.mayChange && d}
						<details>
							<summary class="flex min-h-control cursor-pointer flex-col justify-center gap-0.5 px-3 py-2">
								<span class="font-medium">{k.label}{changed(k) ? ' · not saved' : ''}</span>
								<span class="text-xs text-fg-2 [overflow-wrap:anywhere]" data-testid="storage.{k.kind}.example">{lands}</span>
							</summary>
							<div class="grid gap-3 px-3 pb-3">
								{#if k.folders.length > 1 || !k.folder}
									<div class="flex flex-wrap items-center gap-2" role="radiogroup" aria-label="Folder for {k.label.toLowerCase()}">
										{#each k.folders as f (f.name)}
											<Chip checked={d.folder === f.name} onclick={() => edit(k, { folder: f.name })}>{f.name}</Chip>
										{/each}
									</div>
								{:else}
									<p class="text-xs text-fg-2">Into {d.folder}, this server's only folder for them.</p>
								{/if}
								{#if own}
									<p class="text-xs text-fg-2">Immich files these by its own scheme: <span class="font-mono [overflow-wrap:anywhere]">{own.template}</span></p>
								{:else}
									<div class="grid gap-1" role="radiogroup" aria-label="Scheme for {k.label.toLowerCase()}">
										{#each k.presets as p, i (p.name)}
											{@const on = !custom[k.kind] && d.template === p.template}
											<button
												type="button"
												role="radio"
												aria-checked={on}
												class="rounded-control border px-3 py-2 text-left {on ? 'border-pick bg-pick-ground' : 'border-line bg-panel'}"
												onclick={() => {
													custom[k.kind] = false;
													edit(k, { template: p.template });
												}}
											>
												<span class="block">{p.name}</span>
												<span class="mt-0.5 block text-xs text-fg-2 [overflow-wrap:anywhere]">{s?.presets[i] ?? p.example ?? ''}</span>
											</button>
										{/each}
										<button
											type="button"
											role="radio"
											aria-checked={!!custom[k.kind]}
											class="rounded-control border px-3 py-2 text-left {custom[k.kind] ? 'border-pick bg-pick-ground' : 'border-line bg-panel'}"
											onclick={() => (custom[k.kind] = true)}
										>
											<span class="block">Custom</span>
											<span class="mt-0.5 block text-xs text-fg-2">Folders from the date, then the file's own name.</span>
										</button>
									</div>
									{#if custom[k.kind]}
										<label class="grid gap-1 text-xs text-fg-2">
											Scheme
											<input
												class="min-h-control w-full rounded-control border border-line bg-panel px-2 font-mono text-base text-fg"
												autocapitalize="off"
												autocomplete="off"
												spellcheck="false"
												value={d.template}
												oninput={(e) => edit(k, { template: e.currentTarget.value })}
												data-testid="storage.{k.kind}.template"
											/>
										</label>
									{/if}
									{#if namesMonths(d.template)}
										<label class="flex min-h-control items-center justify-between gap-3 text-xs text-fg-2">
											Months in
											<select class="min-h-control rounded-control border border-line bg-panel px-2 text-base text-fg" value={d.monthLocale} onchange={(e) => edit(k, { monthLocale: e.currentTarget.value })}>
												{#each settings.languages as l (l.code)}<option value={l.code}>{l.name}</option>{/each}
											</select>
										</label>
									{/if}
								{/if}
								<p class="text-xs" aria-live="polite">
									{#if s?.why && changed(k)}<span class="text-warning" role="alert">{s.why}</span>{:else}<span class="text-fg-2">Next file: </span><span class="[overflow-wrap:anywhere]">{lands}</span>{/if}
								</p>
								{#if k.setHere}
									<Button class="justify-self-start" disabled={status === 'saving'} onclick={() => store({ [k.kind]: null })}>Use the configuration's{k.configured ? ` (${k.configured.folder})` : ''}</Button>
								{/if}
							</div>
						</details>
					{:else}
						<div class="flex min-h-control flex-col justify-center gap-0.5 px-3 py-2">
							<span class="font-medium">{k.label}</span>
							<span class="text-xs text-fg-2 [overflow-wrap:anywhere]" data-testid="storage.{k.kind}.example">{k.example}</span>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if settings.mayChange}
			<div class="mt-3 flex flex-wrap items-center gap-3">
				<Button variant="primary" disabled={!edited.length || refused || status === 'saving'} onclick={() => store(Object.fromEntries(edited.map((k) => [k.kind, drafts[k.kind]!])))}>Save</Button>
				<span class="text-sm text-fg-2" role="status">{#if status === 'saving'}Saving…{:else if status === 'saved'}Saved{:else if status === 'failed'}Not saved: {error}{/if}</span>
			</div>
			<p class="mt-2 text-xs text-muted">Only what arrives next follows a change; nothing already filed moves.</p>
		{/if}
	</section>
{:else if error}
	<p class="mt-8 text-sm text-warning" role="alert">Storage: {error}</p>
{/if}
