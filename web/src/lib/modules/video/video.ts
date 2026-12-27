// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Video (module `video`, docs/VIDEO.md): the footage the server reads, a clip's own edit, and its render. Mirrors
 * `tonality_video::{media::Clip, edit::ClipEdit}` and `tonality_api::video`.
 */
import { api, HttpError } from "$lib/api";
import type { EditParams } from "$lib/types";

export type Colour =
  "hlg" | "pq" | "sdr" | "apple-log2" | "apple-log" | "pro-res-raw" | "unknown";

/** Mirrors `tonality_video::media::Clip`. */
export type Clip = {
  key: string;
  rel: string;
  root: number;
  name: string;
  size: number;
  duration: number;
  width: number;
  height: number;
  fpsNum: number;
  fpsDen: number;
  codec: string;
  codecTag: string;
  bits: number;
  fullRange: boolean;
  colour: Colour;
  rotation: number;
  /** Quarter turns clockwise that stand the stored picture upright, from its rotation flag. */
  upright: number;
  hasAudio: boolean;
  timecode: string | null;
  created: string | null;
  camera: string | null;
  /** Who made the camera, as the file says or its model tells. */
  make: string | null;
  /** What the clip is, in words, to show and filter by (`tonality_video::media::Tags`). */
  tags: Tags;
};

/** Mirrors `tonality_video::media::Tags`. */
export type Tags = {
  make: string | null;
  model: string | null;
  orientation: string;
  resolution: string;
  rate: string;
  length: string;
  colour: string;
  year: string | null;
};

/** The tags one can filter by, as the server names them, each with its label. */
export const TAG_NAMES: { id: keyof Tags; label: string }[] = [
  { id: "make", label: "Make" },
  { id: "model", label: "Camera" },
  { id: "orientation", label: "Orientation" },
  { id: "resolution", label: "Resolution" },
  { id: "rate", label: "Frame rate" },
  { id: "length", label: "Length" },
  { id: "colour", label: "Colour" },
  { id: "year", label: "Year" },
];

/** Mirrors `tonality_video::edit::ClipEdit`. */
export type ClipEdit = {
  inS: number;
  outS: number | null;
  turns: number;
  volumeDb: number;
  muted: boolean;
  /** The clip's grade in the library: the settings, and nothing else (docs/VIDEO.md, "A clip's grade"). */
  grade: EditParams | null;
  gradeFrom: number | null;
  /** An edit from before grades were kept as settings: the still it was made on, whose edit is the grade while this
   *  is set. Never set again; a grade saved clears it. */
  still: string | null;
  /** The steadying measured on the clip (module `video-steady`); `null`: as it was shot. */
  steady: Steadying | null;
  /** Most enlargement, the clip page's slider (module `video-steady`), kept whether or not the clip is steadied yet;
   *  left out: where the steadying was fitted, else `STEADY_BUDGET.start` (`budgetOf`). The phone keeps none. */
  steadyBudget?: number;
};

/** Mirrors `tonality_video::edit::Steadying`, as the phone keeps it: each analysed frame's shift (shares of the
 *  stored picture, x right, y down), or by the phone's motion its homography; the enlargement. */
export type Steadying = {
  times: number[];
  dx: number[];
  dy: number[];
  zoom: number;
  homographies?: number[];
  size?: [number, number];
  /** The server's: the most the picture may be enlarged, which it was fitted to. */
  budget?: number;
  /** The server's, by the picture: what it measured, so another budget is fitted without reading the film again. */
  moved?: number[];
};

/** The most a steadying may enlarge the picture, a share of its size: the slider's range and where it starts
 *  (`tonality_video::edit::{BUDGETS, BUDGET}`). */
export const STEADY_BUDGET = { min: 0.02, max: 0.2, start: 0.1 };

/** Where the Most enlargement slider stands for `edit` (`ClipEdit::budget`): its own, else what the steadying was
 *  fitted to, else where a clip starts. */
export function budgetOf(edit: Pick<ClipEdit, "steady" | "steadyBudget">): number {
  return edit.steadyBudget ?? edit.steady?.budget ?? STEADY_BUDGET.start;
}

/** The sound's level, in dB, as the phone's slider (`VOLUME_DB`). */
export const VOLUME_DB = { min: -40, max: 12 };

