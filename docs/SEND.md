# Sending footage from a computer's Terminal

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Asked by the owner on 2026-12-17 (a command-line tool on the Send footage page's routes, after the page), approved
on 2026-12-22 (build list item 2.5): it replaces the shell script they sent their cards with (rsync, the mounted media
picked by number, a dry run, the card's `MEDIAPRO.XML` and `THMBNL` left out). Built 2026-12-27:
`tools/send/tonality-send`, `tools/send/install`, served by `crates/api/src/send_tool.rs`; the routes are
DEVICES.md's, "Send footage from a computer".*

`tonality-send` sends a camera's card, the phone's library drive or any folder from a Mac or a Linux computer to a
Tonalité server, exactly as the Send footage page does (VIDEO.md, "Send footage"): the server plans the folder (what
each file is, where it goes, what is already there), shows it, then takes each file in pieces that resume where they
stopped. It needs modules `devices` and `video` on the server (`intake` for photos), as the page does.

## Install

On the server's **Send footage** page, open **From a computer's Terminal** and press **Set up a computer…**. The page
shows one line. Paste it into the Terminal of the computer to send from (on a Mac: Applications → Utilities →
Terminal) and press Return:

```sh
curl -fsSL https://photos.example.com/api/device/send/install | sh -s -- 3f9c…e21a
```

The line works once, for ten minutes. It:

1. fetches `tonality-send` from the server, its address written in, into `/usr/local/bin` where this user may write
   there and it is on the `PATH` (a Mac with Homebrew on Intel), else `~/.local/bin`, which it then adds to the `PATH`
   in the login shell's profile (`~/.zprofile` for the Mac's zsh; `~/.bash_profile` or `~/.profile` for bash): open
   a new Terminal window to use it by name;
2. pairs the computer with the server (`tonality-send pair <code>`): it shows in Settings → Devices as "<the computer's
   name> (tonality-send)", and can be removed there. Its token is kept in `~/.config/tonality-send/config` (mode 600;
   `$XDG_CONFIG_HOME` where set).

**Then give it library access, by hand** (the owner, 2026-12-27: exactly as for a phone). Paired, the computer may not
send yet, and the line ends by saying so, with a failure:

```text
This computer is paired. Give it library access in Settings → Devices on https://photos.example.com (it is listed
there as "Léo's MacBook Pro (tonality-send)": tick Can open this server's photos and films), then run tonality-send again.
```

In the server's Settings → Devices, tick *Can open this server's photos and films* beside it; the page says the same
beside the line. Until then `tonality-send status` and every send say that sentence and exit 1.

Without the page: `curl -fsSL https://photos.example.com/api/device/send/install | sh` installs it alone, and
`tonality-send pair <code>` pairs it with a code from Settings → Devices → *Connect a phone*; then the same tick.

Nothing else is installed or needed: the Mac's own `sh`, `curl`, `awk`, `find`, `stat` and `shasum` do the work. Fetched
with `curl`, the file carries no quarantine flag, so Gatekeeper has nothing to ask.

## Use

```sh
tonality-send list                 # the cards and drives plugged in, by number
tonality-send --dry-run 1          # the plan for the first: what each file is and where it goes; nothing sent
tonality-send 1                    # send it (asks first; --yes doesn't)
tonality-send 1 3                  # two at once: both planned and shown, one question, then each sent
tonality-send ~/Pictures/Trip      # any folder
tonality-send                      # the list, then which to send
```

The volumes are those in `/Volumes` on a Mac (the startup disk left out) and in `/media/$USER` and
`/run/media/$USER` on Linux, numbered in the order `list` shows them; a camera's card (a `DCIM`, `PRIVATE/M4ROOT` or
`AVCHD` folder) and the phone's library drive are said so.

**The plan** is the server's answer, never the computer's guess. For each folder: how many files of each kind, the
folder each kind goes to by the name the server gives it and the day's folders under it (Settings → Storage's
folders and schemes), then what is already here, refused (with its reason), not readable here and left out:

```text
NIKON D850 (/Volumes/NIKON D850): 433 files
  Photos: 204 (9.8 GB)
    Library › 2026/12.December/2026-12-20                   120
    Library › 2026/12.December/2026-12-21                    84
  Videos: 6 (14 GB)
    Videos › 2026/2026-12-21                                  6
  Sidecars: 208 (2 MB), each beside its photo or clip
  Already here: 12
  Left out: 3 (a hidden file, a thumbnail the camera made, the card's own index of its clips)
  To send: 418 files, 24 GB · 1.2 TB free in the videos folder
```

`--verbose` adds every file and where it goes, and each one as it arrives; `--dry-run --json` prints the plan as the
server answered it (`contract/server/push-plan-card.json`).

**Sending** shows one line that moves: the file, how much of everything has arrived, the rate and the time left. The
files go in the page's order: photos, films and takes first, then the sidecars beside them, then each panorama's
record, which makes its package whole. The phone's exports are left out unless asked (`--exports`), as the page offers
them unticked.

**Stopped** (Ctrl-C, the computer asleep, the connection lost for good): what arrived is kept on the server, and the
same command again goes on where each file stopped. A dropped connection is tried again five times first, the server
saying where the file stands. **Sent again**, a folder finds everything already there and sends nothing: the server
knows a file by its name and size where it would go, and by what it filed before. Nothing on the server is ever
replaced: a file of the same name and another size gets `-1`, `-2` … before its extension.

