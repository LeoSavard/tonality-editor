// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// One photo's edit as the editor holds it: loading it, saving it as a version in the sidecar's history
// (DESIGN.md §4, "Edit history"), the per-device draft, in-session undo, and the version tools. Nothing here
// draws: the page passes hooks for what follows a change on screen.
import { api, HttpError } from '$lib/api';
import { listen } from '$lib/events';
import { clearDraft, loadDraft, saveDraft, type Draft } from '$lib/state/drafts';
import { reaction, type EditChanged } from '$lib/state/edit-events';
import { mayKeepAlive, retryDelay } from '$lib/editor/save-status';
import { PICKS, startingGeometry } from '$lib/state/edit-view';
import { UndoStack } from '$lib/state/undo';
import type { EditParams, HistoryState, LensProfile, UserCrop } from '$lib/types';

/** What `GET`/`PUT …/edit` and a checkout answer. */
/** Whether a sidecar can be written beside the photo, and why not (`tonality_xmp::WriteAccess`). */
export type WriteAccess = 'ok' | 'read-only' | 'denied';

export type EditState = { edit: EditParams; etag: string; head: string; readOnly: boolean; writable?: boolean; write?: WriteAccess; exports: unknown[]; forked?: boolean; merged?: Merged; conflict?: Conflict; savedFor?: string; copy?: VirtualCopy; copies?: VirtualCopy[]; clamped?: string[] };

/** Mirrors `tonality_xmp::Merged`: a save from an older version, put together with what was saved since. `from` is the head it found, then its own node. */
export type Merged = { node: string; from: [string, string] };

/** Mirrors `tonality_xmp::Conflict`: settings both sides changed differently. A value is null at its default. */
export type Conflict = { base: string; theirs: string; yours: string; settings: { path: string; base: unknown; theirs: unknown; yours: unknown }[] };

/** Mirrors `tonality_xmp::VirtualCopy`: another entry for the same photo, a head of its own in its history (module `copies`). */
export type VirtualCopy = { id: string; name: string; head: string };

export type SessionHooks = {
	/** The edit changed: develop it again. */
	redraw: () => void;
	/** A change is final (a gesture ended, a version opened): where the server renders, ask it now. */
	settled: () => void;
	/** The version compared against changed. */
	compared: () => void;
	error: (message: string) => void;
};

/** A pause after a gesture saves a checkpoint, so the history keeps up without anyone pressing Save. */
const CHECKPOINT_MS = 4000;

export class EditSession {
	edit = $state<EditParams | null>(null);
	readOnly = $state(false);
	/** False when the photo's folder can't take a sidecar: said up front rather than at the first save. */
	writable = $state(true);
	/** Why it can't: a read-only mount, which no permission helps, or a refused permission. */
	write = $state<WriteAccess>('ok');
	dirty = $state(false);
	saving = $state(false);
	restoredDraft = $state(false);
	/** The last save failed, and why; cleared by the next that works. A retry is planned meanwhile. */
	saveFailed = $state<string | null>(null);
	/** Seconds until that retry. */
	retryIn = $state<number | null>(null);
	/** The browser says there is no network: saves wait for it. */
	offline = $state(typeof navigator !== 'undefined' && navigator.onLine === false);
	/**
	 * Changes this device kept as a draft of a version that is no longer current — another device saved the photo
	 * meanwhile. Not applied, not dropped: the person keeps them (on top of the other version, which stays in
	 * History) or discards them.
	 */
	staleDraft = $state<Draft | null>(null);
	/** Another device saved since this one loaded: both versions were kept, as branches. */
	forked = $state(false);
	/** Another device saved since this one loaded, and its changes were put together with this one's. */
	merged = $state(false);
	/** The last save's values that were outside their controls' ranges, by their paths in the edit, which the server
	 *  kept to them (DESIGN.md §4, "Values kept to their range"); none here. Cleared when said. */
	clamped = $state<string[]>([]);
	/** The sidecar was last saved for a different file (its `sourceSha1`); cleared by the next save. */
	savedFor = $state<string | null>(null);
	/**
	 * Another device saved this photo while this one has changes unsaved (the event stream said so): nothing is read,
	 * the next save's merge puts the two together; cleared by that save. For the page to show, when it comes to it.
	 */
	behind = $state(false);
	canUndo = $state(false);
	canRedo = $state(false);
	versions = $state<HistoryState | null>(null);
	versionsBusy = $state(false);
	/** What pressing and holding the photo shows instead of the edit: a chosen version, or the original. */
	compare = $state<{ id: string; label: string; edit: EditParams } | null>(null);
	/** The virtual copy this is, and the photo's copies (DESIGN.md §15, "Virtual copies"; module `copies`). */
	copy = $state<VirtualCopy | null>(null);
	copies = $state<VirtualCopy[]>([]);

