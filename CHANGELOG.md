# Changelog

What changed in each Wis release.

## 0.5.0

### Added

- **Containers**. A workspace's site data, proxy, privacy mode and Lockdown Mode now live in a container, which several workspaces can share. New workspaces join the Global container, the workspace menu can give one a container of its own, and Settings > Containers creates, edits and removes them. Tabs move live between workspaces that share a container, and backups carry containers.
- **Page translation (macOS 26.4 or later)**. Pages in a language you don't read can be translated on-device with Apple's Translation framework, from the address bar, Option+Cmd+T, the View menu or the palette. What's on screen is translated first, links and images stay in place, and the translation lasts until you navigate away, including on pages that keep updating. A language that isn't downloaded yet opens Apple's download sheet.
- **Canvas**.
  - Cards can fit their content, collapse to a square, and take new note shapes. Image cards and checklists are new, and code blocks scroll sideways.
  - Links, selections, images and whole pages can be sent to a canvas from any tab.
  - Cards can be copied, cut, pasted and duplicated (Option-drag duplicates too), and image cards paste across workspaces.
  - Zoom to fit or to the selection, find text on a canvas, snap to edges, centers and equal spacing, move between cards with the arrow keys, and build mind maps with Tab and Enter.
  - Deck cards show PDFs, PowerPoint (PPTX and PPT) and Word files. Present slides with their builds, effects and transitions, highlight and quote text into notes, and drag pages out as image cards.
  - Table cards open spreadsheets, with sorting, filtering, column stats and find.
  - The agent keeps a history per canvas, reads slides, highlights and tables, and writes slide notes.
  - Any canvas can be deleted from the switcher, and the canvas you opened last reopens.
- **Page dialogs (macOS)**. A page's alerts, confirms and prompts show as a card at the top of its tab, naming the site, and a page that keeps showing them can be stopped. A page with unsaved changes asks before you leave it, close its tab, or close its window.
- **Site sign-in**. Sites that ask for a username and password get a sign-in card. What you enter lasts until Wis quits and is never saved.
- **Focus mode**. Cmd+Shift+S (Ctrl+Shift+S on Windows and Linux) hides the tabs and sidebar, which come back when you point at their edge.
- **Launchpad**.
  - An optional dot-matrix cat, dog, fox, rabbit or duck wanders the launchpad.
  - Animated scenes: an aurora, landmark scenes that follow the local time and live weather, and a night sky with the real stars. Weather comes from Open-Meteo through the workspace's route, asking only for the landmark's location.
  - Your own scenes and text reels can be dropped in, and backups carry them.
- **Updates**. Wis downloads updates in the background and offers "Restart to update".
- **Save as**. Links, images, video and audio can be saved from the page menu.
- **Video pop-out** from the page menu, for the video you right-clicked.
- **Workspaces**. A redesigned workspace picker, and many more folder and workspace icons, emoji included.

### Changed

- Blocking lists now also run inside the web engine, and an Extra protection switch adds HaGeZi Light. Permissive mode and per-site switches now apply at the proxy too.
- Pages in Tor and SOCKS workspaces can no longer reach this machine. WebRTC is off there on macOS, and Windows keeps those pages behind the proxy.
- Tabs that are downloading no longer sleep. On macOS, tabs using the camera, microphone or screen, uploading, or streaming a reply stay awake too, and a download finishes even when its tab closes.
- Any zoom level can be the default.
- Generated passwords follow sites' limits on repeated characters, and addresses fill separate street and house number fields.
- Backups carry canvas images. Restores are checked and capped, and settings that weaken protection wait for your go-ahead.
- If a profile can't be read, Wis now refuses to launch instead of resetting it, and it keeps settings and backgrounds saved by a newer version.
- The open widget is marked with a sliding highlight, side tabs keep their new-tab buttons above the list, and empty folders are kept.
- The assistant colors code blocks, and Anthropic requests reuse the conversation so far, which makes tool rounds cheaper.
- Clean links cover same-tab clicks on Windows, and elements can go fullscreen there.

### Fixed

- A page whose title or messages contain malformed text no longer crashes Wis.
- A drag released off the tab strip no longer swallows the next click.
- Swipe scrolling works on sites where it was stuck.
- The tab hover card hides once the pointer leaves the tab.
- A popped-out video closes when its tab's window closes.
- Deleting a workspace moves its window to another workspace.
- A closed main window's workspace can be shown in other windows, and menus, prompts and toasts stay in their own window.
- Widget headers no longer linger after a workspace switch, and widget panels stay open when switching quickly.
- Sign-ins no longer drop once a container's last tab closes.
- The fullscreen placeholder is sized correctly and can exit fullscreen.
- Long names wrap in confirmation dialogs, and settings fields stay aligned as their hints change.
- On Linux, private workspace tabs share one cookie store, site autoplay policies apply, and menus use the GTK accent color.