**Checked**: every file is read once more for its SHA-256, which the server checks before filing it, whatever its size
(the owner, 2026-12-27: always). A file larger than the computer's memory is read twice from the card for it;
`--no-verify` checks none.

**Exit status**: 0 when everything to send is on the server; 1 when something couldn't be sent, each file with the
server's sentence ("There isn't room for C0004.MP4 in the videos folder: …"), or the command failed ("No such folder:
…", "Couldn't reach https://…: …", "This device isn't paired with this server, or was removed. …"), or the computer
has no library access yet ("This computer is paired. Give it library access …", from `pair` and `status` too); 2 for a
command line it doesn't understand; 130 when stopped.

Other commands: `tonality-send status` (the server, this computer as it knows it, whether it may send, and where each
kind goes today: `GET /api/device/storage`), `tonality-send unpair` (forgotten here and on the server),
`tonality-send help`.

**Environment**: `TONALITY_SEND_SERVER` another server than the one it was installed from; `TONALITY_SEND_CURL_OPTS`
more options for `curl` (`--cacert` for a private certificate authority, a proxy); `TONALITY_SEND_PIECE` a smaller
piece, in bytes, for a proxy that limits a request's size (the server's is 64 MB); `TONALITY_SEND_VOLUMES` the folders
holding the volumes, separated by `:`.

To remove it: `tonality-send unpair`, then delete `tonality-send` from `~/.local/bin` (or `/usr/local/bin`) and the
two lines the installer added to the profile.

## Why a shell script

The owner's laptop is a Mac with no Rust or Python assumed. The choice was between a Rust binary built in the server's
image for macOS (arm64 and x86_64) and Linux, and a POSIX shell script served by the server. The script won:

- **Nothing to build, sign or install.** A Mac binary would need cross-compiling in the image (an SDK or zig), a
  signature for arm64, and a quarantine flag cleared after a browser download; the script is text the Mac's own `sh`
  runs, fetched by `curl`, with the server's address written in as it is served.
- **The hard parts are the server's.** An upload is named by who sends it and the file's path, size and modified time,
  and the server keeps what arrived of it and says where it stands, so resuming is asking; filing, skipping what is
  there, and every rule of what goes where are the server's too. What is left on the computer is listing a folder,
  sending byte ranges (`tail -c +N | head -c n | curl --data-binary @-`) and reading JSON, which `awk` does.
- **Tested here as the Mac runs it.** The same file runs under `dash` and `bash --posix` (the Mac's `/bin/sh` is bash
  3.2 in POSIX mode), with GNU's and BSD's `stat` (told apart at run time), and with mawk and the one-true-awk the Mac
  ships; the smoke test runs the line the page shows.
- **The owner's old tool was a shell script**, and they can read this one.

What it costs: JSON read in `awk` (the server's JSON is plain: strings, numbers, no escapes beyond `\"` and `\\` in
practice), and a progress line that moves per piece (64 MB) rather than per byte.

## How it works

- **The routes**: the device's Send footage routes, by the computer's token, with the `library` grant (DEVICES.md,
  "Send footage from a computer"): `POST /api/device/push/plan`, then per file `POST /api/device/push/uploads` and
  `PATCH /api/device/push/uploads/{id}` pieces at `Upload-Offset` (`GET` where it stands). The handlers are the page's
  (`crate::push`); a device's plans and uploads are its own.
- **What it lists**: every file under the folder, its path the folder's own name first (`NIKON D850/DCIM/…`), its size,
  its modified time and that day on the computer's clock, as the page lists a folder. Hidden folders aren't listed
  (`.Spotlight-V100`, `.Trashes`, often unreadable): the server leaves out everything in them, as it leaves out every
  hidden file, which are listed for it to say so. What is left out and why (`MEDIAPRO.XML`, `THMBNL/`, `._…`) is the
  server's rule (`push::classify`), so the page and the tool can't differ.
- **The pieces**: the plan's `piece` (64 MB), each read from where the file stands on the server; a `409` says where
  that is, and the next piece starts there. A piece cut short keeps what arrived.
- **The token** is given to `curl` in a file of its own (`-K`), never on its command line, where other users of the
  computer could read it.
- **Served** at `GET /api/device/send/tonality-send` and `GET /api/device/send/install`, under the device prefix,
  which the proxy in front already lets through without its login (INSTALL.md, "The phone app"), without a token: a
  computer has none before it pairs, and neither file holds anything but the server's address (`[devices] public_url`,
  else the address asked; only a plain address is written in). Over HTTPS only, as every route there.

## Tests

- `send_tool.rs`'s tests: each script has one place for the address, and only a plain address is written in.
- `devices.rs`'s `pushing_is_the_librarys` (the push routes refused without a token or with one no device holds,
  `401`; without the library, `403`; accepted with both), `a_computer_pairs_as_a_phone_does` (the code's install line;
  no library access until it is given, the refusal the sentence the tool tells apart), `the_tools_files_need_no_token`.
- `contract.rs`'s `the_tools_plan_is_the_browsers`: a card planned through the device's route is the browser's plan,
  file for file (`contract/server/push-plan-card.json`).
- `web/scripts/send-cli-smoke.mjs` (`dev/release/smoke.tsv`, `send-cli`): the page's line run as a Terminal runs it,
  which pairs and then says to give library access, as `status` and a plan do, each exiting 1; the access given by
  Settings → Devices' route (`PUT /api/devices/{id}/grants`); the card listed by number, the dry run, a send stopped part way and resumed, every file where the plan said, byte
  for byte, everything already there the third time, and the failures' exit statuses and sentences.
