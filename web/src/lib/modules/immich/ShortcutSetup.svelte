<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The iPhone shortcut that opens a photo shared from Immich here (module `immich`): how to build it, with this
server's own address in the link. -->
<script lang="ts">
	const origin = typeof location !== 'undefined' ? location.origin : '';
	let copied = $state('');

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			copied = text;
			setTimeout(() => copied === text && (copied = ''), 1500);
		} catch {
			copied = '';
		}
	}
</script>

{#snippet chip(text: string)}
	<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center inline-flex max-w-full items-center gap-2 rounded-control bg-raised px-2 py-1 font-mono text-xs break-all text-fg" onclick={() => copy(text)}>
		<span>{text}</span><span class="shrink-0 text-fg-2">{copied === text ? 'Copied' : 'Copy'}</span>
	</button>
{/snippet}

<p class="mt-2 text-sm text-fg-2">Share a photo from Immich to open it here. Set up once: about five minutes.</p>

<ol class="mt-6 grid gap-5 text-sm [counter-reset:step]">
	<li class="grid gap-1">
		<p><strong>New shortcut.</strong> In Shortcuts, tap <strong>+</strong>. Name it <em>Edit in Tonalité</em>.</p>
		<p>Tap the <strong>ⓘ</strong> (Details) button and turn on <strong>Show in Share Sheet</strong>.</p>
		<p>Set <strong>Receive</strong> to <em>Images</em> and <em>Files</em> only.</p>
	</li>
	<li class="grid gap-1">
		<p><strong>Date.</strong> Add <em>Get Details of Images</em> → <em>Date Taken</em> from <em>Shortcut Input</em>.</p>
		<p>Add <em>Format Date</em>: Date Format <em>ISO 8601</em>, with <em>Include ISO 8601 Time</em> on.</p>
	</li>
	<li class="grid gap-1">
		<p><strong>Name.</strong> Add <em>Get Details of Files</em> → <em>Name</em> from <em>Shortcut Input</em>.</p>
		<p>Add <em>URL Encode</em> on that name.</p>
	</li>
	<li class="grid gap-1">
		<p><strong>Size.</strong> Add <em>Get Details of Files</em> → <em>File Size</em>.</p>
		<p>Add <em>Format File Size</em>: Format <em>Bytes</em>, with <em>Include Units</em> off.</p>
	</li>
	<li class="grid gap-1">
		<p><strong>Fingerprint.</strong> Add <em>Generate Hash</em>: type <em>SHA1</em>, of <em>Shortcut Input</em>.</p>
	</li>
	<li class="grid gap-2">
		<p><strong>Link.</strong> Add <em>URL</em>. Paste each piece in order, then its variable from the bar above the keyboard:</p>
		<div class="grid gap-1.5 pl-1">
			<div class="flex flex-wrap items-center gap-2">{@render chip(`${origin}/open?sha1=`)} <span class="text-fg-2">then <em>Hash</em></span></div>
			<div class="flex flex-wrap items-center gap-2">{@render chip('&name=')} <span class="text-fg-2">then <em>URL Encoded Text</em></span></div>
			<div class="flex flex-wrap items-center gap-2">{@render chip('&taken=')} <span class="text-fg-2">then <em>Formatted Date</em></span></div>
			<div class="flex flex-wrap items-center gap-2">{@render chip('&size=')} <span class="text-fg-2">then <em>File Size</em></span></div>
		</div>
	</li>
	<li class="grid gap-1">
		<p><strong>Open.</strong> Add <em>Open URLs</em> with the <em>URL</em> from the previous step. Tap <strong>Done</strong>.</p>
	</li>
	<li class="grid gap-1">
		<p><strong>Try it.</strong> In Immich, open a RAW photo → Share → <em>Edit in Tonalité</em>.</p>
		<p>The first time, Shortcuts asks to share and open the link: allow both.</p>
		<p>Tonalité opens in Safari, so stay signed in there.</p>
	</li>
</ol>

<p class="mt-6 rounded bg-panel p-3 text-xs text-fg-2">
	Reached over a VPN such as Tailscale? Connect it on the iPhone first. If the date can't be read, Tonalité finds the photo by its name and fingerprint.
</p>