### Platform notes

- On macOS, 0.4.1 never shows its update prompt, so download 0.5.0 from this release.
- The macOS build is now signed and notarized, so it opens like any other app. Windows and Linux builds are still not code-signed.
- Page translation needs macOS 26.4 or later and is not available on Windows or Linux.
- Page dialogs and the unsaved-changes warnings are macOS-only for now.
- Canvas decks and tables are macOS-only, and video pop-out is not available on Linux.
- Site sign-in, and the assistant on Linux with a server that needs no key, have only been tested on macOS.

## 0.4.1

### Fixed

- Wis opens on macOS 14 again. Version 0.4.0 quit at launch there, and likely on macOS 15 before 15.4 too, because it linked WebKit extension APIs those versions lack.

### Platform notes

- On macOS 14, 0.4.0 cannot open to update itself, so download 0.4.1 from this release.

## 0.4.0

### Added

- **Canvas**. Canvases are whiteboard tabs for notes, planning, and work. Cards are like sticky notes and they can be linked together, framed, grouped, and pointed at each other with arrows. Live HTML cards are also available for both static and dynamic visuals. The built-in agent can lay out cards, search the web, and read attached text, PDF and Word files. You can also dictate into a canvas to control what the agent does. On top of that, canvases have undo, backups and organization. All features run on macOS, while Windows has no HTML cards, dictation or document reading, and Linux has no agent, dictation or document reading. HTML cards require WebKitGTK 2.42 or newer on Linux.
- **Extensions (macOS)**. Install WebExtensions from a folder or straight from the Chrome Web Store, with automatic updates. You can pin extensions, set per-site running rules, turn them on per workspace (private workspaces included) and run them from the toolbar menu.
- **Assistant**.
  - A research mode and a model picker are built into the panel, the former requiring web access to be enabled.
  - Using opt-in tools, the assistant can conduct web searches, read your tabs, history and bookmarks, and manage tabs when prompted. Results vary depending on the model.
- **Privacy**.
  - The site panel lets you change blocking per site. On macOS, it also shows what was blocked on the page and lets you switch JavaScript off.
  - Tracking parameters are stripped from links as you follow them.
  - Trackers hidden behind CNAME records are now caught.
  - New switches for cookie notice and annoyance lists, plus uBlock Origin scriptlets.
  - WebKit fingerprinting protection is on in every mode except Permissive (macOS).
  - Lockdown Mode can be turned on per workspace (macOS 14 or later).
- **Vault**.
  - Wis saves and fills addresses and payment cards, even on dynamic forms. Cards' security codes are never stored.
  - Wis offers to update saved passwords when it detects changes.
  - You can recover a vault with a recovery key, or reset it.
  - On Linux, vaults can be sealed with a vault password.
- **Usage**. Wis tracks active time per site, shown in a docked panel and on a weekly page with trends.
- **Import**. Bookmarks and recent history can be imported from Chromium-family browsers, Firefox, Zen and LibreWolf.
- **Recently closed**.
  - Browsing history now houses a dedicated view that lists closed tabs.
  - Idle tabs can be archived into it automatically.
  - Cmd+Shift+T (Ctrl+Shift+T on Windows and Linux) now reopens Wis pages and canvases too.
- **Link routing**. Links opened from other apps can go to a chosen workspace by site.
- **Settings**. The settings page now features a search bar, sticky section titles, and a refreshed layout.
- **Accessibility**.
  - Every control is reachable with the keyboard.
  - F6 cycles focus between areas of the window.
  - Tabs, widgets and panes can be moved or resized from the keyboard, and tabs can be moved into and out of folders.
  - Screen readers hear toasts, downloads and confirmations.
  - Reduced motion is honored.

### Changed

- On macOS, the window chrome and overlays render at the display's full refresh rate.
- Secondary text has more contrast in both light and dark mode.
- Model and server fields in the assistant settings use themed suggestion lists.
- Local pages and loopback addresses no longer show the "not secure" mark.

### Fixed

- Tabs in a private workspace now share one cookie store, so signing in carries across them.
- New workspaces use the default privacy mode.
- Compiled content-blocking lists survive a relaunch.
- Extension content scripts no longer run twice after a list change.
- Arrow keys no longer type stray characters into empty fields on macOS.
- Renaming a folder from its menu works again.
- Keyboard focus moves into menus and panels when they open and returns when they close. This now includes the site panel.
- The find bar's match counter on macOS is correct.
- History search treats wildcard characters literally.
- Usage views refresh after clearing history.
- Favicon fallbacks and some hover colors are fixed.

### Platform notes

- Extensions are macOS-only for now.
- The assistant is not available on Linux yet due to the lack of a key store.
- Focus return after menus and panels close is built for Windows and Linux but has only been tested on macOS.
- Builds are not code-signed yet; the README explains how to open Wis the first time.