	private etag = '';
	/** The history node the edit on screen came from: what the next save names as its base. */
	private head = '';
	/** This tab, so the server folds its checkpoints together and never another device's. */
	private readonly session = globalThis.crypto?.randomUUID?.() ?? Math.random().toString(36).slice(2);
	private saveQueue: Promise<void> = Promise.resolve();
	private draftTimer: ReturnType<typeof setTimeout> | undefined;
	private checkpointTimer: ReturnType<typeof setTimeout> | undefined;
	private retryTimer: ReturnType<typeof setInterval> | undefined;
	private failures = 0;
	/** In-session undo: every gesture. The saved history is coarser — saves and checkpoints. */
	private undoStack = new UndoStack<EditParams | null>(null);
	/**
	 * Lens correction switched on by default for a photo never edited, without counting as a change: opening a
	 * photo must not write a sidecar. It is saved with the first real change, or before an export.
	 */
	private lensDefaulted = false;
	/** The same for the exposure the camera intended (`info.exposureIntent`, Fujifilm's DR modes). */
	private exposureDefaulted = false;
	/** The same for the crop the file asks for (`info.userCrop`: where a merged panorama's picture is whole). */
	private cropDefaulted = false;
	/** Stops hearing the event stream (`listen`); set while listening. */
	private stopHearing: (() => void) | undefined;

	constructor(
		private readonly key: string,
		private readonly hooks: SessionHooks
	) {}

	/**
	 * Take the edit the server holds, or this device's unsaved draft of it, the file's own lens correction, the
	 * exposure the camera intended, and the crop the file asks for.
	 */
	async begin(state: EditState, lensProfile: LensProfile | null | undefined, exposureIntent?: number | null, userCrop?: UserCrop | null) {
		this.edit = state.edit;
		this.etag = state.etag;
		this.head = state.head;
		this.readOnly = state.readOnly;
		this.savedFor = state.savedFor ?? null;
		this.write = state.write ?? (state.writable === false ? 'denied' : 'ok');
		this.writable = this.write === 'ok';
		this.copy = state.copy ?? null;
		this.copies = state.copies ?? [];
		const draft = await loadDraft(this.key);
		if (draft && JSON.stringify(draft.edit) !== JSON.stringify(state.edit)) {
			if (draft.baseEtag === state.etag) {
				this.edit = draft.edit;
				this.dirty = true;
				this.restoredDraft = true;
			} else if (!this.readOnly) {
				// Made on a version that has moved on: asked about, never dropped without a word.
				this.staleDraft = draft;
			}
		}
		// A photo never edited starts with the correction its file (or lensfun) provides (DESIGN.md §15).
		if (lensProfile && !this.edit!.lens && this.head === 'original' && !this.restoredDraft && !this.readOnly) {
			this.edit!.lens = { profile: lensProfile.id, distortion: 100, lateralCa: 100, vignetting: 100 };
			this.lensDefaulted = true;
		}
		// A photo never edited opens at the brightness the camera gave its own picture: Fujifilm's DR200 and DR400
		// expose the sensor one or two stops under and brighten the JPEG by as much. Shown as the Exposure value,
		// so the person sees where it came from.
		if (
			exposureIntent &&
			this.edit!.exposure.ev === 0 &&
			this.head === 'original' &&
			!this.restoredDraft &&
			!this.readOnly
		) {
			this.edit!.exposure = { ...this.edit!.exposure, ev: Math.round(exposureIntent * 100) / 100 };
			this.exposureDefaulted = true;
		}
		// A photo never edited whose file says where its picture is whole (a merged panorama's: the phone's merge keeps
		// what no frame saw, black, around it) opens cropped to that (the owner, 2026-12-23: a crop that can be
		// undone). A crop like any other from here on: the crop tool shows the rest, and its Reset gives it back.
		if (userCrop && !this.edit!.geometry && this.head === 'original' && !this.restoredDraft && !this.readOnly) {
			this.edit!.geometry = startingGeometry(userCrop);
			this.cropDefaulted = true;
		}
		this.undoStack = new UndoStack($state.snapshot(this.edit));
	}

