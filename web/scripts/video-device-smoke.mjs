// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The phone's video work sent here (modules `devices` and `video`, docs/VIDEO.md, "Running the phone's compute here"):
// a phone paired as the app pairs, then a take it sent listed as clips, one rendered through the edit the phone sends,
// its job polled, and the movie fetched by ranges. Requests carry the header a proxy in front adds
// (`X-Forwarded-Proto: https`), as on a real install.
//
//   node web/scripts/video-device-smoke.mjs <base-url> <day> <take>
//
// Against `./dev/serve` with both modules and a take filed in `[devices] videos` (dev/release-check's `video` profile
// files one: day 2026-12-14, take `take-01`, its film `developed.mov`).
const [base, day, take] = process.argv.slice(2);
if (!take)
  throw new Error("usage: video-device-smoke.mjs <base-url> <day> <take>");
const steps = [];
const check = (ok, what) => {
  if (!ok) throw new Error(`failed: ${what}`);
  steps.push(what);
  console.log(`ok  ${what}`);
};
const proxied = { "x-forwarded-proto": "https" };
let token = "";
const device = (path, init = {}) =>
  fetch(`${base}${path}`, {
    ...init,
    headers: {
      ...proxied,
      ...(token ? { authorization: `Bearer ${token}` } : {}),
      ...init.headers,
    },
  });
const json = { "content-type": "application/json" };

const { code } = await (
  await fetch(`${base}/api/devices/pairings`, { method: "POST" })
).json();
const paired = await device("/api/device/pair", {
  method: "POST",
  headers: json,
  body: JSON.stringify({ code, name: "Video smoke phone" }),
});
check(paired.ok, "a phone pairs");
token = (await paired.json()).token;
try {
  const caps = await (await device("/api/device/capabilities")).json();
  check(caps.video?.render === true, "its capabilities offer video renders");
  check(
    (
      await fetch(`${base}/api/device/video/clips?day=${day}&take=${take}`, {
        headers: proxied,
      })
    ).status === 401,
    "the video routes need its token",
  );

  const listed = await device(
    `/api/device/video/clips?day=${day}&take=${encodeURIComponent(take)}`,
  );
  const { clips } = await listed.json();
  check(
    listed.ok && clips.length > 0,
    `the take's films are listed as clips (${clips.map((c) => c.file).join(", ")})`,
  );
  const clip = clips[0];

  // The phone's edit, in this server's form: half a second in, a second long, turned once, muted, a grade.
  const edit = {
    inS: 0.5,
    outS: 1.5,
    turns: 1,
    volumeDb: 0,
    muted: true,
    grade: null,
  };
  const byTake = await device("/api/device/video/clips/render", {
    method: "POST",
    headers: json,
    body: JSON.stringify({ day, take, file: clip.file, edit }),
  });
  check(byTake.status === 202, "a render is asked for by the take and file");
  const { jobId } = await byTake.json();
  let state;
  for (let i = 0; i < 300; i++) {
    state = await (await device(`/api/device/video/jobs/${jobId}`)).json();
    if (state.state === "done" || state.state === "failed") break;
    await new Promise((r) => setTimeout(r, 1000));
  }
  check(
    state.state === "done",
    `the job is polled to its end (${state.state}${state.error ? `: ${state.error}` : ""})`,
  );
  check(
    state.height > state.width,
    `the movie is turned (${state.width} × ${state.height}, ${(state.bytes / 1e6).toFixed(2)} MB)`,
  );
  const head = await device(`/api/device/video/jobs/${jobId}/file`, {
    headers: { range: "bytes=0-15" },
  });
  const bytes = Buffer.from(await head.arrayBuffer());
  check(
    head.status === 206 && bytes.subarray(4, 8).toString() === "ftyp",
    "the movie is downloaded by ranges",
  );
  check(
    (
      await fetch(`${base}/api/device/video/jobs/${jobId}/file`, {
        headers: proxied,
      })
    ).status === 401,
    "and only with the token",
  );

  const byKey = await device("/api/device/video/clips/render", {
    method: "POST",
    headers: json,
    body: JSON.stringify({
      key: clip.key,
      edit: { ...edit, grade: { haze: 20 } },
    }),
  });
  if (byKey.status === 202) {
    const { jobId: refused } = await byKey.json();
    for (let i = 0; i < 60; i++) {
      state = await (await device(`/api/device/video/jobs/${refused}`)).json();
      if (state.state === "done" || state.state === "failed") break;
      await new Promise((r) => setTimeout(r, 500));
    }
    check(
      state.state === "failed" && /depth/.test(state.error ?? ""),
      "a grade with an ML module's effect is refused, naming it",
    );
  } else {
    check(
      byKey.status === 422 || byKey.status === 400,
      `a grade with an ML module's effect is refused (${byKey.status})`,
    );
  }
  const steadied = await device("/api/device/video/clips/render", {
    method: "POST",
    headers: json,
    body: JSON.stringify({
      key: clip.key,
      edit: { ...edit, steady: { times: [0], dx: [0], dy: [0], zoom: 1 } },
    }),
  });
  // A steadying is rendered where this server steadies (module `video-steady`), refused, naming it, where not.
  if (caps.video?.steady) {
    check(steadied.status === 202, "a steadied clip is rendered (video-steady)");
  } else {
    check(
      steadied.status === 422 && /steady/.test(await steadied.text()),
      "a steadied clip is refused without video-steady",
    );
  }
  console.log(`${steps.length} checks passed`);
} finally {
  await device("/api/device/self", { method: "DELETE" });
}
