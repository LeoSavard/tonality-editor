// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The server's event stream (`/api/events`; `tonality_api::events`, docs/DEVICES.md, "The event stream"): what
 * changed of this person's things on another device, as it happens. One `EventSource` for the page, opened by the
 * first listener and closed after the last: the timeline page and the photo editor hear through it alike. The browser
 * reconnects a dropped stream by itself, from the last event it heard; where the server can't say what was missed
 * (restarted, or too long away) every listener hears `null`, and fetches what it shows again.
 */

type Listener = (data: unknown) => void;

let source: EventSource | null = null;
const listeners = new Map<string, Set<Listener>>();
/** The kinds the stream is being listened to for, so a listener added after it opened still hears its kind. */
const heard = new Set<string>();

function open(): EventSource {
	if (source) return source;
	source = new EventSource('/api/events');
	source.addEventListener('reset', () => {
		for (const set of listeners.values()) for (const on of set) on(null);
	});
	for (const kind of heard) hear(source, kind);
	return source;
}

function hear(s: EventSource, kind: string) {
	s.addEventListener(kind, (m) => {
		const data = JSON.parse((m as MessageEvent).data);
		for (const on of listeners.get(kind) ?? []) on(data);
	});
}

/**
 * Hear the server's events of `kind` (`timeline`, `edit`): `on` with each one's data, and with `null` where the
 * server can't say what was missed, so everything shown should be fetched again. Answers the function that stops
 * listening; the stream closes with its last listener.
 */
export function listen<T>(kind: string, on: (e: T | null) => void): () => void {
	const set = listeners.get(kind) ?? new Set();
	listeners.set(kind, set);
	const listener = on as Listener;
	set.add(listener);
	if (!heard.has(kind)) {
		heard.add(kind);
		if (source) hear(source, kind);
	}
	open();
	return () => {
		set.delete(listener);
		if (set.size) return;
		listeners.delete(kind);
		if (listeners.size) return;
		source?.close();
		source = null;
	};
}