export const IDENTITY: ClipEdit = {
  inS: 0,
  outS: null,
  turns: 0,
  volumeDb: 0,
  muted: false,
  grade: null,
  gradeFrom: null,
  still: null,
  steady: null,
};

/** Where a clip's preview stands (`tonality_worker::video::Proxy`). */
export type Proxy =
  | { state: "queued" }
  | { state: "making"; progress: number }
  /** `upright`: Immich's encode, which plays upright: only the edit's own turns are left to make. `own`: the
   *  server's own was asked for by name (`proxy`'s `own`; `copies.ts`), and is at `previewUrl`'s `own` address:
   *  the page's mark, not the server's. */
  | { state: "ready"; upright?: boolean; own?: boolean }
  | { state: "failed"; error: string }
  | { state: "none"; reason: string };

/** How far the server's look through its folders has gone, while it runs: films looked at, of how many. */
export interface Scanning {
  done: number;
  total: number;
}

/** A page of the clips the server knows, the latest first, with the tags asked for; `facets`: each tag's values and
 *  how many clips have each, among those with the other tags. */
export type ClipPage = {
  clips: Clip[];
  total: number;
  facets: Record<string, [string, number][]>;
  known: number;
  scanning: Scanning | null;
};

export async function clips(
  tags: Partial<Record<keyof Tags, string>> = {},
  text = "",
  offset = 0,
  limit = 60,
): Promise<ClipPage> {
  const q = new URLSearchParams({
    offset: String(offset),
    limit: String(limit),
  });
  if (text.trim()) q.set("q", text.trim());
  for (const [k, v] of Object.entries(tags)) if (v) q.set(k, v);
  return (await api(`/api/video/clips?${q}`)).json();
}

/** The library: whether the server scans it (reads every film in the background) or only the folders opened. */
export type Library = {
  scan: boolean;
  known: number;
  scanning: Scanning | null;
  folders: { index: number; name: string }[];
};

export async function library(): Promise<Library> {
  return (await api("/api/video/library")).json();
}

export async function setScan(scan: boolean): Promise<Library> {
  return (
    await api("/api/video/library", {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ scan }),
    })
  ).json();
}

/** One level of a folder of footage: its folders, and its films with their clips once read (`pending`: still to). */
export type Listing = {
  folders: { name: string; take: boolean }[];
  films: {
    name: string;
    size: number;
    clip: Clip | null;
    unreadable: boolean;
  }[];
  pending: number;
  truncated: boolean;
};

export async function folder(root: number, dir: string): Promise<Listing> {
  return (
    await api(`/api/video/folders/${root}/list?dir=${encodeURIComponent(dir)}`)
  ).json();
}

/** A clip's tags as one line: the camera, orientation, resolution, frame rate and colour. */
export function tagLine(c: Clip): string {
  const t = c.tags;
  if (!t) return colourLabel(c.colour);
  return [t.model ?? t.make, t.orientation, t.resolution, t.rate, t.colour]
    .filter(Boolean)
    .join(" · ");
}

/** The clip, the person's edit, and the grade as it stands (`null` as it came; an old edit's, its still's edit). */
export async function clip(
  key: string,
): Promise<{ clip: Clip; edit: ClipEdit; grade: EditParams | null }> {
  return (await api(`/api/video/clips/${key}`)).json();
}

/** The frame at `at` kept as a picture to grade on and opened as a photo, its edit starting at the grade being
 *  made: the clip's own, or `from.grade` (a timeline piece's; `null` as it came) for the piece `from.piece`. Its asset
 *  key, for the photo editor, and the grade it starts at. The clip's edit is left as it is (`grading.ts`). */
export async function makeStill(
  key: string,
  at: number,
  from?: { grade: EditParams | Record<string, unknown> | null; piece: string },
): Promise<{ assetKey: string; grade: EditParams | null }> {
  const r = await api(`/api/video/clips/${key}/still`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(from ? { at, grade: from.grade, piece: from.piece } : { at }),
  });
  return r.json();
}

