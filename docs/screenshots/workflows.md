# Projects and downloads in the terminal

These frames come from the release binary running in tmux on Linux. The [smoke test](../../tests/projects_smoke.py) uses a temporary home, fixture projects, small archives from a local HTTP server and mock editors. Download sizes and transfer rates reflect the test server. See the [development guide](../development.md#projects-and-downloads) to reproduce them.

## Projects

Avalon and three other projects need the same missing editor. Café Racer uses .NET.

![Projects and the selected project’s pin](projects.png)

| Register by file path | Choose discovery sources |
| --- | --- |
| [![Detected project](manual.png)](manual.png) | [![Project discovery settings](discovery.png)](discovery.png) |
| **Change the project engine** | **Review pins before removing an editor** |
| [![Engine selection](change-engine.png)](change-engine.png) | [![Removal affects Harbor and Tidal Gardens](remove.png)](remove.png) |

## Installation

| Review editor and templates | Request a launch after setup |
| --- | --- |
| [![Combined installation](install.png)](install.png) | [![Project requirements](setup.png)](setup.png) |
| **Shared project progress** | **Browse Settings during installation** |
| [![Progress on Projects](progress.png)](progress.png) | [![Progress above the footer](background.png)](background.png) |

![Active editor download and queued templates](downloads.png)

Borealis opens as soon as the editor is ready. Avalon waits for templates. [Activity shows the two cancelled launches](cancelled-launch.png) after Cirrus was forgotten and Delta’s pin changed.

The test server interrupts the next editor download. Retry resumes the verified range request. The quit dialog gives focus to continuing the download.

| Failed operation | Retry in progress |
| --- | --- |
| [![Failure detail](failed.png)](failed.png) | [![Retry](retry.png)](retry.png) |

![Quit with pending work](quit.png)

## Layouts

Compare [Split](split.png) and [Stacked](stacked.png) with Café Racer selected. The [command palette](palette.png) shows actions for the selected project. Preview [Split](settings.png) or [Stacked](stacked-settings.png) in Settings → Appearance.

## Terminal sizes

![Compact Projects view at 80 × 24](projects-80.png)

Compare [100 × 30](projects-100.png), [120 × 40](projects-120.png) and [160 × 48](projects-160.png). The [README](../../README.md) shows all eight themes.
