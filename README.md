# Saphira DustOff

**An intelligent, safe system cleaner for Ubuntu**, built in Rust with GTK 4 and libadwaita so it looks and behaves like a native GNOME app.

DustOff finds files that only take up space: stale caches, old logs, crash reports, leftovers of removed apps and packages, old Snap versions and downloaded installers. It shows how much space they use, lets you review every item, and cleans with live charts. Your personal files and your Trash are never touched.

**Organization:** Sphira Developers
**Coded by:** Junaid Ul Hassan · Tashfeen Raza · Ubaid Ur Rehman

<p align="center">
  <img src="docs/screenshots/results.png" alt="Scan results with a donut chart of reclaimable space by category and a reviewable list of found items" width="820">
</p>

---

## Install

```bash
sudo apt install ./dist/saphira-dustoff_1.0.2_amd64.deb
```

Open **Saphira DustOff** from the app grid, or run `saphira-dustoff`.

Requirements: Ubuntu 24.04 or newer (GTK ≥ 4.14, libadwaita ≥ 1.5). The package pulls in its dependencies automatically.

To uninstall: `sudo apt remove saphira-dustoff`

---

## Screenshots

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/overview.png" alt="Overview page with a disk usage ring, reclaimable space, all-time reclaimed space, last cleanup and Trash size">
      <p align="center"><b>Overview</b><br>Disk health, reclaimable space and the built-in safeguards at a glance</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/scanning.png" alt="Live scan with a radar sweep, running total and per-category status">
      <p align="center"><b>Live scan</b><br>A radar sweep, a running total and the status of each category</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/results-details.png" alt="Browser Cache category expanded to show Firefox and Google Chrome with recommended stars">
      <p align="center"><b>Review every item</b><br>Expand a category to see each item, its reason and its size</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/confirm.png" alt="Confirmation dialog asking to clean up 2.0 GB">
      <p align="center"><b>Confirm before cleaning</b><br>Nothing is removed until you confirm</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/cleaning.png" alt="Cleaning in progress with a progress ring, a live chart of space freed over time and per-category progress bars">
      <p align="center"><b>Cleaning</b><br>A progress ring, a live chart of space freed and progress for each category</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/summary.png" alt="Summary showing 2.0 GB freed, reclaimable space before and after, and disk usage before and after">
      <p align="center"><b>Before and after</b><br>Space freed, reclaimable space and disk usage before and after cleaning</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/insights.png" alt="Insights page with disk composition, reclaimable space by category and cleanup history">
      <p align="center"><b>Insights</b><br>Disk composition, reclaimable space by category and cleanup history</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/screenshots/dark-results.png" alt="Scan results in dark mode">
      <p align="center"><b>Dark mode</b><br>Follows the system style, with charts tuned for dark backgrounds</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screenshots/dark-preferences.png" alt="Preferences dialog with idle-age settings, selection options and the always-protected list">
      <p align="center"><b>Preferences</b><br>Idle-age thresholds, selection behavior and the list of always-protected locations</p>
    </td>
    <td width="50%" valign="top"></td>
  </tr>
</table>

---

## What it cleans