/** Keep `edit`; answered with what the server kept (in and out inside the film, the level in range). */
export async function saveEdit(key: string, edit: ClipEdit): Promise<ClipEdit> {
  const r = await api(`/api/video/clips/${key}/edit`, {
    method: "PUT",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(edit),
  });
  return r.json();
}

/** Where a clip's preview stands, started when there is none. `own`: the server's own, whatever Immich has (for
 *  a browser that shows no picture of Immich's encode: `copies.ts`). */
export async function proxy(key: string, own = false): Promise<Proxy> {
  const p: Proxy = await (
    await api(`/api/video/clips/${key}/proxy${own ? "?own=1" : ""}`, {
      method: "POST",
    })
  ).json();
  return own && p.state === "ready" ? { ...p, own: true } : p;
}

/** A short name for `edit`, so a poster's URL changes with it and the browser can keep each. */
export function version(edit: ClipEdit): string {
  const s = JSON.stringify(edit);
  let h = 2166136261;
  for (let i = 0; i < s.length; i++)
    h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return (h >>> 0).toString(36);
}

/** A frame of the clip through its edit (with `grade`, the grade as it stands); `at` seconds into the film, else its
 *  in point. `piece`: `grade` is a timeline piece's own, in place of the clip's, sent with it. */
export function posterUrl(
  key: string,
  edit: ClipEdit,
  grade: EditParams | null,
  at?: number,
  longEdge = 480,
  piece = false,
): string {
  // `.2`: posters since clips are stood upright by their rotation flag, so a sideways one kept by the browser
  // isn't shown again.
  const q = new URLSearchParams({
    v: `${version({ ...edit, grade })}.2`,
    longEdge: String(longEdge),
  });
  if (at !== undefined) q.set("at", at.toFixed(3));
  if (piece && grade) q.set("grade", JSON.stringify(grade));
  return `/api/video/clips/${key}/poster?${q}`;
}

/** What a film is encoded as: AV1 (MP4) everywhere; HEVC (a QuickTime movie, as the phone writes) with module
 *  `video-formats`, where the server's GPU encodes it. */
export type Codec = "av1" | "hevc";

/** The codecs this server encodes: AV1, and HEVC where `/api/capabilities` names the GPU's encoder (`video.hevc`). */
export async function codecs(): Promise<Codec[]> {
  try {
    const r = await fetch("/api/capabilities");
    const c: { video?: { hevc?: string | null } } | null = r.ok
      ? await r.json()
      : null;
    return c?.video?.hevc ? ["av1", "hevc"] : ["av1"];
  } catch {
    return ["av1"];
  }
}

const CODEC_KEY = "tonality.video.codec";
/** The codec last chosen on this device. */
export function rememberedCodec(): Codec {
  try {
    return localStorage.getItem(CODEC_KEY) === "hevc" ? "hevc" : "av1";
  } catch {
    return "av1";
  }
}
export function rememberCodec(c: Codec) {
  try {
    localStorage.setItem(CODEC_KEY, c);
  } catch {
    /* private browsing: not remembered */
  }
}

/** The clip rendered through its edit, encoded as `codec`. */
export async function render(
  key: string,
  codec: Codec = "av1",
): Promise<{ jobId: string; file: string }> {
  return (
    await api(`/api/video/clips/${key}/render`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ codec }),
    })
  ).json();
}

/** The clip's shaking measured (module `video-steady`), the picture enlarged by at most `budget`, and its steadying
 *  kept in its edit; with `refit`, the steadying fitted to `budget` again from what was measured, without reading the
 *  film. Its progress is a render's (`follow`). */
export async function steady(
  key: string,
  budget: number,
  refit = false,
): Promise<{ jobId: string; file: string }> {
  return (
    await api(`/api/video/clips/${key}/steady`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ budget, refit }),
    })
  ).json();
}

export type RenderEvent =
  | { kind: "progress"; stage: string; overall: number }
  /** `key`: a take's develop, the clip it made. A steadying's: `byMotion`, `zoom`, `frames`, and no movie. */
  | {
      kind: "done";
      file: string;
      bytes: number;
      width: number;
      height: number;
      download: string;
      key?: string;
      byMotion?: boolean;
      zoom?: number;
      /** A take's film sent to the person's Immich (footage in Immich), its asset there. */
      inImmich?: boolean;
      asset?: string;
    }
  | { kind: "failed"; message: string };

