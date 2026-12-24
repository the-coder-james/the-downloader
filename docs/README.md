# The Downloader: documentation

| Document | What's in it |
|---|---|
| [01-research.md](01-research.md) | What a `blob:` video really is, how sites stream video, how to find the source, engine comparison, DRM and legal limits |
| [02-architecture.md](02-architecture.md) | Components, flows (link, click, blocking), security model, modules, commands and events, data on disk, platform matrix |
| [03-tools-and-stack.md](03-tools-and-stack.md) | Every library, tool and filter list, with versions and reasons; alternatives considered |
| [04-roadmap.md](04-roadmap.md) | Phases 0–6 with deliverables and exit criteria, risks, open questions |
| [05-protection.md](05-protection.md) | Ad, tracker, malware, pop-up and download protection: design, lists, limits, tests |
| [06-development.md](06-development.md) | Setup per OS, commands, UI preview mode, adding a command, tests, CI, releases and signing, manual test checklist |
| [adr/](adr/) | Architecture decision records 0001–0011 |

## Screens (prototype, sample data)

| Link | Browser |
|---|---|
| ![Link view with a probed video](images/link.png) | ![Browser panel with found media](images/browser.png) |
| **Clicked a video** | **Downloads** |
| ![Pick dialog listing sources](images/pick.png) | ![Download queue](images/downloads.png) |
