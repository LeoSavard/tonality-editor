# Continuous integration

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub. Decided by the owner, 2026-12-22.*

| Where | When | What |
|---|---|---|
| **GitHub Actions** | Off for ordinary pushes (`.github/workflows/ci.yml`: a release tag or by hand only). Don't start it: the free tier's minutes run out. | The workflow is kept as the record of what CI checks. |
| **The owner's Beelink** (Linux, on the local network) | Every push to the owner's branches, within about five minutes | Everything `ci.yml` checks, as `dev/ci-checks`, in a rootless Podman container. The result goes back to GitHub as the commit status `beelink/checks`. |
| **Your machine** | Before pushing | `./dev/run ./dev/check` for what you touched (fast, optional); `./dev/run ./dev/ci-checks` (or some of its steps; `--list` names them) for everything; `./dev/release-check` before a release. |

## dev/ci-checks

The checks are one script, and the Beelink runs the commit's own copy:

| Step | What it checks |
|---|---|
| `fmt` | Formatting |
| `licences` | Dependency licences (cargo-deny) |
| `clippy-core`, `test-core`, `clippy-full`, `test-full` | Clippy (warnings denied) and the tests, for the core build and the full one |
| `generated-ts` | Whether the generated TypeScript is current |
| `web` | `svelte-check` and the web's tests, the attribution check among them |
| `install` | The installer, against a stand-in for Docker |
| `ml` | `tonality-ml`, on its own |
| `parity` | The browser's renderer against the server's, on SwiftShader, and the browser's clip level |

How it behaves:
- Every step runs even after one fails. The last line names what failed, or says everything passed.
- `CI_PACKAGES`, `CI_FULL_PACKAGES` and `CI_FULL_FEATURES` narrow the cargo steps to some crates. `./dev/check` sets them, the fast gate for what a change touched (docs/ARCHITECTURE.md, "Before pushing"). Unset, as the Beelink runs it, every step covers the whole workspace.
- `fetch` downloads crates and npm packages without running any package's code. After it, nothing needs the network.

In a worktree inside the dev container, the web's attribution check skips itself, because git can't see the checkout there. The Beelink runs from a plain checkout, so it catches what a worktree misses there. It also catches machine-dependent answers, because it has no NVIDIA encoder (both happened on 2026-12-22).

## The Beelink

As the phone's runner (tonalite-ios `docs/CI.md`):
- **It pulls.** It fetches from GitHub and posts a commit status; nothing on it listens for GitHub. It is not a GitHub self-hosted runner, so a stranger's pull request can never run code on the machine.
- **The owner's branches only**, never a fork's.
- **A commit without `dev/ci-checks` gets no status**: no green tick that checked nothing (the owner, 2026-12-23).
- **A throwaway rootless container for each run.** The network is on for `fetch` only. The run is capped at 11 cores and 10 GB, and mounts only `~/tonality-ci` and its build cache, the volume `tonality-ci-cache`.
- **One machine-wide lock with the phone's runner.** Both take `~/ci-machine.lock`, because the machine has 12 cores and 12 GB in all. A run waits for the other's to end.
- **The clean room is never touched.** The machine also holds the owner's RAW clean room (containers `cleanroom` and `cleanroom-proxy`), which must never see LibRaw's source, and this repository carries it (`third_party/libraw`). The runner touches no container but its own, mounts nothing of `~/cleanroom*`, and refuses to work in a folder there.
- **The token.** It is fine-grained: this repository only, "Commit statuses: read and write", nothing else. It lives at `~/.config/tonality-ci/github-token` (mode 600). Without it, the runner still checks and logs, and posts nothing.

### Installing and running it

1. **Install, from a checkout on the Beelink.** `dev/beelink-ci install` copies the runner to `~/tonality-ci/bin/tonality-ci`, and the dev image's Dockerfile, plus cargo-deny, to `~/tonality-ci/image/`. It then starts a systemd user timer that runs a pass every five minutes. Lingering must be on, so that it runs with nobody logged in.
2. **Reinstall after changing either file.** The timer never runs the repository's copy, and the image is built from the installed Dockerfile alone. So a commit can't change the runner or the toolchain.
3. **What a pass does.** For each branch head not yet checked: a checkout of the commit, `dev/ci-checks fetch` with network, then `dev/ci-checks` without. `TONALITY_CI_BRANCHES` (a regular expression) narrows the branches.
4. **Where to look:**
   - State: `~/tonality-ci/state/<commit>` (delete one to check that commit again).
   - Logs: `~/tonality-ci/logs/` (`ci.log`, `image.log`, and one log for each commit).
   - The service: `journalctl --user -u tonality-ci`.
5. **Reading a result from elsewhere:** `gh api repos/LeoSavard/tonality-editor/commits/<sha>/statuses`, or the tick beside the commit on GitHub.
