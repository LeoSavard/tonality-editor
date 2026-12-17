<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
How much room the videos folder has for the phone's footage (module `devices`, `GET /api/devices/footage`): the
allowance and what is used of it where there is one, else the disk's room. Nothing without a videos folder. With
`editable` (Settings → Devices), the server's administrator sets the allowance there (`PUT`), over the
configuration's `[devices] videos_quota`. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';

	type Space =
		| {
				videos: true;
				free: number;
				quota: number;
				used: number;
				left: number;
				quotaGb: number;
				setHere: boolean;
				configGb: number;
				mayChange: boolean;
		  }
		| { videos: false };

	let { class: klass = '', editable = false }: { class?: string; editable?: boolean } = $props();
	let space = $state<Space | null>(null);
	let wanted = $state('');
	let saving = $state(false);
	let error = $state('');

	function take(s: Space | null) {
		space = s;
		if (s?.videos) wanted = String(s.quotaGb);
	}

	onMount(async () => {
		try {
			const r = await fetch('/api/devices/footage');
			take(r.ok ? await r.json() : null);
		} catch {
			space = null;
		}
	});

	async function set(quotaGb: number | null) {
		saving = true;
		error = '';
		try {
			const r = await fetch('/api/devices/footage', {
				method: 'PUT',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({ quotaGb })
			});
			if (!r.ok) throw new Error((await r.text()) || r.statusText);
			take(await r.json());
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
		saving = false;
	}

	function size(n: number): string {
		const gb = n / 2 ** 30;
		if (gb >= 1000) return `${(gb / 1024).toFixed(1)} TB`;
		return gb < 10 ? `${gb.toFixed(1)} GB` : `${Math.round(gb)} GB`;
	}
	const full = $derived(space?.videos === true && space.left < 2 ** 30);
	const valid = $derived(/^\d+$/.test(wanted.trim()));
	const changed = $derived(space?.videos === true && valid && Number(wanted) !== space.quotaGb);
</script>

{#if space?.videos}
	<p class="max-w-prose text-sm {full ? 'text-warning' : 'text-fg-2'} {klass}" role="status">
		{#if space.quota > 0}
			Phone footage: {size(space.used)} used of the {size(space.quota)} it may take here · {size(space.left)} left{full ? ': new takes are refused until some are removed or the allowance is raised' : ''}.
		{:else}
			Room for phone footage: {size(space.left)} left on the videos folder's disk{full ? ': new takes are refused until there is more' : ''} · {size(space.used)} used by takes.
		{/if}
	</p>
	{#if editable && space.mayChange}
		<form
			class="mt-2 flex flex-wrap items-center gap-2 text-sm"
			onsubmit={(e) => {
				e.preventDefault();
				if (valid) set(Number(wanted));
			}}
		>
			<label class="flex items-center gap-2">
				Phone footage may take
				<input
					class="min-h-control w-24 rounded-control border border-line bg-raised px-2 text-base text-fg tabular-nums"
					inputmode="numeric"
					aria-describedby="footage-allowance-hint"
					bind:value={wanted}
				/>
				GB
			</label>
			<Button type="submit" disabled={!changed || saving}>Save</Button>
			{#if space.setHere}
				<Button type="button" disabled={saving} onclick={() => set(null)}>Use the configuration's ({space.configGb ? `${space.configGb} GB` : 'none'})</Button>
			{/if}
		</form>
		<p id="footage-allowance-hint" class="mt-1 max-w-prose text-xs text-muted">
			0 for no allowance but the disk's. Counts every phone's takes, and what is developed beside them; a take that would go past it is refused before it is sent.
		</p>
		{#if error}<p class="mt-1 text-sm text-warning" role="alert">{error}</p>{/if}
	{/if}
{/if}