/** A render's progress, as an export's (`/api/exports/{id}/events`). Returns a function that stops listening. */
export function follow(
  jobId: string,
  on: (e: RenderEvent) => void,
): () => void {
  const source = new EventSource(`/api/exports/${jobId}/events`);
  source.addEventListener("progress", (m) =>
    on({ kind: "progress", ...JSON.parse((m as MessageEvent).data) }),
  );
  source.addEventListener("done", (m) => {
    on({ kind: "done", ...JSON.parse((m as MessageEvent).data) });
    source.close();
  });
  source.addEventListener("failed", (m) => {
    on({ kind: "failed", ...JSON.parse((m as MessageEvent).data) });
    source.close();
  });
  return () => source.close();
}

/** A take the phone sent, as `GET /api/video/takes` lists it (`tonality_api::video::takes`). */
export type Take = {
  /** Where it is in the videos folder. */
  path: string;
  /** The packed mosaic, and its size. */
  movie: string;
  movieBytes: number;
  sensor: [number, number];
  fps: number;
  rotation: number;
  /** Its films, each with its clip's key once the server has read it. */
  /** `inImmich`: kept in the person's Immich rather than the take's folder (footage in Immich). */
  films: { file: string; key: string | null; inImmich?: boolean }[];
  developing: boolean;
};

export type DevelopSize = "full" | "half";

/** The film a develop at `size` writes in the take. */
export const DEVELOPED: Record<DevelopSize, string> = {
  full: "developed.mp4",
  half: "developed-half.mp4",
};
/** The film a develop at `size` writes, encoded as `codec`: `.mov` for HEVC, as the phone names its own. */
export const developedFile = (size: DevelopSize, codec: Codec) =>
  codec === "hevc"
    ? DEVELOPED[size].replace(/\.mp4$/, ".mov")
    : DEVELOPED[size];

/** The phone's takes (modules `video` and `devices`), or `null` from a server without a videos folder or the phone's
 *  module. */
export async function takes(): Promise<Take[] | null> {
  try {
    const r: { videos: boolean; takes: Take[] } = await (
      await api("/api/video/takes")
    ).json();
    return r.videos ? r.takes : null;
  } catch (e) {
    if (e instanceof HttpError && e.status === 404) return null;
    throw e;
  }
}

/** A take developed beside its mosaic; its progress is a render's (`follow`). `force`: over the film already there. */
export async function develop(
  path: string,
  size: DevelopSize,
  force: boolean,
  codec: Codec = "av1",
): Promise<{ jobId: string; file: string }> {
  const r = await api("/api/video/takes/develop", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ path, size, force, codec }),
  });
  return r.json();
}

/** What a clip's colour is called on its page. */
export function colourLabel(c: Colour): string {
  return (
    (
      {
        hlg: "HLG",
        pq: "PQ",
        sdr: "SDR",
        "apple-log2": "Apple Log 2",
        "apple-log": "Apple Log",
        "pro-res-raw": "ProRes RAW",
      } as Record<string, string>
    )[c] ?? "Unknown colour"
  );
}

/** Seconds as `m:ss.s`. */
export function clock(s: number): string {
  if (!Number.isFinite(s)) return "–";
  const m = Math.floor(s / 60);
  const r = s - m * 60;
  return `${m}:${r < 10 ? "0" : ""}${r.toFixed(1)}`;
}

/** The quarter turns clockwise the clip's stored picture is shown with: those that stand it upright, then the
 *  edit's own. A preview is the stored picture, as the server's worker reads it. */
export function turnsOf(c: Clip, edit: ClipEdit): number {
  return ((c.upright ?? 0) + edit.turns) % 4;
}

/** The turns the playing preview needs: Immich's encode is upright already, the server's own is as stored. */
export function playTurns(c: Clip, edit: ClipEdit, p: Proxy | null | undefined): number {
  return p?.state === "ready" && p.upright ? edit.turns % 4 : turnsOf(c, edit);
}

/** The clip's size once turned (`turnsOf`), as `W × H`. */
export function sizeOf(c: Clip, turns: number): string {
  return turns % 2 ? `${c.height} × ${c.width}` : `${c.width} × ${c.height}`;
}
