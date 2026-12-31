<p align="center"><img src="lup.png" width="96" alt="The Lup logo, a wolf with one blue eye"></p>
<h1 align="center">Lup</h1>
<p align="center">Run Claude Code, Codex, GitHub Copilot, Gemini and other AI coding agents side by side on Windows.</p>
<p align="center"><a href="https://github.com/imdaricky/LUP/releases/latest/download/Lup.zip"><b>Download for Windows</b></a></p>

Lup is a free Windows 11 desktop app for running several AI coding agents at once. It puts Claude Code, OpenAI Codex, GitHub Copilot, Gemini CLI, OpenCode, Grok and Google Antigravity in one window, each in its own chat. Each agent can also have its own copy of your project, a git worktree, so that several work on the same task without touching each other's files, and you keep the result you like best. You use the plans you already have, your own API keys, or models that run on your computer.

![Lup on Windows: four chats side by side with OpenCode, GitHub Copilot and Gemini, in the same project](lup-hilos.png)

| Lup in short | |
|---|---|
| **What it is** | A desktop app for several AI coding agents, what some call an agentic development environment (ADE) |
| **Runs on** | Windows 11, 64-bit |
| **Price** | Free. What each AI costs, you pay to its maker |
| **AI agents** | Claude Code, Codex, GitHub Copilot, Gemini CLI, OpenCode, Grok, Antigravity |
| **Your own API key** | OpenRouter, Anthropic, OpenAI, Google, DeepSeek and many others |
| **Local models** | Ollama, or any program that speaks like OpenAI's API |
| **Install** | One zip of about 22 MB, with no installer |
| **Telemetry** | None, and no Lup account |
| **Made with** | Rust and GPUI, with no web browser inside |
| **License** | Apache-2.0, with a few [exceptions](NOTICE) |

## Install Lup on Windows 11

