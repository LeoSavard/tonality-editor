// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The channels' tool as the editor and the history read it (`tonality_color::channels`): four columns, a block in each.
import type { Backdrop } from '$lib/generated/edit/Backdrop';
import type { Channel } from '$lib/generated/edit/Channel';
import type { Channels } from '$lib/generated/edit/Channels';

/** The columns, in the owner's order (2026-12-24). */
export const COLUMNS: Channel[] = ['alpha', 'green', 'red', 'blue'];
export const CHANNEL_NAMES: Record<Channel, string> = { alpha: 'Alpha', green: 'Green', red: 'Red', blue: 'Blue' };

export const freshChannels = (): Channels => ({ alpha: 'alpha', green: 'green', red: 'red', blue: 'blue', off: [], stage: 'picture', background: { hue: 0, saturation: 0, luminance: 0 }, fill: true });

/** Nothing said: no field in the edit, which then reads as one made before the tool existed. */
export const channelsAtRest = (c: Channels): boolean => JSON.stringify({ ...freshChannels(), ...c }) === JSON.stringify(freshChannels());

/** The block in one column and the block in another trade places, so each column always holds one. */
export function tradeChannels(c: Channels, from: Channel, to: Channel): Channels {
	return { ...c, [to]: c[from], [from]: c[to] };
}

/** The block carrying `channel` turned off, or back on; kept in the columns' order, so an edit reads one way. */
export function toggleChannel(c: Channels, channel: Channel): Channels {
	return { ...c, off: COLUMNS.filter((k) => c.off.includes(k) !== (k === channel)) };
}

/** The luminance a colour picked on the wheel is given where there was none to see it by. */
const SEEN = 50;

/**
 * The background after a change of its wheel or slider. Black and white hold no colour, and the background starts black:
 * a colour picked there would stay black whatever it was (the owner, 2026-12-25), so it takes Luminance to the middle.
 * Only a pick does: the slider goes to either end and stays.
 */
export function pickBackdrop(was: Backdrop, next: Backdrop): Backdrop {
	const picked = next.saturation > 0 && (next.hue !== was.hue || next.saturation !== was.saturation);
	return picked && (next.luminance <= 0 || next.luminance >= 100) ? { ...next, luminance: SEEN } : next;
}

/** What the columns show: "Red shows blue", "Green off". Empty with every block at home and on. */
export function channelSentence(c: Channels): string[] {
	return COLUMNS.flatMap((k) => (c.off.includes(c[k]) ? [`${CHANNEL_NAMES[k]} off`] : c[k] === k ? [] : [`${CHANNEL_NAMES[k]} shows ${c[k]}`]));
}

/** What a change to the tool did, for the history. */
export function describeChannels(from: Channels | undefined, to: Channels | undefined): string[] {
	const [a, b] = [from ?? freshChannels(), to ?? freshChannels()];
	const out: string[] = [];
	const [was, is] = [channelSentence(a), channelSentence(b)];
	if (was.join() !== is.join()) out.push(is.length ? is.join(', ') : 'Channels in their places');
	if (a.stage !== b.stage) out.push(b.stage === 'photosites' ? 'Channels on the photosites' : 'Channels on the finished picture');
	if (a.fill !== b.fill) out.push(b.fill ? 'Background colour' : 'No background fill');
	else if (JSON.stringify(a.background) !== JSON.stringify(b.background)) out.push('Background colour');
	return out;
}
