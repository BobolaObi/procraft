# The plugin store

How people find, install and update plugins from inside the app: a list kept in a GitHub
repository of the app's own, each plugin in its author's own repository, everything shown on the
Plugins page. It follows a common community-plugin store design (a reviewed list in one repository,
plugins released from their authors' own, a browser of cards with a detail pane) and replaces the
plan in [`plugins/v2.md`](plugins/v2.md#8-finding-and-installing-plugins), section 8. The same store
is in ProCraft and ToonCraft, and one `.craft-plugin` file runs in both, but they are separate apps
and each reads a list of its own: ProCraft's `bearcraft-studios/procraft-plugins`, ToonCraft's
`bearcraft-studios/tooncraft-plugins`.

Status: the app side is built (the list read and cached, Browse, a plugin's page, Install, Update,
Remove, Install from URL) on the Full interface, Pocket and the desktop. ProCraft's list repository
and its Actions don't exist on GitHub yet (see [Going live](#going-live)); until they do, Browse
says the list can't be reached, and Install from URL works as it will.

## Contents

1. [The pieces](#1-the-pieces)
   (and [the Plugins page: core and community](#the-plugins-page-core-and-community))
2. [Formats](#2-formats)
3. [Listing a plugin](#3-listing-a-plugin)
4. [Fetching and caching](#4-fetching-and-caching)
5. [Browse](#5-browse)
6. [A plugin's page](#6-a-plugins-page)
7. [Install](#7-install)
8. [Updates](#8-updates)
9. [Install from URL](#9-install-from-url)
10. [Remove](#10-remove)
11. [Safety](#11-safety)
12. [Shared and per app](#12-shared-and-per-app)
13. [Going live](#going-live)
14. [Later](#14-later)

## 1. The pieces

- **The list**: ProCraft's own public repository, `bearcraft-studios/procraft-plugins` (ToonCraft
  reads its own, `bearcraft-studios/tooncraft-plugins`, the same in every other way). It holds
  `plugins.json` (one entry per plugin) and `stats.json` (downloads, refreshed by an Action). A
  plugin is listed by a pull request adding its entry, reviewed by a maintainer.
- **Each plugin's own repository**, on its author's GitHub account. Its GitHub Releases carry the
  plugin file; its `README.md` is what the app shows on the plugin's page. The list holds no
  plugin files: updates come straight from the author's releases.
- **The app**: Browse on the Plugins page reads the list, shows each plugin's page, installs from
  the author's release, and offers updates. Nothing else in the app changes: the store lives on
  the Plugins page and in the plugin system, nowhere else.

### The Plugins page: core and community

The Plugins page has two sections:

- **Core plugins**: the plugins the app comes with (kept from the app's own file of each, known by
  what the file holds). Off as they come; each has its switch and its options on its card. Unlike
  the common design, a core plugin can be **removed** like any other: its folder and settings go.
  It stays removed when the app starts again and when the app updates (the app writes down each
  core plugin it ever added, in the plugin folder's `added` note, and never adds one again). Removed
  core plugins are listed under the section, each with **Restore**, which adds the app's own file of
  it again, off, offline.
- **Community plugins**: everything else (from the store, from a URL, imported from a file):
  Restricted mode at the top (it concerns only these), the store's card (**Browse plugins**, with the
  updates known, and **Check for updates**), then each plugin's card with its switch, options and
  Remove.

Core or community is only where a plugin came from: the app holds no code for any one plugin.

## 2. Formats

### `plugins.json`

```json
{
  "schema": 1,
  "plugins": [
    {
      "id": "jane.grid-tools",
      "name": "Grid Tools",
      "author": "Jane Doe",
      "description": "Adds grid layers, and a panel to set their spacing.",
      "repo": "jane/grid-tools",
      "apps": ["procraft", "tooncraft"],
      "minAppVersion": "0.0.9",
      "tags": ["layers", "guides"]
    }
  ]
}
```

| Field | Rule |
|---|---|
| `id` | The plugin's id, as its manifest gives it: lower case, dotted, at least two parts, not an app's own (`procraft.…`, `tooncraft.…`, `craft.…`). One entry per id. |
| `name` | 1 to 60 characters, plain (no control or invisible characters). |
| `author` | 1 to 60 characters, plain. |
| `description` | 1 to 200 characters, plain. One sentence. |
| `repo` | `owner/name` on GitHub, one entry per repository. |
| `apps` | The apps it runs in, by id (`procraft`, `tooncraft`), at least one. An app lists only the entries naming it, so an entry in ProCraft's list names `procraft`. |
| `minAppVersion` | Optional. The oldest app it runs on: one version for every app it names (`"0.0.9"`), or one per app (`{"procraft": "0.0.9", "tooncraft": "0.4.0"}`). |
| `tags` | Optional. Up to 8 words, each 1 to 24 characters of lower-case letters, digits and `-`. |

Each app's list is its own: a plugin that runs in ProCraft and ToonCraft has an entry in each list,
the same entry in both.

Fields the app doesn't know are passed over, so the list can grow without breaking older apps. A
bare array of entries (no `schema`) reads the same. An entry that breaks a rule is skipped, and
the rest of the list still reads; a second entry with an id or a repository already listed is
skipped too. The whole file is refused only if it isn't JSON, or is over 4 MB.

### `stats.json`

```json
{
  "schema": 1,
  "updated": "2026-12-14T03:00:00Z",
  "plugins": {
    "jane.grid-tools": { "downloads": 1234, "latest": "1.2.0", "updated": "2026-12-01T10:00:00Z" }
  }
}
```

Per plugin, by id: `downloads`, the plugin files downloaded from all its releases; `latest`, the
version of its newest release; `updated`, when that came out (UTC, as GitHub writes it): when the
plugin was last updated, which its card shows. Written by the list's Action only. Every field is optional; one that doesn't read is passed over. Browse
works without the file (every plugin at 0 downloads).

### A plugin's repository

- **A release per version**, its tag the version (`1.2.0` or `v1.2.0`), not a draft or a
  pre-release. Its assets carry **one plugin file**: the app takes the first asset ending
  `.craft-plugin`, else one ending in an app's older name for it (`.procraft-plugin`,
  `.tooncraft-plugin`). The file's manifest id must be the entry's id.
- **`README.md`** at the top of the default branch: what the plugin's page shows.
- Public, and building its plugin from its source (the SDK's template has a release workflow).

What the app reads of a release is GitHub's own answer for it (`GET /repos/{repo}/releases/latest`):
`tag_name`, `published_at`, `body`, and of each asset `name`, `browser_download_url`, `size` and
`digest` (`sha256:…`, which GitHub gives each asset uploaded since mid-2025).

## 3. Listing a plugin

1. The author makes a public repository with a release carrying the plugin file, and a README.
2. They open a pull request on ProCraft's list (`bearcraft-studios/procraft-plugins`) adding their
   entry at the end of `plugins.json`. A plugin that runs in ToonCraft too is listed there by a
   pull request on ToonCraft's list (`bearcraft-studios/tooncraft-plugins`), the same entry.
3. The list's check Action (see [Going live](#going-live)) reads the entry as the app does, finds
   the release, downloads the file, checks its manifest id is the entry's and that its `apps`
   agree with the entry's, and that it passes the app's own checks for a plugin file.
4. A maintainer reads the source and merges. From then on, Browse lists it.

Updates need no pull request: a new release is the update. A listing changes (its name, its
description, its apps) by another pull request.

## 4. Fetching and caching

Where the app reads from:

| What | Address |
|---|---|
| The list | `https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/plugins.json` |
| Downloads | `https://raw.githubusercontent.com/bearcraft-studios/procraft-plugins/main/stats.json` |
| A plugin's newest release | `https://api.github.com/repos/{repo}/releases/latest` |
| A plugin's README | `https://raw.githubusercontent.com/{repo}/HEAD/README.md` |
| A plugin file | The release asset's `browser_download_url`, through GitHub's redirect to its download host |

**When.** Only when the person asks: opening Browse, its Refresh, Check for updates, opening a
plugin's page, Install, Update and Install from URL. Nothing is fetched in the background, at the app's start, or
while Browse isn't open. Opening Browse reads the list again if the copy kept is over an hour old;
Refresh always does.

**Kept.** Each app keeps the store's files in a folder of its own beside the plugins (Android: the
app's `files/plugin-store`; the desktop: `plugin-store` beside `plugins` in the app's data
folder), written whole (beside the old file, then moved over it):

- `plugins.json` and `stats.json`: the last copies that read, as they came;
- `releases/<sha>.json` and `readmes/<sha>.md`: the last release and README read of each
  repository (`<sha>`: the first 16 hex digits of the SHA-256 of `owner/name`);
- `state.json`: when each was read and its `ETag`, and where each plugin installed from the store
  came from (see [Install](#7-install)).

Every read sends the `ETag` kept (`If-None-Match`), so an unchanged list costs a few bytes, and an
unchanged release costs nothing of GitHub's hourly allowance for apps without an account (60
requests an hour, by address; an answer of 304 doesn't count).

(The common design keeps its lists in memory only, five minutes after a good read and a minute
after a failed one, and retries a failed read through its vendor's proxy; this store keeps them on
the disk instead, so Browse works offline, and has no proxy.)

**Offline.** Browse shows the list kept at once, then reads it again. A read that fails leaves the
copy kept in place and says so above the list: "Couldn't reach the plugin list. This is the list
from 12 Dec 2026." With no copy kept, it says the list can't be reached, and Install from URL still
works when the network comes back. A list that comes back but doesn't read (damaged JSON) never
replaces a good one kept. A plugin's page shows the README and release kept when it can't read
them again.

**Limits.** The list and the downloads file: 4 MB each. A release's answer: 1 MB. A README: 512 KB.
A plugin file: 32 MB, as an import. Addresses are https only (http only to the computer's own
address, `localhost` or `127.0.0.1`, for authors serving a plugin they're writing). A redirect is
followed by the app (at most 10), each step https; from the store's own reads only to GitHub's
hosts (`github.com`, `*.github.com`, `*.githubusercontent.com`).

## 5. Browse

Plugins › Browse plugins (a page of its own on the Full interface and the desktop, a sheet on
Pocket):

- **A search field**: what is typed is split into words, and each must be in the plugin's name,
  author, description, id or tags (any case).
- **Sort by**, four orders, the one last used kept between runs (in the store's `state.json`):
  - **Most downloaded** (as it first comes);
  - **Recently updated**: its newest release first; plugins never released last;
  - **Recently listed**: the list's own order from its end (entries are added at the end);
  - **Name**, A to Z.
- **Show installed only**: only the plugins installed (with their updates).
- **How many show**: "Showing 12 plugins".
- **The list**: the plugins that run in this app (`apps` names it) and in this version of it
  (`minAppVersion`), not the app's own (their ids are never the store's). A card each:
  - its **name**, with **Installed** beside it once it is;
  - **By** its author;
  - its **downloads**, a download mark and the number set apart by thousands (`4,321`);
  - **Updated** and how long ago its newest release came out ("Updated 3 days ago"), when known:
    a few seconds, a minute, minutes to 45, an hour, hours to 22, a day, days to 26, a month,
    months to 11, a year, then years (each step's one below 90 seconds, 90 minutes, 36 hours,
    45 days and 548 days);
  - its **description** (at most 200 characters, three lines on a card);
  - an **Update** badge at its top right corner, in the accent colour, when a newer release is
    known.
- **Install from URL** at the foot (see [Install from URL](#9-install-from-url)).
- Above the list, a line while it reads, or why it couldn't.

The number of updates shows on the Plugins page's Browse plugins row once known, so updates are
found without opening each plugin.

## 6. A plugin's page

A card tapped opens its page, in the app (never the browser):

- its **name**, with **Installed**; its **downloads**; **Version** of its newest release, with the
  version installed when another ("Version 1.2.0 (installed: 1.0.0)"); **By** its author;
  **Repository**: `github.com/owner/name`, which opens in the system's browser; **Last update**
  and how long ago; its description; while Restricted mode keeps it from running, why;
- the buttons: **Install** (not installed), **Update** (a newer release), **Turn on** or **Turn
  off** and **Remove** (installed);
- **What it can do**: the same words the import screen shows (for a version 2 plugin, that it can
  do anything the app can do, and use the internet once you let it), while it's installed (and on
  the import screen before);
- its newest release's notes under **What's new**;
- a line across, then its **README**, drawn by the app's own small Markdown reader (in the shared
  crate): headings, paragraphs, lists, quotes, code and rules; emphasis, links and inline code shown
  as plain words (a link shows its words, not its address); pictures and HTML left out. A plugin
  without one says so.

## 7. Install

1. The app reads the plugin's newest release (fresh, not the copy kept) and takes its plugin file
   (see [A plugin's repository](#a-plugins-repository)). A release with none says "This release has
   no plugin file."
2. It downloads the file from GitHub. The file must be at most 32 MB, the size the release says,
   and, when GitHub gives the asset's SHA-256 (`digest`), that SHA-256.
3. It reads the file as every import is read (every entry checked, the manifest, the code checked
   against the interface, nothing run), and checks the manifest's id is the entry's: else "This
   file is a different plugin than the list says."
4. **The import screen shows**, as for a file: the name, version, publisher (not checked), what it
   can do, Restricted mode's note while it's on, and where it came from ("From
   github.com/jane/grid-tools"). Cancel keeps nothing.
5. Install keeps it as an import does. **It starts off.** Turn on, on its page or its card, starts
   it; while Restricted mode is on it can't be turned on, and its page says so.
6. The app notes where it came from (`state.json`: its repository, the file's address and SHA-256,
   its version), for updates.

## 8. Updates

- **Which plugins**: those installed from the store, and any installed plugin whose id is listed
  (not the app's own: those come with the app).
- **When**: as Browse opens (each plugin's release read again at most every 6 hours), and on
  Refresh and **Check for updates** (every release read again; it then says "No updates found." or
  how many). Never in the background.
- **What counts**: a release whose version (its tag, a leading `v` dropped) is newer than the
  installed version, by its numbers.
- **Shown**: the Update badge on the plugin's card in Browse, the Update button on its page, and
  the count on the Plugins page's Browse plugins row.
- **Installed by a tap**, never by themselves: Update goes through steps 1 to 4 of Install again,
  showing what it can do again (a new version may do more). The plugin keeps its settings, and
  stays on or off as it was.

## 9. Install from URL

At the foot of Browse: a field taking

- `owner/name`, or `https://github.com/owner/name` (anything after the name, a branch or a path,
  is passed over): that repository's newest release, as Install;
- the address of a plugin file (`https://…/x.craft-plugin`, a release asset or any host).

Then steps 2 to 6 of Install. A repository not on the list isn't checked against an entry (there
is none), so the import screen says it isn't from the plugin list: "From github.com/jane/x (not on
the plugin list)." A plugin installed from a repository gets updates from it; one from a file's
address doesn't.

## 10. Remove

Remove is the card's and the page's, as for any import: its folder and settings go. The store
forgets where it came from.

## 11. Safety

- **The same checks as an import.** A store download is a plugin file like any other: read and
  checked whole before anything in it is used, nothing run until it's turned on.
- **Version 2's trust is unchanged.** A plugin can do anything the app can do; what it reaches
  beyond the app and its folder (folders, the network) is the person's to grant on its card. The
  store adds no permission and takes none away; it shows what a plugin can do before it's
  installed and before every update.
- **Restricted mode** (on as the app is installed): Browse and Install work, but a plugin from the
  store is from outside the app, so it can't be turned on until Restricted mode is off, and the
  import screen and its page say so.
- **Safe mode** covers store plugins as any other: an app that ended with them running asks
  whether to start with them off.
- **Off by default.** A plugin installed from the store starts off.
- **Network only by permission.** A plugin's own requests are still made only once the person
  lets it, to the domains its manifest names. The store's requests are the store's alone, made
  only when the person asks (above), to GitHub and to an address they typed.
- **What's checked of a download**: https all the way; GitHub's hosts only, for the list's
  plugins; the size; the SHA-256 GitHub gives; the id against the list.
- **Not checked**: who the author is (the publisher stays "not checked"), and a release made after
  the listing was reviewed. A plugin found doing harm is taken off the list (and, later, on the
  removed list: see [Later](#14-later)).
- **Nothing runs from the list.** `plugins.json`, `stats.json`, releases and READMEs are read as
  data: every text checked as a manifest's is (plain, short), the README drawn as words only (no
  HTML, no pictures, no links followed by the app).

## 12. Shared and per app

| | Where |
|---|---|
| `plugins.json` and `stats.json` read, entries skipped with why | Shared: `craft-plugin-host`'s `registry` module |
| Filtered by app and version, searched, sorted; Installed and Update | Shared |
| A release read, its plugin file chosen, the download checked (https, hosts, size, SHA-256) | Shared |
| Install from URL read (`owner/name`, a GitHub address, a file's address) | Shared |
| The folder kept (the list, downloads, releases, READMEs, ETags, where each came from); offline | Shared |
| Update detection; how long ago, in words' steps; the order kept | Shared |
| The README's Markdown read into blocks | Shared |
| The file read and checked as an import, the import screen's words, installing | Per app: its own import (each app's core) |
| The words shown (translated) and the screens | Per app: each interface (Compose, Pocket, egui) |
| Core plugins: which they are, removed and restored | Per app: its core (`Plugins::removed_core`, `restore_core`), the same rule in each |
| Making a request | Per app: Android's `HttpURLConnection` (the plugins' own requests' platform), the desktop's `curl` (Windows 10 and later and macOS have it; the Linux packages recommend it), the iPad's `URLSession` (later) |
| Where the folder is | Per app |
| Which list: its repository | Per app: ProCraft's `bearcraft-studios/procraft-plugins` (`plugin_registry::REGISTRY_REPO` in its core), ToonCraft's `bearcraft-studios/tooncraft-plugins`, each given to the shared store (`registry::Sources::github`) |

The shared module is in `craft-plugins` (`craft-plugin-host/src/registry.rs`) and comes into each
app with its copy of the host (`tools/sync_craft_plugins.py`), as the rest of the host does.

## Going live

What the store needs from the list's owner before Browse shows anything (each app's list the
same way; ToonCraft's once its store is built):

1. **Create the public repository** `bearcraft-studios/procraft-plugins` (default branch `main`).
2. **Its first `plugins.json`**: `{"schema": 1, "plugins": []}` is enough; or with the first
   plugins in it. A README saying how to list a plugin (section 3) and a pull request template
   help authors.
3. **The stats Action** (`.github/workflows/stats.yml`), which writes `stats.json`:
   - runs daily (`schedule: cron: "17 3 * * *"`), on a push to `main` changing `plugins.json`, and
     by hand (`workflow_dispatch`), with `permissions: contents: write`;
   - for each entry, reads `GET /repos/{repo}/releases?per_page=100` (every page) with the
     workflow's `GITHUB_TOKEN`; sums `download_count` over every asset ending `.craft-plugin`,
     `.procraft-plugin` or `.tooncraft-plugin` of every release (drafts left out); `latest` and
     `updated` from the newest release that isn't a draft or a pre-release (its tag, a leading
     `v` dropped, and `published_at`);
   - a repository that can't be read keeps its last numbers, so one gone or rate-limited doesn't
     zero them;
   - writes `stats.json` (keys sorted, so a change is a small diff) with `updated`, and commits it
     only if it changed, as `github-actions[bot]`.
4. **The check Action** (`.github/workflows/check.yml`) on pull requests changing
   `plugins.json`: the file reads, every entry holds to the rules of section 2 (none skipped), no
   id or repository twice, every repository public with a release carrying a plugin file whose
   manifest id is the entry's and whose `apps` include the entry's. It can run the app's own
   checker on the file (`procraft-plugin-check`, planned with the SDK repository).

Both Actions run one script in the list's repository, `.github/scripts/registry.py` (Python's own
library only): `registry.py stats` and `registry.py check`, its rules for an entry the same as the
shared module's.

Each app gives the shared store its own list's repository (`registry::Sources::github`), which
reads `plugins.json` and `stats.json` from its `main` branch; ProCraft's is
`plugin_registry::REGISTRY_REPO` in its core. A different repository is a change there, in the app
alone.

## 14. Later

- **The removed list**: `removed.json` in the list (`[{ "id", "reason" }]`), for plugins taken off
  it; the app offers to remove one that's installed, and says why.
- **Older apps**: a plugin's `versions.json` (version to the oldest app it runs on), so an app too
  old for the newest release installs the newest it can run.
- **Automatic updates**, by a switch on the Plugins page, off as it comes.
- **The iPad**: the same screens in SwiftUI, its requests through `URLSession`.