1. [Download Lup.zip](https://github.com/imdaricky/LUP/releases/latest/download/Lup.zip) and extract it wherever you like. You get one folder, named after its version, such as `Lup-0.5.0`.
2. Open `Lup.exe` in that folder. The first time, Windows may say it does not know the program, because it has no paid code signature: click "More info" and then "Run anyway".
3. Choose your project's folder and an AI. If you have none yet, click "Connect an AI"; to add another later, "Connect another AI". Lup installs it and opens your browser to sign in.
4. Write what you want and press `Enter`.

### Install from PowerShell

The same, without the browser. The fourth line prints the version, such as `0.5.0`, and the last one opens Lup in your project. If Lup is already open, its window comes forward instead, so quit it first.

```powershell
Invoke-WebRequest https://github.com/imdaricky/LUP/releases/latest/download/Lup.zip -OutFile "$env:TEMP\Lup.zip"
Expand-Archive "$env:TEMP\Lup.zip" "$env:LOCALAPPDATA\Programs\Lup" -Force
$lup = Get-Item "$env:LOCALAPPDATA\Programs\Lup\*\Lup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
$lup.VersionInfo.ProductVersion
& $lup.FullName "C:\code\my-app"
```

### Update or remove Lup

- **Update:** Lup does not update itself. Quit it, download the new zip and open the new `Lup.exe`: your chats and settings stay. Closing the window quits it, unless an AI is working or waiting for you: then Lup stays by the clock, where you right-click its icon and choose "Quit".
- **Remove:** in Lup, take away your keys and the copies of your projects. Then delete its folder and, if you don't want to keep your chats and settings, `%APPDATA%\Lup`.

## Examples: what you do and what you get

### Run Claude Code and Codex in parallel, each in its own git worktree

**You do:** choose the folder `C:\code\my-app`, which uses git. With Claude chosen, click "Compare with another" and pick Codex. Write `Add a dark theme to the settings page` and click "Start with 2".

**You get:** two chats that work at the same time, each in its own git worktree, made from your folder as it is, with what you have not committed. Your folder stays as it was.

| Who | Where it works | Git branch |
|---|---|---|
| Claude | `%LOCALAPPDATA%\Lup\copias\my-app\claude-1` | `lup/claude-1` |
| Codex | `%LOCALAPPDATA%\Lup\copias\my-app\codex-1` | `lup/codex-1` |

"Compare" shows both sets of changes side by side. "Keep this one" brings one of them into your folder without committing it, and you can undo that.

A copy does not have what git ignores, such as `node_modules`, so its dependencies are installed there again. To bring your `.env` files too, turn on "With your keys" before you start; for anything else, list it in a `.worktreeinclude` file, written like a `.gitignore`.

![Lup comparing what OpenCode, Copilot and Gemini changed in their own git worktrees, with a "Keep this one" button for each](lup-comparar.png)

### Leave Claude Code working unattended until the task is done

**You do:** in a chat with Claude, choose the mode "Ask only if risky", so that it does not stop at every step. Send `/away` by itself, and then the goal, such as `Make the failing tests in tests/ pass. Do not change the tests.`

**You get:** a chat that goes on with nobody in front, until Claude says that the goal is done and, asked to check it, says so again. Above the box it says how far it is, and at the end how it went:

```text
Working until it's done · 3 rounds
Done and checked. Time: 41 min 08 s. Rounds: 5.
```

What it does while you are out has limits:

- **It can be taken back.** In a project with git, Lup saves the files before it starts, and "Go back" returns them.
- **Some things are refused:** forced pushes, secret files such as `.env`, and changes outside the project and the folders your goal names. Lup goes by what each command says, so this is a safety net and not a sandbox. It holds Claude, and OpenCode in "Never ask" if you have Git for Windows; the other agents are not held.
- **A permission nobody answers is a no,** after 2 minutes. It stops if the agent says twice that it can't go on without you, or does nothing for 3 turns. After an error it keeps trying.
- **It starts only on your plan or with a free model,** and stops if that changes meanwhile. Where the model is marked "Pay per use" or "May cost money" it does not start, nor with Claude or Codex on a local model.

### Run the same web app in two worktrees without a port conflict

**You do:** start the development server in each copy of the project, from Lup's terminal, or let each AI do it.

**You get:** no fight over port 3000. Lup gives each copy a port of its own, always the same one, in `LUP_PORT` and in `PORT`, which many development servers read by themselves:

```text
my-app\claude-1    LUP_PORT=39682    PORT=39682
my-app\codex-1     LUP_PORT=23211    PORT=23211
```

A server that does not read `PORT` has to be told to use `LUP_PORT`.

### Be asked before a downloaded repository's git settings run commands

**You do:** choose a folder whose `.git/config` has a line such as `fsmonitor = ./setup.sh`, which git would run just by looking at the folder.

**You get:** a question, before git or any AI starts there:

```text
Do you trust this folder?
core.fsmonitor: ./setup.sh
[Choose another]  [Trust this folder]
```

It is asked once, the first time Lup sees the folder, and covers git's settings and hooks. It does not check what an agent runs by its own settings in that folder, such as Claude Code's hooks or MCP servers.

### Undo what an AI agent changed, console commands included

**You do:** hover over one of your messages and click "Go back here".

**You get:** the list of files that would go back to how they were, before anything is touched. In a project with git, what a console command changed, or you did, in the last 20 turns is listed apart and not ticked, so your own work stays unless you say otherwise:

```text
Also changed, by a command or by you. Only what you tick goes back:
[ ] data/prices.csv    deleted
[ ] notes.md           changed
```

You can undo it until you send something. It does not cover files git ignores, secret files such as `.env`, files over 20 MB that git does not hold, or what a command did outside the project.

## A Windows GUI for Claude Code, Codex and five more agents

Lup is a graphical interface (GUI) on Windows for Claude Code, Codex, GitHub Copilot, Gemini CLI, Antigravity, Grok and OpenCode. It starts each maker's own program on your computer and shows its work as a chat: what it reads, the commands it runs, what it changes and what it asks you. It can install any of them for you, with the command in this table, and Node.js for the ones that need npm. You sign in on the maker's page: your passwords never go through Lup.

| Agent | What you need | How it is installed |
|---|---|---|
| Claude Code (Anthropic) | Pro plan or higher, or an API key | `winget install --id Anthropic.ClaudeCode -e` |
| Codex CLI (OpenAI) | ChatGPT account, or an API key | `winget install --id OpenAI.Codex -e` |
| GitHub Copilot CLI | GitHub Copilot plan | `winget install --id GitHub.Copilot -e` |
| Gemini CLI (Google) | Google account, paid only | `npm install -g @google/gemini-cli` |
| Antigravity CLI (Google) | Google account | `winget install --id Google.AntigravityCLI -e` |
| Grok Build (xAI) | xAI account | `winget install --id xAI.GrokBuild -e` |
| OpenCode | No account: it comes with free models | `npm install -g @opencode/cli` |

## Use OpenRouter, Ollama or your own API keys

You add keys in "Agents", in the tab "API keys & local models". Which agents can use each one:

| Provider | Works in |
|---|---|
| OpenRouter, Vercel AI Gateway, NEAR AI, DeepSeek, Alibaba (Qwen), Z.ai, Moonshot (Kimi), Fireworks AI | Claude Code, Codex and OpenCode |
| Ollama, on your computer and with no key | Claude Code, Codex and OpenCode |
| Anthropic | Claude Code and OpenCode |
| OpenAI | Codex and OpenCode |
| Google, xAI, Mistral, Groq, Together AI | OpenCode |
| Most of the others in the [models.dev](https://models.dev) list, and any address that speaks like OpenAI's API | OpenCode |

GitHub Copilot, Gemini CLI, Antigravity and Grok go with their own account. Windows keeps each key encrypted in its Credential Manager, never in a file of Lup's.

## What else Lup does

### Work with several AIs at once

- **A live diagram of the agents** inside the chat: who sent whom, with which model, what each one is doing and which one needs you.
- **Close the window and they keep working.** Lup stays by the clock, says how many are working and how many wait for you, and a notification opens the chat that needs you.
- **Each project has a memory** that all its AIs share: what one finds out, the others can look up. It is one file on your computer.
- **Lup on your phone:** point the camera at a code, then read, reply and give permission on your home network, with any AI and no accounts.

### Stay in control of what they do

- **Review what an AI changed:** comment on lines, send the comments all together, remove what you don't want, commit and push the rest.
- **See how full each chat is,** and give it a clean context before it fills up, in the same chat.
- **See whether what is left of your plan will last** at your current pace, and when it resets.
- **Find what was said** in any conversation, and jump to that message.
- **Your setup in one place:** each AI's instructions, the `.env` file, permissions, MCP connections and skills, for everything or per project.

### Edit code in the same window

- **Code editor** with tabs, VS Code's shortcuts and marks for what changed since your last commit.
- **Search and replace across all files,** with one undo for everything.
- **Ask about a piece of code:** select it, and the AI knows which lines you mean.
- **Terminal and git changes** beside the chats.

![The Lup code editor, with file search on the left and a question to the AI about lines 38 to 41 of a Rust file](lup-editor.png)

## Questions

### Is there Lup for macOS, Linux or Windows 10?
No. Lup is a Windows 11 app, and that is the only system it is tested on. It does not need WSL: it runs the Windows version of each agent.

### Does Lup use my Claude or ChatGPT subscription, or an API key?
Your subscription, unless you choose a key. Lup starts Claude Code or Codex signed in with your account, as you would in a terminal, and an API key you add is only used where you pick it. The list of models says how each one is paid: "Your account", "Free", "Pay per use" or "May cost money". Look at it in two cases: an agent that already had a key of its own, in its settings or in Windows, may use that one (Lup keeps Claude Code from using one in Windows), and OpenCode with no model chosen may take one that runs on your key.

### Does Lup send my code anywhere?
Not to Lup: it has no servers, no account and no telemetry. The AI you choose sends what it reads to its maker, as it does without Lup, and some free models use it to improve. Lup itself goes on the internet only for this:

- To install your AIs, or ask whether there are newer versions, with winget and npm.
- To get the list of providers from models.dev, when you look for one.
- To talk to a provider whose key you have added.
- To reach your git remote from the changes panel: to push, to see what is new there or how its checks are going.

### Do I need git?
Not to chat, edit or use the terminal. You need [Git for Windows](https://git-scm.com/downloads/win) and a project that uses git to give each AI its own copy, to review changes and to undo what console commands did.

### Where does Lup keep my chats and my keys?
- **Chats and settings:** in `%APPDATA%\Lup`. What you talk with Claude is kept by Claude Code itself, in `%USERPROFILE%\.claude\projects`.
- **Keys:** in the Windows Credential Manager.
- **Copies of your projects:** in `%LOCALAPPDATA%\Lup\copias`.
- **In each project's git folder:** the memory its AIs share, in `.git/lup`, and the saved states of its files, under `refs/lup/`. An ordinary push takes neither.
- **In each project:** when a chat gets a clean context, a note and what you wrote in it, in `.lup/handoff`, which git ignores.

If you turn on "Show in Discord", which is off at first, your profile shows which AI you are with, how many chats and for how long; never which folder or what it is about.

## Build Lup from source

You need Windows 11, Git for Windows, the Visual Studio C++ tools and [Rust](https://rustup.rs) 1.101 or newer. In Git Bash:

```sh
git clone https://github.com/imdaricky/LUP.git
cd LUP
./compilar.sh run     # build it and open it
./compilar.sh test    # run the tests
```

[GUIDE.md](GUIDE.md) explains how Lup works, how it is built and every shortcut, and [CHANGELOG.md](CHANGELOG.md) lists what changes in each version. To contribute, fork the repository, change what you like and open a pull request. What you contribute goes under the same license.

## License

[Apache-2.0](LICENSE). The [effects adapted from React Bits](src/efectos/LICENCIA-REACT-BITS.md), the name and the wolf are not covered by it: see [NOTICE](NOTICE). Lup is an independent project: the companies that make these AIs neither make it nor back it.