	/** Continuous change during a gesture: redraw, mark unsaved, keep a device draft. */
	changed() {
		this.hooks.redraw();
		this.dirty = true;
		clearTimeout(this.checkpointTimer);
		clearTimeout(this.draftTimer);
		this.draftTimer = setTimeout(() => this.edit && saveDraft(this.key, { edit: $state.snapshot(this.edit), baseEtag: this.etag, savedAt: Date.now() }), 500);
	}

	/** A gesture ended: one undo step, and the moment to ask the server for a render where it renders. */
	committed() {
		if (this.edit) this.undoStack.commit($state.snapshot(this.edit));
		this.syncUndo();
		this.hooks.settled();
		this.scheduleCheckpoint();
	}

	undo() {
		this.restore(this.undoStack.undo());
	}

	redo() {
		this.restore(this.undoStack.redo());
	}

	private restore(state: EditParams | null) {
		if (!state || !this.edit) return;
		this.edit = state;
		this.changed();
		this.syncUndo();
		this.hooks.settled();
		this.scheduleCheckpoint();
	}

	private syncUndo() {
		this.canUndo = this.undoStack.canUndo;
		this.canRedo = this.undoStack.canRedo;
	}

	private scheduleCheckpoint() {
		clearTimeout(this.checkpointTimer);
		if (this.writable && !this.readOnly) this.checkpointTimer = setTimeout(() => this.commit(false, true), CHECKPOINT_MS);
	}

	/**
	 * Save the edit as a version in the photo's history. One PUT at a time, each sending the latest state: a
	 * call made while one is out waits for it and then saves whatever is still unsaved, instead of being
	 * dropped. `checkpoint` is the save a pause triggers; the server folds this tab's checkpoints together.
	 * `keepalive` lets it finish after the page is gone.
	 */
	commit(keepalive = false, checkpoint = false): Promise<void> {
		if (!checkpoint) clearTimeout(this.checkpointTimer);
		this.saveQueue = this.saveQueue.then(() => this.save(keepalive, checkpoint));
		return this.saveQueue;
	}

