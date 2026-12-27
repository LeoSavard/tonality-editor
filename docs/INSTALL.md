# Installing Tonalité

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Tonalité is one program, `tonality serve`. It reads your photo folders, renders on your GPU, and serves the
editor to a web browser. Your edits are saved in a small `.xmp` file beside each photo; nothing else in your
photo folders is ever created or changed.

There are four ways to run it. Pick the first one that fits:

| Way | Best for | What you get | What you need |
|---|---|---|---|
| [1. One file](#1-one-file) | Trying it on your own computer | The core editor | Linux on x86-64 |
| [2. The installer](#2-the-installer) | A home server, or any machine you want to keep it on | The core plus any modules you choose | Docker (or Podman) |
| [3. Your own compose file](#3-your-own-compose-file) | People who manage their containers by hand | The same image as the installer | Docker |
| [4. From source](#4-from-source) | Working on Tonalité itself | Everything, built locally | Docker (or Podman) |

[What each way needs](#what-each-way-needs) and [when you need administrator rights](#when-you-need-administrator-rights)
are summed up at the end.

## How it fits together

```mermaid
flowchart LR
  photos["Photo folders<br/>RAW, JPEG, PNG, TIFF"] --> tonality
  browser["Web browser<br/>on any device"] <-->|"edits, previews"| tonality
  tonality["tonality serve<br/>reads, renders on the GPU"] --> xmp[".xmp sidecar<br/>beside each photo"]
  tonality --> exports["Exports<br/>JPEG or TIFF, downloaded"]
  tonality --> cache["Its own state and cache<br/>settings, presets, proxies"]
```

The modules add their own inputs and outputs; see [the modules](#the-modules).

## 1. One file

Download `tonality-<version>-linux-x86_64.tar.gz` from the
[latest release](https://github.com/LeoSavard/tonality-editor/releases/latest), unpack it and run it:

```sh
tar -xzf tonality-v0.1.2-linux-x86_64.tar.gz
./tonality                                 # edits ~/Pictures and opens your browser
./tonality serve ~/Photos /mnt/archive     # edits these folders; open the address it prints
./tonality serve --config tonality.toml    # uses a configuration file (see deploy/tonality.toml.example)
```

It listens on this computer only (127.0.0.1), on the first free port from 8080. Its settings go to
`~/.local/state/sidecar` and its cache to `~/.cache/sidecar`; nothing is written beside the program.

The file holds the core editor only. For the modules, use the installer.

**Where it runs.** On Linux x86-64 with glibc 2.35 or later: Ubuntu 22.04, Debian 12, Fedora 36 and their later
versions, among others. It carries its own libjpeg and OpenMP library, so it needs nothing else from the system but
libstdc++. v0.1.1's file is the exception: built before that change, it asks for Ubuntu's `libjpeg.so.8`, so on
Fedora or Debian, use a later release or build it yourself ([From source](#4-from-source)). There are no macOS or
Windows builds yet.

**What it needs.** A GPU driver with Vulkan; without one, Tonalité renders on the CPU, several times slower. If
[ExifTool](https://exiftool.org) is installed, exports keep the camera's metadata; without it they carry only
Tonalité's own.

## 2. The installer

```sh
git clone --recurse-submodules https://github.com/LeoSavard/tonality-editor.git
cd tonality-editor
./install
```

The installer builds a container image with the parts you choose, writes its settings, starts it and checks that
it answers. It needs bash 4 or later, git, and Docker with Compose. (On a machine with Podman instead of Docker,
see [Rootless Podman](#rootless-podman).)

### What it asks

First, which parts to build:

- **Everything**: every module, including the model masks. Modules added by later versions are turned on
  automatically.
- **The core only**: the editor, nothing else.
- **A checklist**: pick the modules yourself (see [the modules](#the-modules)).

Then only the questions those parts need. Each one proposes an answer; press Enter to keep it.

| Question | What to answer |
|---|---|
| Photo folders | The full paths of your photo folders, separated by `:`. With the video module, none (`-`) is an answer: a server of films alone, which then needs a folder of films or the phone's videos folder. |
| Read-only? | Answer yes only if Tonalité must not write to the folders. It then can't save your edits there, and the editor says so. |
| The account that owns the photos | The `UID:GID` that owns your photo files (proposed from the first folder; for films alone, from the videos folder or the first folder of films). Tonalité runs as this account, so the `.xmp` files it writes are yours. |
| Port | Proposed: the first free port from 8080. |
| Address | `127.0.0.1` keeps it on this machine. Read [Using it from other devices](#using-it-from-other-devices) before changing it. |
| GPU | `nvidia`, `dri` (Intel or AMD) or `none`. The installer detects which you have. |
| HEIC | Off unless you turn it on. See [the modules](#the-modules) for why. |

Some modules add questions of their own:

- **Uploads:** the folder that photos uploaded from a phone or computer go into, and how many it may hold.
- **Immich:** Immich's address, the file holding its admin API key, whether you serve Tonalité over HTTPS, the
  Docker network Immich is on, and where Immich's own container sees each of your photo folders.
- **Film:** a folder of stock files to import, and the two standards' files that colour stocks are measured
  with. Both are optional.

Finally, on the first run only, the name of the Compose project. The volumes holding Tonalité's settings and
cache are named after it.

### What it does

1. It builds the image, or downloads a published one when your choices match it exactly (see below).
2. It writes `compose.yaml`, `tonality.toml` and your answers (`tonality.install`) to `deploy/installed/`.
3. It imports the film stocks, if you gave any.
4. It starts Tonalité, waits until it answers, and checks that it reports the modules you chose.

Two images are published for each release, both without HEIC and with RAW decoding in the browser:

- the core: `ghcr.io/leosavard/tonality-editor:v0.1.2`, also tagged `latest`;
- everything, with the models: `ghcr.io/leosavard/tonality-editor:v0.1.2-full`, also tagged `full`.

When your clone is at a release tag and your choices match one of them exactly, the installer downloads that image
instead of building it. If the download fails, it builds the image.

### Running it again

Run `./install` again after updating your clone (`git pull`). It shows your previous answers: press Enter to
rebuild with them, or `e` to go through the questions again. If the new version misbehaves, `./install --back`
starts the previous image with its own settings; run it again to return.

### Options

| Option | What it does |
|---|---|
| `--all`, `--core`, `--modules film,luts` | Chooses the parts without asking. Module names are in `deploy/options.toml`. |
| `--add-on depth-da3,subject-hr` | Also builds these [add-ons](#add-ons). `--add-on none` stops using them. |
| `--set KEY=VALUE` | Answers a question in advance. The keys are those in `tonality.install` (`port`, `gpu`, `photos`, …). Repeat it for several. |
| `--set writable=/a:/b` | With read-only folders, keeps these ones writable: an editing folder beside read-only archives, for example. |
| `--set prores_raw=SOURCE` | With module Video formats, builds a ProRes RAW decoder into the image from a git repository of your own (`https://…`, `git@…` or a folder, with `#branch` if not its default). This repository has none (docs/VIDEO.md, "ProRes RAW"). The image is then always built, never pulled. `--set prores_raw=-` builds without it again. |
| `--config FILE` | Uses an existing `tonality.toml` as it is, instead of the folder questions. It then asks which folder of this machine each of its folders comes from. |
| `--dir DIR` | Keeps the compose file and the answers in `DIR` instead of `deploy/installed/`. |
| `--yes` | Keeps the current answers without asking. It fails on a first install. |
| `--print` | Writes the files, but builds and starts nothing. |
| `--build` | Builds the image even where a published one could be downloaded. |
| `--back` | Starts the previously installed image, with its settings. |

Without a terminal (in a script, for example), give every answer by option: `--yes`, or one of `--all`, `--core`
and `--modules`, plus `--set` for the rest.

### Rootless Podman

The scripts call `docker`. On a machine with rootless Podman and no Docker (Fedora Server, for example), put
`dev/podman` first on your `PATH`. Its `docker` command runs Podman and corrects how files are handed back to you.

```sh
systemctl --user enable --now podman.socket   # Compose talks to Podman through this socket
sudo dnf install -y docker-compose            # `podman compose` uses it
PATH="$PWD/dev/podman:$PATH" ./install --set user=0:0
```

Answer the account question with `0:0`, as above. Under rootless Podman, root inside the container is you
outside, so your edits are saved as your own files; any other account would be a different user on your machine
and couldn't write to your folders. For an Intel or AMD GPU, add `--set gpu=dri`.

To have Tonalité start again after a reboot:

```sh
loginctl enable-linger $USER
systemctl --user enable podman-restart.service
```

## 3. Your own compose file

[`deploy/compose.yaml`](../deploy/compose.yaml) is a commented example: one photo folder, a GPU, and two volumes
for Tonalité's settings and cache. Use a published image, or build your own:

```sh
docker pull ghcr.io/leosavard/tonality-editor:latest              # the core, as published
docker pull ghcr.io/leosavard/tonality-editor:full                # everything, with the models
docker build -t tonality .                                        # the core, built here
docker build -t tonality --build-arg FEATURES=full --target ml .  # everything, built here
```

| Build option | What it does |
|---|---|
| `--build-arg FEATURES=film,luts` | Builds in these modules (`full` for all of them). |
| `--target ml` | Adds the model-mask program and its models. Needed for `masks` and `depth`. |
| `--build-arg HEIF=1` | Adds HEIC support (see [the modules](#the-modules)). |
| `--build-arg BROWSER_RAW=0` | Leaves out RAW decoding in the browser, for a faster build. |

For several folders with names of their own, or settings the command line doesn't reach, write a `tonality.toml`
(see [`deploy/tonality.toml.example`](../deploy/tonality.toml.example)) and start the container with
`serve --config`.

## 4. From source

Everything builds inside a development container, so the only thing to install is Docker (or Podman):

```sh
git clone --recurse-submodules https://github.com/LeoSavard/tonality-editor.git
cd tonality-editor
./dev/bootstrap                     # once: the dev image, the web app's packages, generated files
./dev/serve                         # a local server; it prints its address
./dev/run cargo test --workspace    # any command, inside the container
```

To build the single file:

```sh
./dev/run sh -c 'cd web && npm run -s generate && npm run -s build'
./dev/run cargo build --release -p tonality --features embed-web
```

To build outside the container, you need what [`dev/Dockerfile`](../dev/Dockerfile) installs: Rust (edition
2024) with the `wasm32-unknown-unknown` target, Node 24, a C and C++ compiler, pkg-config, the zlib and libjpeg
headers, and a Vulkan loader and driver.

Start with [HANDOFF.md](HANDOFF.md) for where the work stands, then [ARCHITECTURE.md](ARCHITECTURE.md) for the
code.

## The modules

The core is the editor: RAW development, local adjustments, history, presets and export. Each module adds a feature
and, often, an input of its own. In the diagram, the rounded boxes are the modules: what you bring is on their
left, and what you get on their right.

```mermaid
flowchart LR
  cube[".cube LUT files"] --> luts(["Look LUTs"]) --> look["A look after develop"]
  icc["Printer ICC profiles"] --> proof(["Soft proofing"]) --> warn["A print preview<br/>with gamut warning"]
  stocks["Film stock files"] --> film(["Film"]) --> filmlook["Negatives, film stocks,<br/>cyanotype, tintype"]
  phone["Photos from a phone<br/>or a computer"] --> intake(["Uploads"]) --> folder["The photos, in a folder<br/>on the server"]
  immich["An Immich server"] --> imm(["Immich"]) --> back["Sign-in, Immich's photos,<br/>exports sent back"]
  models["Four built-in models<br/>(the larger image)"] --> masks(["Model masks"]) --> sel["Subject, sky, skin, hair,<br/>clothes and depth masks"]
  sel --> depth(["Depth effects"]) --> blur["Lens blur and haze<br/>by distance"]
  weights["Model weights,<br/>from their publishers"] --> addons(["Add-ons"]) --> better["Finer masks or depth"]
  iphone["Tonalité for iPhone"] --> devices(["Devices"]) --> help["The phone's heavy work<br/>done on this server"]
```

| Module | What it adds | What it needs |
|---|---|---|
| Look LUTs (`luts`) | A `.cube` file applied as a look after develop | Your `.cube` files |
| Soft proofing (`proof`) | A preview of the picture through a printer profile, with a gamut warning | Your printer's ICC profiles |
| Virtual copies (`copies`) | More than one version of a photo, each with its own history | Nothing |
| Film (`film`) | Negatives, black-and-white and colour film stocks, developers, cyanotype and tintype | Stock files, optionally; colour stocks also need two standards' files |
| Uploads (`intake`) | Uploading photos from a phone or computer into a folder on the server | One of your photo folders to receive them |
| Immich (`immich`) | Sign-in with Immich, opening its photos, sending exports back, sharing from a phone. Turns on Uploads | A running Immich, and its admin API key |
| Model masks (`masks`) | Subject, sky, skin, hair, clothes and depth masks from four models | The larger image. Best with about 4 GB of free GPU memory; otherwise the models run on the CPU, more slowly |
| Depth effects (`depth`) | Lens blur and haze by distance | Model masks |
| Devices (`devices`) | Tonalité for iPhone paired with this server, which then does the phone's heavy work: masks and full-size exports | HTTPS in front, and a rule letting the phone through ([below](#the-phone-app)) |

Two build options are asked separately:

- **HEIC** is off unless you choose it. Every good HEIC decoder (libheif) is under the LGPL, and HEVC is covered
  by patent pools, so Tonalité never builds one in: with this option, the image includes libheif's decoder and
  Tonalité runs it as a separate program. The published images don't include it.
- **RAW decoding in the browser** is on by default. It lets a browser develop a RAW file without the server's
  help. It makes the build longer, because it needs Emscripten.

### Add-ons

An add-on is a model that no Tonalité image ships, usually because its licence lets you use it but doesn't let
Tonalité distribute it. Your server downloads it from its publisher and builds it for itself:

```sh
./install --add-on subject-hr,depth-da3    # build these with the image
./install --add-on none                    # stop using add-ons
```

`segment-sam21` (a mask for each person) builds SAM 2.1 at the size its recipe chooses; another is chosen with
`--set segment_size=tiny|small|base-plus|large`, kept for the next rebuilds.

The installer rebuilds the add-ons each time it rebuilds the image, so they always match. **Settings → Models** in
the editor lists them, with their licences and the GPU memory they need. The add-ons themselves are described in
[addons/README.md](../addons/README.md).

## Using it from other devices

**Tonalité has no sign-in of its own** (the Immich module adds Immich's). Anyone who can reach its address can
edit your photos, which is why it listens on this machine only. To use it from a phone or another computer, put
something that checks who is asking in front of it: a reverse proxy with a login, a Cloudflare Tunnel with Access,
or `tailscale serve`.

Serve it over HTTPS. Browsers only allow WebGPU on secure pages (HTTPS, or `localhost`); without WebGPU the editor
still works, but the server renders every change, which is slower.

### The phone app

With the Devices module, Tonalité for iPhone can be paired with this server: **Settings → Devices → Connect a phone**
shows a QR code, the app scans it, and from then on the phone proves who it is with a token of its own. The app
can't get past a login page, so the proxy in front lets one path through without its login: **`/api/device/`**.
Tonalité checks every request there itself and refuses any without a paired phone's token
([DEVICES.md](DEVICES.md)). Everything else keeps the login.

Tonalité also refuses that path over plain HTTP. It learns the scheme and the phone's address from the proxy's
`X-Forwarded-Proto` and `X-Forwarded-For`, which the proxies below send; it believes them only from this machine or
its private network. Replace `8080` with the port Tonalité listens on.

**Caddy** (it sends both headers itself):

```caddyfile
photos.example.com {
	handle /api/device/* {
		reverse_proxy 127.0.0.1:8080
	}
	handle {
		# your login here, as before (forward_auth, basic_auth, …)
		reverse_proxy 127.0.0.1:8080
	}
}
```

**nginx:**

```nginx
location /api/device/ {
    proxy_pass http://127.0.0.1:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    client_max_body_size 512m;    # a large RAW, as [devices] upload_limit allows; footage comes in 64 MB pieces
}
location / {
    # your login here, as before (auth_request, auth_basic, …)
    proxy_pass http://127.0.0.1:8080;
}
```

**Traefik:** a second router for the same host with `PathPrefix(`/api/device/`)` added to its rule, a higher
`priority`, and none of the login middlewares. Traefik sends both headers itself.

**Cloudflare Tunnel with Access:** in Zero Trust → Access → Applications, add a self-hosted application for
`photos.example.com/api/device/` with one policy, action *Bypass*, include *Everyone*. A more specific path takes
precedence, so the rest of the host keeps its policy.

**`tailscale serve`:** nothing to add. The phone needs Tailscale on it, and pairs with the same code.

If the QR code shows an address the phone can't reach (the page was opened by a local address), set the one it
should use:

```toml
[devices]
public_url = "https://photos.example.com"
```

**Sending footage from a computer's Terminal.** The same path serves `tonality-send`, the command-line tool that sends
a camera's card or a folder from a Mac or a Linux computer as the Send footage page does: the page's *From a
computer's Terminal* → *Set up a computer…* shows the line to paste into that computer's Terminal (`curl -fsSL
https://photos.example.com/api/device/send/install | sh -s -- <code>`), which installs it and pairs the computer.
Nothing to add to the proxy: the tool and its installer are under `/api/device/`. How to use it: [SEND.md](SEND.md).

**Footage from the phone.** Tonalité NLE's camera can send its takes to a folder of their own on this server, the
videos folder, filed by day and take (`<videos>/2026/2026-12-12/<take>/mosaic.mov`). Give the container a folder for
them, read-write, and name it:

```toml
[devices]
videos = "/videos"        # as the container sees it: a volume such as /srv/videos:/videos
# The day's folders, as a root's storage template: this one files a take beside videos kept by month,
# <videos>/2026/12.December/2026-12-12/<take>/mosaic.mov. Unset: {{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}.
# Settings → Storage can set each kind's apart, over this (docs/VIDEO.md, "Storage settings").
videos_template = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"
videos_month_locale = "en"  # the language of {{MMMM}}
footage_limit = 256       # the largest file, in GB
videos_reserve = 20       # GB the disk keeps free: a file that would leave less is refused before it is sent
videos_quota = 500        # GB the phone's footage may take here, its takes' folders counted whole; 0 (unset): no
                          # allowance but the disk's. Needed for a volume of its own, which has no size to stop at.
videos_in_immich = false  # with Immich: videos brought in from a phone, and films developed from takes, go to each
                          # person's Immich instead (docs/DEVICES.md, "Footage in Immich"); also in Settings → Devices
```

The room left is shown where it matters: on the Videos page and in Settings → Devices ("Phone footage: 120 GB used
of the 500 GB it may take here · 380 GB left"), and to the phone before it sends, which is refused a take that
would go past the allowance. The server's administrator (an Immich administrator; anyone, without sign-in) can
change the allowance in Settings → Devices; that one is kept in the state directory and goes over `videos_quota`
until *Use the configuration's* takes it back.

Each file arrives in 64 MB pieces that resume where they stopped, is checked against its SHA-256 and only then
moved into place. Tonalité never opens these files; Tonalité NLE's server reads the folder. Without `videos`, the
phone is told this server takes no footage.

**Footage from a computer.** With the videos folder set (and, for photos, an editing folder), Home offers *Send
footage*: a camera's card, the phone's library drive or any folder on a laptop, sent from the browser into the
folders this server reads, each file where its kind goes, nothing sent twice, and an interrupted file resumed where it
stopped (docs/VIDEO.md, "Send footage"). It is the browser's own session, behind your login; files come in 64 MB
pieces, so a proxy in front must take a body that large (nginx: `client_max_body_size 64m;` or more where the page is
served). Photos go to the photo folder named under `[push]`, filed by that folder's storage template (a library Immich
scans, with Immich's template, files them beside its own); unset, to the uploads folder:

```toml
[[roots]]
name = "Photos"
mount = "/photos/library"
template = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"

[push]
photos = "Photos"         # a root's name; new files are only added there, never one moved or replaced
```

`./install` asks for it with the videos folder (with modules Devices and Video): one of the photo folders, and its
template (`--set push_photos=/srv/photos/library --set push_template=…`); that folder is then mounted read-write.

With `./install`, module Devices asks for the videos folder (or `--set videos=/srv/videos`), mounts it read-write at
`/videos` and names it in the configuration it writes, with the template and the allowance asked after it (`--set
videos_template=…`, `--set videos_quota=…`, 0 for none). With Immich, give the folder Immich's external library
scans, with Immich's storage template, and the phone's takes are filed beside its videos. Without a folder to give,
`volume` (`--set videos=volume`) keeps the footage in a Docker volume of its own, `videos`; the allowance is then
required. With `--config`, the configuration is yours: add `videos = "/videos"` under `[devices]` (and
`videos_quota` for a volume), as the installer reminds you.

## What each way needs

| | One file | Installer | Your own compose file | From source |
|---|---|---|---|---|
| System | Linux x86-64, glibc 2.35+ | Linux | Linux | Linux |
| Tools | None | bash 4+, git, Docker with Compose (or rootless Podman with docker-compose) | Docker with Compose | git, Docker or Podman |
| NVIDIA GPU | The NVIDIA driver | The NVIDIA driver and the NVIDIA Container Toolkit, with its CDI file | The NVIDIA driver and the NVIDIA Container Toolkit | As for the installer |
| Intel or AMD GPU | The Mesa driver | Nothing more (`/dev/dri`) | Nothing more (`/dev/dri`) | Nothing more |
| No GPU | Works, on the CPU | Works, on the CPU | Works, on the CPU | Works, on the CPU |
| System libraries | glibc 2.35+, libstdc++ | In the image | In the image | In the dev image |
| ExifTool | Optional, for camera metadata in exports | In the image | In the image | In the dev image |
| Model masks | Not available | The larger image (chosen with *Everything* or the checklist) | `--target ml` | `./dev/ml-models` fetches and converts the models |

## When you need administrator rights

Tonalité itself never needs `sudo`, and neither does the installer: it only writes inside the clone, and the
container runs as the account that owns your photos. You need administrator rights only to set up what it relies
on:

| Step | Needs `sudo`? |
|---|---|
| Installing Docker or Podman | Yes, once, through your package manager. |
| Running `docker` without `sudo` | Yes, once: adding yourself to the `docker` group. (That group is as powerful as root; rootless Podman avoids it.) |
| `docker-compose` for rootless Podman | Yes: `sudo dnf install -y docker-compose`. |
| NVIDIA GPU in a container | Yes: installing the NVIDIA Container Toolkit and writing its CDI file, usually `sudo nvidia-ctk cdi generate --output=/etc/cdi/nvidia.yaml`. Intel and AMD need nothing. |
| ExifTool, for the single file | Yes, but it's optional. |
| Restarting after a reboot (rootless Podman) | No: `loginctl enable-linger` and `systemctl --user` work for your own account. |
