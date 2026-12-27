<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Send footage from a computer's Terminal (docs/SEND.md; `$lib/modules/push`): the command-line tool that sends a card,
a drive or a folder through the same routes as this page. *Set up a computer* makes a pairing code
(`POST /api/devices/pairings`) and shows the one line that installs the tool and pairs the computer with it, to copy
into that computer's Terminal, and what comes next: the computer is given library access in Settings → Devices by
hand, as a phone is (the owner, 2026-12-27), before it can send; then the tool's commands. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import Button from '$lib/ui/kit/Button.svelte';

	/** Mirrors `tonality_api::devices::PairingCode`, with `install` the line for a computer. */
	type Pairing = { code: string; server: string; expiresIn: number; install?: string };

	let pairing = $state<Pairing | null>(null);
	let left = $state(0);
	let error = $state('');
	let copied = $state(false);
	let timer: ReturnType<typeof setInterval> | undefined;
	onDestroy(() => clearInterval(timer));

	async function setUp() {
		error = '';
		const r = await fetch('/api/devices/pairings', { method: 'POST' }).catch(() => null);
		if (!r?.ok) {
			error = r ? await r.text() : 'The server did not answer.';
			return;
		}
		pairing = await r.json();
		left = pairing!.expiresIn;
		clearInterval(timer);
		timer = setInterval(() => {
			left -= 1;
			if (left <= 0) {
				clearInterval(timer);
				pairing = null;
			}
		}, 1000);
	}

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			copied = true;
			setTimeout(() => (copied = false), 1500);
		} catch {
			copied = false;
		}
	}

	const minutes = $derived(`${Math.floor(left / 60)}:${String(left % 60).padStart(2, '0')}`);
</script>

{#snippet command(text: string, what: string)}
	<li class="grid gap-0.5 sm:grid-cols-[minmax(0,14rem)_1fr] sm:gap-3">
		<code class="font-mono text-xs break-all text-fg select-all">{text}</code>
		<span class="text-xs text-fg-2">{what}</span>
	</li>
{/snippet}

<details class="mt-4 rounded-card bg-panel" data-testid="terminal">
	<summary class="flex min-h-control cursor-pointer items-center px-4 text-sm">From a computer's Terminal</summary>
	<div class="space-y-3 px-4 pb-4 text-sm">
		<p class="max-w-prose text-fg-2">
			On a Mac or a Linux computer, <code class="font-mono text-xs">tonality-send</code> sends a camera's card, a drive or any folder the same way as this page, by its number among the cards and drives plugged in. It needs nothing installed beforehand: it runs in the Terminal.
		</p>
		{#if pairing?.install}
			<div class="rounded-card border border-line bg-raised p-3" role="group" aria-label="Install line">
				<p>In the Terminal of the computer to send from, paste this line and press Return:</p>
				<button type="button" class="mt-2 flex w-full min-h-control items-start gap-2 rounded-control bg-ground px-2 py-2 text-left font-mono text-xs break-all text-fg" onclick={() => copy(pairing!.install!)} data-testid="install-line">
					<span class="min-w-0 flex-1 select-all">{pairing.install}</span><span class="shrink-0 font-sans text-fg-2">{copied ? 'Copied' : 'Copy'}</span>
				</button>
				<p class="mt-2 text-xs text-fg-2">It installs <code class="font-mono">tonality-send</code> and pairs that computer with this server.</p>
				<p class="mt-1 text-xs text-fg" data-testid="library-step">
					Then give it library access in <a class="underline" href="/settings#devices-heading">Settings → Devices</a>: tick <em>Can open this server's photos and films</em> beside it (it shows as the computer's name, then “(tonality-send)”), and run <code class="font-mono">tonality-send</code> again. Until then it can't send.
				</p>
				<p class="mt-1 text-xs text-fg-2" role="timer">The line works once, for {minutes} more.</p>
				<Button class="mt-2" onclick={() => (pairing = null)}>Done</Button>
			</div>
		{:else}
			<Button onclick={setUp}>Set up a computer…</Button>
		{/if}
		<ul class="grid gap-1.5" aria-label="Its commands">
			{@render command('tonality-send list', 'The cards and drives plugged in, by number.')}
			{@render command('tonality-send --dry-run 1', 'What the first would send, and where each kind goes. Nothing is sent.')}
			{@render command('tonality-send 1', 'Send it. Stopped part way, the same line goes on where it stopped.')}
			{@render command('tonality-send ~/Pictures/Trip', 'Send a folder.')}
		</ul>
		{#if error}<p class="text-sm text-warning" role="alert">{error}</p>{/if}
	</div>
</details>
