// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A take from the phone developed here (modules `video` and `devices`, docs/VIDEO.md, "A take's develop"): the take
// listed from the videos folder, developed at half size from the Videos page's route while a second develop of it is
// refused, the film read as a clip; then a phone pairs and asks for the full-size develop, polls it, and fetches the
// film by ranges. A develop asked again without `force` answers with the film already there.
//
//   node web/scripts/video-develop-smoke.mjs <base-url> <day> <take>
//
// Against `./dev/serve` with both modules and a take with its packed mosaic filed in `[devices] videos`
// (dev/release-check's `video` profile synthesizes one: day 2026-12-14, take `take-02`, its mosaic a `.mosaic`).
const [base, day, take] = process.argv.slice(2);
if (!take) throw new Error("usage: video-develop-smoke.mjs <base-url> <day> <take>");
const steps = [];
const check = (ok, what) => {
  if (!ok) throw new Error(`failed: ${what}`);
  steps.push(what);
  console.log(`ok  ${what}`);
};
const json = { "content-type": "application/json" };
const proxied = { "x-forwarded-proto": "https" };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- the Videos page's routes
const listed = await fetch(`${base}/api/video/takes`);
const { videos, takes } = await listed.json();
const found = (takes ?? []).find((t) => t.path.endsWith(`${day}/${take}`));
check(listed.ok && videos && found, `the take is listed (${found?.path})`);
check(found.movie.endsWith(".mosaic") && found.movieBytes > 0, `its mosaic is named as the phone names it (${found.movie})`);

const develop = (body) => fetch(`${base}/api/video/takes/develop`, { method: "POST", headers: json, body: JSON.stringify(body) });
const half = await develop({ path: found.path, size: "half", force: true });
check(half.status === 202, "a half-size develop is asked for");
const { jobId } = await half.json();
const twice = await develop({ path: found.path, size: "full", force: true });
check(twice.status === 409, "a second develop of the take is refused while the first runs");
let last;
for (let i = 0; i < 300; i++) {
  ({ last } = await (await fetch(`${base}/api/exports/${jobId}`)).json());
  if (last?.kind === "done" || last?.kind === "failed") break;
  await wait(500);
}
check(last?.kind === "done", `it develops (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ""})`);
const done = last.data;
check(done.file === "developed-half.mp4" && typeof done.key === "string", `into ${done.file}, ${done.width} × ${done.height}`);
const { clip } = await (await fetch(`${base}/api/video/clips/${done.key}`)).json();
check(clip.colour === "hlg" && clip.codec === "av1" && clip.bits === 10, `a clip: ${clip.codec}, ${clip.colour}, ${clip.bits} bits`);
check(clip.width === found.sensor[0] / 2 && clip.height === found.sensor[1] / 2, "half the sensor's size");
const again = await (await fetch(`${base}/api/video/takes`)).json();
const film = again.takes.find((t) => t.path === found.path)?.films.find((f) => f.file === "developed-half.mp4");
check(film?.key === done.key, "the take lists its film, opening its clip");
check((await develop({ path: `${found.path}/..`, size: "half" })).status === 404, "a path out of a take is refused");

// ---------- the phone's
let token = "";
const device = (path, init = {}) =>
  fetch(`${base}${path}`, {
    ...init,
    headers: { ...proxied, ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers },
  });
const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: "POST" })).json();
const paired = await device("/api/device/pair", { method: "POST", headers: json, body: JSON.stringify({ code, name: "Develop smoke phone" }) });
check(paired.ok, "a phone pairs");
token = (await paired.json()).token;
try {
  const caps = await (await device("/api/device/capabilities")).json();
  check(caps.video?.develop === true, "its capabilities offer a take's develop");
  const ask = (body) => device("/api/device/video/takes/develop", { method: "POST", headers: json, body: JSON.stringify(body) });
  check((await fetch(`${base}/api/device/video/takes/develop`, { method: "POST", headers: { ...proxied, ...json }, body: JSON.stringify({ day, take }) })).status === 401, "the develop needs its token");
  const full = await ask({ day, take, size: "full", force: true });
  check(full.status === 202, "the phone asks for the full-size develop");
  const { jobId: phoneJob } = await full.json();
  let state;
  for (let i = 0; i < 600; i++) {
    state = await (await device(`/api/device/video/jobs/${phoneJob}`)).json();
    if (state.state === "done" || state.state === "failed") break;
    await wait(500);
  }
  check(state.state === "done", `the job is polled to its end (${state.state}${state.error ? `: ${state.error}` : ""})`);
  check(state.file === "developed.mp4" && state.width > clip.width && typeof state.key === "string", `into ${state.file}, ${state.width} × ${state.height}, ${(state.bytes / 1e6).toFixed(2)} MB`);
  const head = await device(`/api/device/video/jobs/${phoneJob}/file`, { headers: { range: "bytes=0-15" } });
  const bytes = Buffer.from(await head.arrayBuffer());
  check(head.status === 206 && bytes.subarray(4, 8).toString() === "ftyp", "the film is downloaded by ranges");
  const kept = await ask({ day, take, size: "full" });
  const { jobId: keptJob } = await kept.json();
  for (let i = 0; i < 60; i++) {
    state = await (await device(`/api/device/video/jobs/${keptJob}`)).json();
    if (state.state === "done" || state.state === "failed") break;
    await wait(250);
  }
  check(state.state === "done" && state.bytes > 0, "asked again without force, it answers with the film there");
  check((await ask({ day, take: "../etc", size: "full" })).status === 400, "a take outside the videos folder is refused");
  console.log(`${steps.length} checks passed`);
} finally {
  await device("/api/device/self", { method: "DELETE" });
}
