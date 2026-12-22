// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// When the credits show at start-up: on a device's first start, and again once an update changes the list (its
// hash, `CREDITS_HASH`, not its versions), then never until the next change. Always at /credits and in Settings.
import { CREDITS_HASH } from './hash';

/** The hash of the list this browser last showed, in localStorage. */
export const SEEN_KEY = 'tonality.credits.seen';
/** Set to "1" to show the credits under automation anyway: the credits smoke does. */
export const SHOW_UNDER_AUTOMATION_KEY = 'tonality.credits.automated';

/** Pages the credits never cover: signing in, the shortcut's setup, a pick shared with someone, the debug pages and
 *  the credits themselves. */
const NEVER = [/^\/signin(\/|$)/, /^\/setup(\/|$)/, /^\/pick\//, /^\/debug\//, /^\/credits(\/|$)/];
/** The pages a start begins at, where a changed list may show: a deep link is never held up by an update's. */
const HOME = ['/', '/photos', '/videos'];

function storage(): Storage | null {
	try {
		return localStorage;
	} catch {
		return null;
	}
}

/**
 * Whether the credits are due before `url`: `first` for a device's first start (any page but those above), `changed`
 * for a list changed since they were last shown (Home only), or null. Never under automation (`navigator.webdriver`:
 * the tests open pages directly) unless asked, and never with `?credits=skip`.
 */
export function creditsDue(url: URL): 'first' | 'changed' | null {
	const store = storage();
	if (!store || url.searchParams.get('credits') === 'skip') return null;
	if (navigator.webdriver && store.getItem(SHOW_UNDER_AUTOMATION_KEY) !== '1') return null;
	if (NEVER.some((r) => r.test(url.pathname))) return null;
	const seen = store.getItem(SEEN_KEY);
	if (seen === CREDITS_HASH) return null;
	if (seen === null) return 'first';
	return HOME.includes(url.pathname) ? 'changed' : null;
}

/** The credits have been shown and read through: not again until the list changes. */
export function creditsSeen() {
	storage()?.setItem(SEEN_KEY, CREDITS_HASH);
}

/**
 * Whether the person may see the app now, or must sign in first: the sign-in comes before the credits, which then
 * show on the page it leads back to. A server without sign-in has no `/api/session` (404) or says it isn't needed.
 */
export async function signedInOrOpen(): Promise<boolean> {
	try {
		const r = await fetch('/api/session');
		return r.status !== 401;
	} catch {
		return true;
	}
}