	private async save(keepalive: boolean, checkpoint: boolean) {
		if (!this.edit || !this.dirty || this.readOnly || !this.writable) return;
		this.saving = true;
		try {
			const sent = JSON.stringify($state.snapshot(this.edit));
			const put = (base: string) => {
				const body = JSON.stringify({ edit: JSON.parse(sent), base, checkpoint, session: this.session });
				// Browsers refuse a keepalive request over 64 KiB: a larger edit goes as an ordinary one, which usually
				// still finishes as the page hides, and the draft holds it either way.
				return api(`/api/assets/${this.key}/edit`, { method: 'PUT', keepalive: keepalive && mayKeepAlive(new Blob([body]).size), headers: { 'content-type': 'application/json' }, body });
			};
			let r: Response;
			try {
				r = await put(this.head);
			} catch (e) {
				// The version this page was built on isn't in the history any more: typically a page opened
				// before the server was updated, holding an id the new server never gave out. Save on top of
				// the current version instead of failing until a reload.
				if (!(e instanceof HttpError) || e.status !== 404) throw e;
				const current: EditState = await (await api(`/api/assets/${this.key}/edit`)).json();
				if (current.head === this.head) throw e;
				this.head = current.head;
				r = await put(this.head);
			}
			const state: EditState = await r.json();
			this.etag = state.etag;
			this.head = state.head;
			this.copies = state.copies ?? this.copies;
			this.forked ||= !!state.forked;
			this.savedFor = state.savedFor ?? null;
			this.lensDefaulted = false;
			this.exposureDefaulted = false;
			this.cropDefaulted = false;
			const unchanged = JSON.stringify($state.snapshot(this.edit)) === sent;
			if (state.merged) {
				this.merged = true;
				if (unchanged) {
					// The edit is now both sides': show it, as one more undo step, or the next save would undo theirs.
					this.edit = state.edit;
					this.undoStack.commit($state.snapshot(this.edit));
					this.syncUndo();
					this.hooks.redraw();
					this.hooks.settled();
				} else {
					// Moved on while the save was out: go on from this tab's own side, so the next save meets only
					// what the other side did and merges again.
					this.head = state.merged.from[1];
				}
			}
			if (state.clamped?.length) {
				// The server kept a value to its control's range: show what was kept (a slider here never goes past
				// its range; an edit from elsewhere, a preset or a paste can), and say so.
				this.clamped = state.clamped;
				if (unchanged && !state.merged) {
					this.edit = state.edit;
					this.undoStack.commit($state.snapshot(this.edit));
					this.syncUndo();
					this.hooks.redraw();
					this.hooks.settled();
				}
			}
			// Only what was sent is saved. A slider moved while the request was out used to be marked saved
			// here, and its draft cleared, so the change was lost without a word.
			if (unchanged) {
				this.dirty = false;
				this.restoredDraft = false;
				await clearDraft(this.key);
			} else {
				await saveDraft(this.key, { edit: $state.snapshot(this.edit), baseEtag: this.etag, savedAt: Date.now() });
			}
			if (this.versions) this.loadVersions();
			this.behind = false;
			this.saveFailed = null;
			this.failures = 0;
			this.stopRetry();
		} catch (e) {
			// Said on the status line, and tried again: no banner over the photo for a save that will happen.
			this.saveFailed = e instanceof Error ? e.message : String(e);
			this.planRetry();
		} finally {
			this.saving = false;
		}
	}

	/** Try a failed save again after 2, 4, 8… seconds (at most a minute), counting down on the status line. */
	private planRetry() {
		this.stopRetry();
		if (this.offline) return;
		let left = retryDelay(++this.failures);
		this.retryIn = left;
		this.retryTimer = setInterval(() => {
			left -= 1;
			this.retryIn = left;
			if (left > 0) return;
			this.stopRetry();
			this.commit();
		}, 1000);
	}

	private stopRetry() {
		clearInterval(this.retryTimer);
		this.retryTimer = undefined;
		this.retryIn = null;
	}

	/** The network came and went (`online`/`offline`): a save waiting for it goes as soon as it is back. */
	network(online: boolean) {
		this.offline = !online;
		if (!online) return this.stopRetry();
		if (this.dirty && this.saveFailed) this.commit();
	}

	/**
	 * Hear the server say this photo was saved elsewhere (`$lib/events`, the `edit` events of
	 * `tonality_api::events`): with nothing unsaved here, the edit is read again and shown, the view kept; with
	 * changes unsaved, nothing now (`behind`), the next save's merge handles it. Nothing before `begin` (the head
	 * isn't known), nothing twice; stopped by `end`, and called again where the page mounts again.
	 */
	listen() {
		if (this.stopHearing || !this.head) return;
		this.stopHearing = listen<EditChanged>('edit', (e) => this.heard(e));
	}

	/** The page is leaving this photo, or its canvas: stop hearing. */
	end() {
		this.stopHearing?.();
		this.stopHearing = undefined;
	}

