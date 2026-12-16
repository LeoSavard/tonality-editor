// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Footage into Immich (modules `devices`, `immich` and `video`; docs/DEVICES.md, "Footage in Immich"), against the
// Immich stand-in (`immich-stub.mjs`): a take developed with the setting on is sent to Alice's Immich under the take's
// name, nothing of it left in the take's folder, and is still a clip here, for her alone and never listed; asked
// again, it is the answer without a second develop. A phone of hers brings in a video: it goes to her Immich too,
// and a file her Immich holds is found by its SHA-1.
//
//   node web/scripts/video-immich-smoke.mjs <base-url> <stub-url> <data-dir> <day> <take>
//
// Against `./dev/serve` with the modules, `[devices] videos_in_immich = true` and a take with its packed mosaic
// (dev/release-check's `videoimmich` profile, dev/release/config/videoimmich.toml).
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const [base, stub, data, day, take] = process.argv.slice(2);
if (!take) throw new Error("usage: video-immich-smoke.mjs <base-url> <stub-url> <data-dir> <day> <take>");
const steps = [];
const check = (ok, what) => {
  if (!ok) throw new Error(`failed: ${what}`);
  steps.push(what);
  console.log(`ok  ${what}`);
};
const json = { "content-type": "application/json" };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const signIn = async (apiKey) => {
  const r = await fetch(`${base}/api/session`, { method: "POST", headers: json, body: JSON.stringify({ apiKey }) });
  const cookie = r.headers.getSetCookie().map((c) => c.split(";")[0]).join("; ");
  return (p, init = {}) => fetch(`${base}${p}`, { ...init, headers: { cookie, ...init.headers } });
};
const uploads = async () => (await (await fetch(`${stub}/stub/log`)).json()).filter((l) => l.call === "upload");

const alice = await signIn("stub-key-a");
const bob = await signIn("stub-key-b");
const setting = await (await alice("/api/devices/footage/immich")).json();
check(setting.on && setting.available && !setting.setHere, "footage goes to Immich, as configured");

// ---------- a take's develop
const { takes } = await (await alice("/api/video/takes")).json();
const found = takes.find((t) => t.path.endsWith(`${day}/${take}`));
check(found, `the take is listed (${found?.path})`);
const develop = (body) => alice("/api/video/takes/develop", { method: "POST", headers: json, body: JSON.stringify(body) });
const finished = async (jobId) => {
  let last;
  for (let i = 0; i < 600; i++) {
    ({ last } = await (await alice(`/api/exports/${jobId}`)).json());
    if (last?.kind === "done" || last?.kind === "failed") break;
    await wait(500);
  }
  return last;
};
const before = (await uploads()).length;
const half = await develop({ path: found.path, size: "half", force: true });
check(half.status === 202, "a half-size develop is asked for");
const last = await finished((await half.json()).jobId);
check(last?.kind === "done", `it develops (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ""})`);
const done = last.data;
check(done.inImmich && typeof done.asset === "string" && typeof done.key === "string", `sent to Immich as ${done.asset}`);
const sent = (await uploads()).slice(before);
const name = `${found.path.split("/").slice(-2).join("-")}-half.mp4`;
check(sent.length === 1 && sent[0].user === "Alice Stub" && sent[0].fileName === name, `once, to Alice's, named ${name}`);
const takeDir = path.join(data, "takes", found.path);
check(!fs.existsSync(path.join(takeDir, "developed-half.mp4")), "nothing of it is left in the take's folder");
check(fs.existsSync(path.join(takeDir, "mosaic.json")) && fs.existsSync(path.join(takeDir, found.movie)), "its mosaic and sidecars stay");
const incoming = path.join(data, "takes", ".incoming");
check(!fs.existsSync(incoming) || fs.readdirSync(incoming).every((n) => !n.startsWith("develop-")), "nor where it was written");
const opened = await alice(`/api/video/clips/${done.key}`);
const { clip } = await opened.json();
check(opened.ok && clip.colour === "hlg" && clip.bits === 10, `a clip still: ${clip.codec}, ${clip.colour}, ${clip.bits} bits`);
check(fs.existsSync(path.join(data, "immich-library", "alice", "uploads", name)), "read where Immich keeps it");
const head = await alice(`/api/video/clips/${done.key}/source`, { headers: { range: "bytes=0-15" } });
check([200, 206].includes(head.status), "its film is served");
check((await bob(`/api/video/clips/${done.key}`)).status === 404, "another person can't open it");
const list = await (await alice("/api/video/clips")).json();
check(!JSON.stringify(list).includes(done.key), "it isn't listed with the library's films");
const again = await (await alice("/api/video/takes")).json();
const film = again.takes.find((t) => t.path === found.path)?.films.find((f) => f.file === "developed-half.mp4");
check(film?.key === done.key && film.inImmich, "the take lists its film, kept in Immich");
const kept = await finished((await (await develop({ path: found.path, size: "half" })).json()).jobId);
check(kept?.kind === "done" && kept.data.key === done.key && (await uploads()).length === before + 1, "asked again, it is the answer, not sent twice");

// ---------- a phone's import
let token = "";
const device = (p, init = {}) =>
  fetch(`${base}${p}`, {
    ...init,
    headers: { "x-forwarded-proto": "https", ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers },
  });
const { code } = await (await alice("/api/devices/pairings", { method: "POST", headers: { "x-forwarded-proto": "https" } })).json();
const paired = await device("/api/device/pair", { method: "POST", headers: json, body: JSON.stringify({ code, name: "Immich smoke phone" }) });
check(paired.ok, "a phone of Alice's pairs");
token = (await paired.json()).token;
try {
  const bytes = crypto.randomBytes(200_000);
  const sha1 = crypto.createHash("sha1").update(bytes).digest("hex");
  const held = async () => (await (await device("/api/device/footage/immich/check", { method: "POST", headers: json, body: JSON.stringify({ sha1: [sha1] }) })).json()).results[0].asset;
  check((await held()) === null, "a video not in her Immich isn't found there");
  const started = await device("/api/device/footage/uploads", {
    method: "POST",
    headers: json,
    body: JSON.stringify({ take: "imported", name: "brought-in.mp4", size: bytes.length, sha256: crypto.createHash("sha256").update(bytes).digest("hex"), day: "2026-12-16" }),
  });
  const { id } = await started.json();
  const piece = await device(`/api/device/footage/uploads/${id}`, { method: "PATCH", headers: { "upload-offset": "0" }, body: bytes });
  const arrived = await piece.json();
  check(piece.ok && arrived.done && arrived.immich, `it arrives, for Immich (${arrived.immich?.state})`);
  let state = arrived.immich;
  for (let i = 0; i < 100 && state?.state === "sending"; i++) {
    await wait(200);
    state = (await (await device(`/api/device/footage/uploads/${id}`)).json()).immich;
  }
  check(state?.state === "sent" && typeof state.asset === "string", `sent to her Immich as ${state?.asset}`);
  check((await uploads()).at(-1).fileName === "brought-in.mp4", "under its own name");
  check(!fs.existsSync(path.join(data, "takes", "2026", "2026-12-16", "imported", "brought-in.mp4")), "not filed in the videos folder");
  check((await held()) === state.asset, "and found there by its SHA-1");
  console.log(`${steps.length} checks passed`);
} finally {
  await device("/api/device/self", { method: "DELETE" });
}