| Category | What is found | How DustOff decides |
|---|---|---|
| Package Cache | `.deb` installers in `/var/cache/apt/archives` | Always safe. Skipped while apt or dpkg is running |
| Application Cache | `~/.cache` and Snap app caches | Files unused for 14+ days. Whole folders of apps that are no longer installed |
| Browser Cache | Firefox, Chrome, Chromium, Brave, Edge, Vivaldi, Opera, GNOME Web | Not pre-selected while that browser is open |
| Thumbnails | Previews in `~/.cache/thumbnails` | Only previews of files that no longer exist (read from each PNG's source URI), plus failed previews |
| Developer Caches | pip, npm, Yarn, Go, Cargo, Composer, pnpm downloads | Pre-selected only if unused for 30+ days and the tool is not running |
| Temporary Files | Your own files in `/tmp` and `/var/tmp` | Only folders where nothing was used for 7+ days. Other users' files are never touched |
| Crash Reports | `/var/crash` and systemd core dumps | Always safe |
| Old Logs | Rotated archives (`.1`, `.gz`, dated) and archived journals | Active logs are never removed |
| Old Snap Revisions | Disabled revisions kept after updates | Removed with `snap remove --revision`, only if still disabled |
| Leftover Package Settings | Removed packages whose config files remain (`rc` state) | Pre-selected if the package was removed 30+ days ago |
| Unused Packages | What `apt autoremove` would remove | Never pre-selected. The running kernel is never removed |

### What is never touched

- Documents, Downloads, Pictures, Music, Videos, Desktop, Templates, Public
- App settings in `~/.config`, browser profiles, keyrings, SSH and GPG keys
- **Your Trash.** DustOff reports its size but never empties it
- System folders such as `/usr`, `/etc`, `/boot` and the package database
- Any file currently opened or memory-mapped by a running program
- Folders, sockets and devices. Only regular files are removed, never by following a symbolic link

---

## How it stays safe

1. **Scanning is read-only.** Nothing is removed until you press **Clean Up** and confirm.
2. **Allow-list zones.** A file can only be removed if it sits inside a known junk location and matches that location's rule, for example "rotated logs only" in `/var/log`.
3. **Protected locations.** Personal folders, settings, Trash and system directories are refused even if they somehow appear in a plan.
4. **Symbolic link protection.** The real location of every folder is resolved and must stay inside its zone, so a link cannot redirect a removal elsewhere.
5. **In-use detection.** Open and memory-mapped files of running processes are skipped, both when scanning and again right before removal.
6. **Verified twice.** Every path is re-checked immediately before it is deleted.
7. **Least privilege.** The app runs as you. System items go to a small helper started through `pkexec` after you authorize it. The helper validates everything again as root and only acts in system junk zones.
8. **Package safety.** Before removing packages, the helper simulates the removal and refuses if anything other than the selected unused packages would be affected.

---

## Using DustOff

- **Overview:** disk health ring, reclaimable space, all-time reclaimed space, last cleanup, Trash size.
- **Clean Up:** start a scan to watch the live radar and per-category progress. Then review the results:
  - a donut chart of reclaimable space by category (hover a segment for details)
  - expandable categories with tri-state checkboxes and a risk badge (Safe, Low risk, Review)
  - ★ marks recommended items and 🔒 marks items that need your password
  - **Smart Select**, **Select All** and **Select None**
- **Cleaning:** a progress ring, a live chart of space freed over time, and progress for each category. You can stop at any time.
- **Summary:** space freed, reclaimable space before and after, disk usage before and after, freed space by category, and a list of anything kept for safety with the reason.
- **Insights:** disk composition, reclaimable space by category, cleanup history, smart observations (crash-prone apps, open browsers, Trash size, orphaned app data) and the largest items.

### Keyboard shortcuts

| Action | Shortcut |
|---|---|
| Scan system | `Ctrl` + `R` or `F5` |
| Clean selected items | `Ctrl` + `Enter` |
| Preferences | `Ctrl` + `,` |
| Keyboard shortcuts | `Ctrl` + `?` or `F1` |
| Overview, Clean Up, Insights | `Alt` + `1`, `2`, `3` |
| Close window or quit | `Ctrl` + `W` or `Ctrl` + `Q` |

### Preferences

- Minimum idle age for cache files (default 14 days), temporary files (7) and log archives (7)
- Pre-select only recommended items (on by default)
- Include unused packages in scans (on by default, never pre-selected)

Settings are stored in `~/.config/saphira-dustoff/settings.json`. Cleanup history is stored in `~/.local/share/saphira-dustoff/history.json`.

### Command line

```bash
saphira-dustoff --scan      # report reclaimable space without removing anything
saphira-dustoff --version
```

---

## Design

- Follows the GNOME Human Interface Guidelines: libadwaita widgets, header bar view switcher, toasts, boxed lists and destructive-action confirmation dialogs.
- Human–computer interaction principles:
  - **Visibility of system status:** live progress, live charts and toasts.
  - **User control:** review, cancel, stop, and Select None.
  - **Error prevention:** safe defaults, confirmation dialogs, risk badges.
  - **Recognition rather than recall:** a plain-language reason on every item.
  - **Help recovering from errors:** each skipped item is listed with its reason.
- Smooth animations: crossfade page transitions, eased chart sweeps, count-up numbers and staggered reveals. All of them respect the system "Reduce Animation" setting.
- Charts use a color-blind-safe categorical palette, with separate light and dark variants, legends and hover tooltips. Each chart also has an accessible text description for screen readers.

---

## Build from source

```bash
sudo apt install cargo libgtk-4-dev libadwaita-1-dev dpkg-dev
cargo build --release
./build-deb.sh            # creates dist/saphira-dustoff_<version>_<arch>.deb
cargo test                # safety guard tests
```

Set `MAINTAINER="Name <email>"` before running `build-deb.sh` to stamp your own maintainer field.

---

## License

GPL-3.0-or-later © 2026 Sphira Developers