	private heard(e: EditChanged | null) {
		// A version opened or deleted after here raises an event of this editor's own, at a head its answer brings.
		const busy = this.saving || this.versionsBusy;
		const what = reaction(e, { key: this.key, head: this.head, dirty: this.dirty, saving: busy });
		if (what === 'behind') this.behind = true;
		if (what === 'reload') void this.refresh();
	}

	/**
	 * Read the edit as the server now holds it, and show it: the version another device saved. Only where nothing
	 * here is unsaved, asked again once the answer is in, as a save may have begun meanwhile. The view stays; the
	 * in-session undo starts over from what is shown, as after a version opened.
	 */
	private async refresh() {
		if (this.dirty || this.saving || this.versionsBusy) return;
		let state: EditState;
		try {
			state = await (await api(`/api/assets/${this.key}/edit`)).json();
		} catch {
			// The next event, or the next save, says more.
			return;
		}
		if (this.dirty || this.saving || this.versionsBusy || state.head === this.head) return;
		this.edit = state.edit;
		this.etag = state.etag;
		this.head = state.head;
		this.readOnly = state.readOnly;
		this.savedFor = state.savedFor ?? null;
		this.copy = state.copy ?? this.copy;
		this.copies = state.copies ?? this.copies;
		this.lensDefaulted = false;
		this.exposureDefaulted = false;
		// Another device's save is what is shown now: no crop of the file's stands in for it any more.
		this.cropDefaulted = false;
		this.undoStack.reset($state.snapshot(this.edit));
		this.syncUndo();
		this.hooks.redraw();
		this.hooks.settled();
		if (this.versions) this.loadVersions();
	}

	/** Back to the edit as saved: this device's unsaved changes go, its draft with them. */
	async discardDraft() {
		try {
			const state: EditState = await (await api(`/api/assets/${this.key}/edit`)).json();
			this.edit = state.edit;
			this.etag = state.etag;
			this.head = state.head;
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
			return;
		}
		this.dirty = false;
		this.restoredDraft = false;
		this.saveFailed = null;
		this.stopRetry();
		clearTimeout(this.checkpointTimer);
		await clearDraft(this.key);
		this.undoStack.reset($state.snapshot(this.edit));
		this.syncUndo();
		this.hooks.redraw();
		this.hooks.settled();
	}

	/** Keep the changes left from before another device saved: on top of its version, which stays in History. */
	async keepStaleDraft() {
		const d = this.staleDraft;
		if (!d || !this.edit) return;
		this.staleDraft = null;
		this.edit = d.edit;
		this.changed();
		this.committed();
		await this.commit();
	}

	async dropStaleDraft() {
		this.staleDraft = null;
		await clearDraft(this.key);
	}

	/** Save if needed and return the ETag an export should pin, or null when saving failed. */
	async prepareExport(): Promise<string | null> {
		if (this.readOnly) return this.etag;
		// What's on screen is what gets exported: a correction switched on by default is saved first.
		if (this.lensDefaulted && this.edit?.lens) this.dirty = true;
		if (this.exposureDefaulted) this.dirty = true;
		if (this.cropDefaulted && this.edit?.geometry) this.dirty = true;
		// Always through the queue: a save already out has to land before its ETag is the one to pin.
		await this.commit();
		return this.dirty ? null : this.etag;
	}

	async loadVersions() {
		try {
			this.versions = await (await api(`/api/assets/${this.key}/history`)).json();
			// A compared version may have been folded into a later checkpoint; keep comparing only what exists.
			if (this.compare && !this.versions!.nodes.some((n) => n.id === this.compare!.id)) this.compare = null;
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		}
	}

