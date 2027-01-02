<p align="center"><img src="assets/brand/kiri-wordmark.svg" width="150" alt="kiri"></p>

kiri is a free Windows 11 desktop app that runs several AI coding agents side by side, each in its own chat and, if you want, in its own copy of your project.

[Download kiri.zip](https://github.com/andersimon/kiri/releases/latest/download/kiri.zip)

![kiri's start screen](docs/brand/screens/start.png)

![A chat with an AI in kiri](docs/brand/screens/chat.png)

## What it does

- **Seven agents in one window:** Claude Code, Codex, GitHub Copilot, Gemini CLI, OpenCode, Grok Build and Google Antigravity. kiri starts each maker's own program and shows its work as a chat.
- **Parallel work without collisions:** in a git project each agent can have its own git worktree, with its own port in `KIRI_PORT` and `PORT`. "Compare" shows the changes side by side and "Keep this one" brings one of them into your folder, uncommitted.
- **Your own plans, keys or models:** subscriptions, API keys (OpenRouter, Anthropic, OpenAI and others) or local models through Ollama or any OpenAI-compatible address.
- **Unattended work:** send `/away`, then the goal. It starts only on a subscription or a free model.
- **Review and undo:** comment on lines, discard, commit and push; "Go back here" returns files to how they were before a message.
- **A memory per project,** shared by its agents.
- **An editor, a terminal and git changes** in the same window.
- **Your phone** on the same home network, to read, reply and give permission.
- **Three themes:** Atlantic Night (a deep navy, the one kiri opens with), Tetsu (dark) and Washi (light).

Each of these, with its limits, is in [GUIDE.md](GUIDE.md).

## Install

You need **Windows 11, 64-bit** only (WSL is not currently supported natively; agents run directly on Windows as your user — kiri is **not a sandbox**). There is no installer and no administrator rights are needed.

1. Download the latest release from [GitHub Releases](https://github.com/andersimon/kiri/releases/latest) ([`kiri.zip`](https://github.com/andersimon/kiri/releases/latest/download/kiri.zip)) and extract it wherever you like. You get one folder named after its version, such as `kiri-0.6.0`.
2. Open `kiri.exe` in that folder. Because it is currently unsigned (no paid code-signing certificate), Windows SmartScreen may show a warning: click "More info" and then "Run anyway".

Or from PowerShell. The fourth line prints the version and the last one opens kiri in your project; if kiri is already open, its window comes forward instead, so quit it first.

```powershell
Invoke-WebRequest "https://github.com/andersimon/kiri/releases/latest/download/kiri.zip" -OutFile "$env:TEMP\kiri.zip"
Expand-Archive "$env:TEMP\kiri.zip" "$env:LOCALAPPDATA\Programs\kiri" -Force
$kiri = Get-Item "$env:LOCALAPPDATA\Programs\kiri\*\kiri.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
$kiri.VersionInfo.ProductVersion
& $kiri.FullName "C:\code\my-app"
```

### Updates

From 0.6.0 kiri updates itself. When there is a new version, a card in the bottom right says so: "Update" downloads it, and then "Restart now" or "When I close kiri". It comes back with your chats, table and drafts. It never restarts while an AI works or waits for you, a terminal runs something or a file is unsaved. In Settings, "Updates", you can have it do all this by itself, or never look.

kiri installs only what its maker has signed, and only a higher version. If the new one does not open, the one before comes back; it is also kept beside it as `kiri-previous.exe`. The folder keeps the name it had. A copy in a folder it cannot write to, or a build with the video studio, is never changed: it offers the download page.

With 0.5.0, which does not do this, quit it, get the new zip and open the new `kiri.exe`, once. Your chats and settings stay. To remove it, first take away your keys and project copies from inside kiri, then delete its folder and, if you do not want to keep your chats, `%APPDATA%\kiri`.

## First use

1. Choose your project's folder.
2. Choose an AI. If you have none, click "Connect an AI": kiri installs it (with winget or npm) and your browser opens to sign in on the maker's page. OpenCode works without an account.
3. Write what you want and press `Enter`.

`Ctrl K` finds anything and does anything.

## Build from source

You need Windows 11, Git for Windows, the Visual Studio C++ tools and [Rust](https://rustup.rs) 1.101 or newer. In Git Bash:

```sh
git clone "https://github.com/andersimon/kiri.git"
cd kiri
./compilar.sh run     # build it and open it
./compilar.sh test    # run the tests
./poner-al-dia.sh     # the release build, as kiri.exe
```

The video studio exists only in builds made with `--features studio` (`./poner-al-dia.sh --features studio` leaves `kiri-studio.exe`); the download does not have it.

To contribute, open a pull request. What you contribute goes under the same license.

## Where your data lives

| What | Where |
|---|---|
| Chats and settings | `%APPDATA%\kiri` |
| Claude's conversations | `%USERPROFILE%\.claude\projects`, kept by Claude Code |
| API keys | Windows Credential Manager, under `kiri/...` |
| Project copies | `%LOCALAPPDATA%\kiri\copias`, on branches `kiri/...` |
| A downloaded update | `%LOCALAPPDATA%\kiri\updates`, until it is installed |
| Project memory and saved file states | the project's git folder (`.git/kiri`, `refs/kiri/`); an ordinary push takes neither |
| Notes kept in a project | `.kiri/` |

## Coming from Lup

kiri reads what a project already has from Lup (`.lup/studio` in studio builds, the memory in `.git/lup`) and the API keys Lup saved, and changes none of them.

It does not bring Lup's data folder (your chats and settings) over by itself. To copy it, quit both programs and run this in PowerShell before you first open kiri:

```powershell
$k="$env:APPDATA\kiri"; if (Get-Process Lup,kiri,kiri-studio -EA 0) { 'Close Lup and kiri first' } elseif ((Test-Path "$k\memoria.json") -and (Get-Content "$k\memoria.json" -Raw -Encoding UTF8 | ConvertFrom-Json).hilos) { 'kiri already has chats of its own: nothing copied' } else { robocopy "$env:APPDATA\Lup" "$k" /E /XJ /R:1 /W:1 /XF abierto at-work.json after-restart*.json /XD "$env:APPDATA\Lup\studio" }
```

## Privacy

kiri has no servers, no account and no telemetry. The AI you choose sends what it reads to its maker, as it does without kiri, and some free models use it to improve theirs. kiri itself goes on the internet only:

- to ask GitHub, once a day, whether there is a new version of kiri, and to download it when you say so (or by itself, if you chose that). The request says which version is asking and nothing else; as with any site, GitHub sees the address it comes from. To turn it off: Settings, "Updates", "Never look";
- to install your AIs and look for newer versions of them, with winget and npm;
- to get the list of providers from models.dev, when you look for one;
- to talk to a provider whose key you added;
- to reach your git remote from the changes panel.

Passwords never go through kiri. Keys are never written to a file of its own.

## License

[Apache-2.0](LICENSE), with the exceptions in [NOTICE](NOTICE): the name "kiri" and its mark are not licensed, the companies' logos are their trademarks, and fonts and other pieces keep their own licenses ([THIRD-PARTY.md](THIRD-PARTY.md)). kiri is independent: the companies that make these AIs neither make it nor back it.

## Credits

kiri is built on [Lup](https://github.com/imdaricky/LUP) by [@imdaricky](https://github.com/imdaricky), released under Apache-2.0. Thank you for the work it starts from. kiri is a derivative maintained by Ander Simón; it is not affiliated with or endorsed by Lup's author.
