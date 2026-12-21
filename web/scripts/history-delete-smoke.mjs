// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Deleting history end to end (DESIGN.md §4, "Deleting history"): a branched tree is built through the api —
// original → Keep (+0.5 EV) → Before crop (+1, a snapshot), and Keep → a branch (−1), with a virtual copy on
// Before crop where the `copies` module is in —, then in the editor "Delete later versions" on Keep: the
// confirmation names the snapshot (and the copy), and afterwards only the original and Keep are left, Keep
// current. Then the same on Original: the reset, one version, the edit at its defaults.
//
//   node web/scripts/history-delete-smoke.mjs <base-url> <photo path on the server>
//
// Run inside the dev container with --network host, against `./dev/serve`. The photo's history is deleted: use a
// copy under testdata/cache/.
import { chromium } from "playwright";

const [base, photo] = process.argv.slice(2);
if (!base || !photo)
  throw new Error("usage: history-delete-smoke.mjs <base-url> <photo path>");
const browser = await chromium.launch({
  headless: true,
  args: [
    "--no-sandbox",
    "--enable-unsafe-webgpu",
    "--enable-features=Vulkan",
    "--use-vulkan=native",
    "--use-angle=vulkan",
    "--disable-vulkan-surface",
    "--ignore-gpu-blocklist",
  ],
});
const steps = [];
const check = (ok, what) => {
  if (!ok) throw new Error(`failed: ${what}`);
  steps.push(what);
};

try {
  const page = await browser.newPage({
    viewport: { width: 1400, height: 1000 },
  });
  page.on("pageerror", (e) => console.error("[pageerror]", e.message));
  const open = async () => {
    await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, {
      waitUntil: "load",
    });
    await page
      .getByRole("slider", { name: "Exposure" })
      .first()
      .waitFor({ state: "attached", timeout: 60000 });
    await page.waitForTimeout(1000);
    return page.url().split("/edit/")[1];
  };
  const key = await open();
  const api = (path) => `${base}/api/assets/${key}${path}`;
  const history = async () => (await page.request.get(api("/history"))).json();
  const ok = async (r) => {
    if (!r.ok()) throw new Error(`${r.url()}: ${r.status()} ${await r.text()}`);
    return r.json();
  };

  // A clean start, through the route under test.
  await ok(await page.request.delete(api("/history/original/after")));
  let h = await history();
  check(
    h.nodes.length === 1 && h.head === "original",
    "deleting after the original leaves one version",
  );

  const edit = (await ok(await page.request.get(api("/edit")))).edit;
  const save = async (ev, base) =>
    (
      await ok(
        await page.request.put(api("/edit"), {
          data: { edit: { ...edit, exposure: { ...edit.exposure, ev } }, base },
        }),
      )
    ).head;
  const run = Date.now() % 100000;
  const [keep, crop] = [`Keep ${run}`, `Before crop ${run}`];
  const a = await save(0.5, "original");
  const b = await save(1, a);
  const c = await save(-1, a);
  await ok(
    await page.request.put(api(`/history/${a}/label`), {
      data: { label: keep },
    }),
  );
  await ok(
    await page.request.put(api(`/history/${b}/label`), {
      data: { label: crop },
    }),
  );
  const copy = await page.request.post(api("/copies"), {
    data: { name: `Mono ${run}`, from: b },
  });
  const withCopy = copy.ok();
  console.log("tree", JSON.stringify({ a, b, c, copies: withCopy }));
  h = await history();
  check(
    h.nodes.length === 4 && h.head === c,
    "a branched tree: original, Keep, and two versions after it",
  );

  await open();
  await page
    .locator("summary")
    .filter({ hasText: /^History$/ })
    .last()
    .evaluate((s) => {
      for (
        let d = s.parentElement;
        d;
        d = d.parentElement?.closest("details") ?? null
      )
        if (!d.open) d.open = true;
    });
  // A version's row in the tree (it says whether its actions are open), not a snapshot's buttons below it.
  const row = (name) =>
    page
      .locator("button[aria-expanded]")
      .filter({ hasText: new RegExp(`^${name}`) })
      .first();
  await row(keep).click();
  await page.getByRole("button", { name: "Delete later versions" }).click();
  const dialog = page.getByRole("alertdialog", {
    name: "Delete later versions",
  });
  const said = await dialog.innerText();
  console.log("confirmation:", said.replace(/\s+/g, " "));
  check(
    said.includes("2 versions") &&
      said.includes(`'${crop}'`) &&
      said.includes("cannot be undone"),
    "the confirmation counts the versions, names the snapshot and says it is final",
  );
  if (withCopy)
    check(said.includes(`'Mono ${run}'`), "the confirmation names the copy");
  await page.screenshot({
    path: "/src/testdata/cache/shots/history-delete-confirm.png",
  });
  await dialog.getByRole("button", { name: "Delete 2 versions" }).click();
  await page.waitForTimeout(2000);
  h = await history();
  check(
    h.nodes.length === 2 &&
      h.head === a &&
      !h.nodes.some((n) => n.id === b || n.id === c),
    "both branches after Keep are gone, and Keep is current",
  );
  check(
    !(h.copies ?? []).length,
    "no copy is left naming a version that is gone",
  );
  const state = await ok(await page.request.get(api("/edit")));
  check(state.edit.exposure.ev === 0.5, "the photo's edit is Keep's");

  await row("Original").click();
  await page.getByRole("button", { name: "Delete later versions" }).click();
  check(
    (await dialog.innerText()).includes("goes back to the original"),
    "on the original, the confirmation says it is the reset",
  );
  await dialog.getByRole("button", { name: "Delete 1 version" }).click();
  await page.waitForTimeout(2000);
  h = await history();
  check(
    h.nodes.length === 1 && h.head === "original",
    "the reset: one untouched version",
  );
  const reset = await ok(await page.request.get(api("/edit")));
  check(!reset.edit.exposure.ev, "the edit is back at its defaults");
  await page.screenshot({
    path: "/src/testdata/cache/shots/history-delete-reset.png",
  });
  console.log(steps.map((s) => `ok  ${s}`).join("\n"));
} finally {
  await browser.close();
}