	/** Make a version current. Unsaved changes are saved first, so opening something else never loses them. */
	async openVersion(id: string) {
		this.versionsBusy = true;
		try {
			await this.commit();
			if (this.dirty) return;
			const r = await api(`/api/assets/${this.key}/history/checkout`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ node: id }) });
			const state: EditState = await r.json();
			this.edit = state.edit;
			this.etag = state.etag;
			this.head = state.head;
			this.savedFor = state.savedFor ?? null;
			this.dirty = false;
			this.restoredDraft = false;
			await clearDraft(this.key);
			this.undoStack.reset($state.snapshot(this.edit));
			this.syncUndo();
			this.hooks.redraw();
			this.hooks.settled();
			await this.loadVersions();
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		} finally {
			this.versionsBusy = false;
		}
	}

	/**
	 * Delete every version after `id`, on every branch — with the copies and snapshots among them — and make it
	 * current. On the original, the reset. Unsaved changes are saved first and go with the rest when they were
	 * made after `id`. It cannot be undone; the panel has asked.
	 */
	async deleteAfter(id: string) {
		this.versionsBusy = true;
		try {
			await this.commit();
			if (this.dirty) return;
			const state: EditState = await (await api(`/api/assets/${this.key}/history/${id}/after`, { method: 'DELETE' })).json();
			this.edit = state.edit;
			this.etag = state.etag;
			this.head = state.head;
			this.copies = state.copies ?? this.copies;
			this.savedFor = state.savedFor ?? null;
			this.dirty = false;
			this.restoredDraft = false;
			await clearDraft(this.key);
			this.undoStack.reset($state.snapshot(this.edit));
			this.syncUndo();
			this.hooks.redraw();
			this.hooks.settled();
			await this.loadVersions();
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		} finally {
			this.versionsBusy = false;
		}
	}

	/** Take one section — white balance, light, curve, mixer, detail — from another version into this edit. */
	pickFrom(id: string, section: string) {
		const from = this.versions?.nodes.find((n) => n.id === id);
		const pick = PICKS.find((p) => p.id === section);
		if (!this.edit || !from || !pick) return;
		pick.take(this.edit, from.edit);
		this.changed();
		this.committed();
	}

	async labelVersion(id: string, label: string | null) {
		try {
			await api(`/api/assets/${this.key}/history/${id}/label`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ label }) });
			await this.loadVersions();
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		}
	}

	/**
	 * A snapshot: the edit saved now, and the version that leaves current named `name`. A named version is never
	 * folded into a later checkpoint or pruned, so it stays to come back to and to compare against. False when
	 * the save failed (the error is already shown).
	 */
	async snapshot(name: string): Promise<boolean> {
		if (this.readOnly) return false;
		await this.commit();
		if (this.dirty) return false;
		await this.labelVersion(this.head, name);
		return true;
	}

	/**
	 * A new virtual copy of the photo, starting from the version on screen — saved first, so nothing unsaved is
	 * left behind — or from version `from`, named `name`. Its key, `<photo key>~<id>`, or null when it couldn't be made.
	 */
	async newCopy(photoKey: string, name: string, from?: string): Promise<string | null> {
		if (!this.readOnly) await this.commit();
		if (this.dirty) return null;
		try {
			const state: EditState = await (await api(`/api/assets/${photoKey}/copies`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name, from: from ?? this.head }) })).json();
			this.copies = state.copies ?? [];
			const made = this.copies.at(-1);
			return made ? `${photoKey}~${made.id}` : null;
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
			return null;
		}
	}

	async renameCopy(photoKey: string, id: string, name: string) {
		try {
			const state: EditState = await (await api(`/api/assets/${photoKey}/copies/${id}`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ name }) })).json();
			this.copies = state.copies ?? [];
			if (this.copy?.id === id) this.copy = this.copies.find((c) => c.id === id) ?? this.copy;
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		}
	}

	async removeCopy(photoKey: string, id: string) {
		try {
			const state: EditState = await (await api(`/api/assets/${photoKey}/copies/${id}`, { method: 'DELETE' })).json();
			this.copies = state.copies ?? [];
		} catch (e) {
			this.hooks.error(e instanceof Error ? e.message : String(e));
		}
	}

	setCompare(id: string | null) {
		const n = id ? this.versions?.nodes.find((v) => v.id === id) : undefined;
		this.compare = n ? { id: n.id, label: n.label ?? (n.kind === 'original' ? 'Original' : 'Compared version'), edit: n.edit } : null;
		this.hooks.compared();
	}
}
