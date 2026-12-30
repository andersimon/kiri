<p align="center"><img src="lup.png" width="96" alt="The Lup logo, a wolf with one blue eye"></p>
<h1 align="center">Lup</h1>
<p align="center">One place to work with many AIs at once.</p>
<p align="center"><a href="https://github.com/imdaricky/lup/releases/latest/download/Lup.zip"><b>Download for Windows</b></a></p>

Lup is a Windows 11 program for people who work with more than one AI on their projects. It runs Claude, Codex, GitHub Copilot, Gemini, OpenCode, Grok and Antigravity side by side in one window, each with your own account, or with your own key from OpenRouter, Anthropic, OpenAI and many others.

![Lup with several threads open side by side](lup-hilos.png)

## What you can do with it

### Work with several AIs at once
- **Every conversation is a thread.** Open several side by side, and send the same message to several AIs to compare them.
- **Each AI gets its own copy of the project.** They work at the same time, each on its own files. You compare what they did and keep the one you like best. Each copy has a port of its own, so two of them can run the same web app at once.
- **A live diagram of your agents,** inside the chat: who sent whom, with which model, what each one is doing right now and which one needs you.
- **Close the window and they keep working.** Lup stays by the clock and says how many are working and how many wait for you. A notification opens the chat that has finished or needs your permission.
- **Leave one working with `/away`:** it goes on until the goal is done and checked, with nobody in front. Your files are saved first, so you can go back.
- **Carry on from your phone,** with any AI and no accounts: point the camera at a code, then read, reply and give permission from the sofa, on your home network.

### Stay in control of what they do
- **Review what an AI changed:** comment on lines, send the comments all together, remove what you don't want and push the rest.
- **Go back** to any message of yours, with its files, or carry on from there in another thread. It also lists what console commands changed since then, and puts back what you tick.
- **Find what was said** in any conversation, and jump to that message.
- **See how full each chat is,** when it is worth starting fresh, and how much of each turn was read from the provider's cache.
- **See whether what is left of your plan will last** at your current pace, and when it resets.
- **A downloaded folder runs nothing on its own.** If its git settings would run commands, Lup shows them and asks before git or any AI starts there.
- **Your setup in one place:** each AI's instructions, the `.env` file, permissions, MCP connections and skills, for everything or per project.

### Edit code in the same window
- **Code editor:** several files in tabs, with VS Code's shortcuts. The margin shows what has changed since you last committed the file to git.
- **Search and replace across all files,** and if you change your mind, undo it all in one go.
- **Ask about a piece of code:** select it, and the AI knows which lines you mean. When it names a line, click it and the file opens there.
- **Terminal and git changes,** in the same window.
- **It is fast:** it is written in Rust and has no web browser inside.

![The editor, with file search results on one side and a question about some lines](lup-editor.png)

![What each AI changed in its own copy, shown side by side](lup-comparar.png)

## How to open it
1. Download the zip and extract the folder wherever you like. There is nothing to install.
2. Open `Lup.exe`. The first time, Windows may say it does not know the program, because it has no paid code signature: click "More info" and then "Run anyway".
3. Choose a folder and an AI. You can install the ones you don't have from inside Lup.

Did you use it when it was called Llop? Close it and open this one: your threads and preferences move over on their own.

You need Windows 11.

## What it saves
Your threads and preferences, on your computer. If you enter a key, Windows stores it, encrypted, not Lup. Only if you turn on "Show in Discord" in Settings, your profile shows that you are using Lup, with which AI, how many threads and for how long; never which folder or what it is about.

## The code, and how to contribute
Lup is written in Rust. You need Windows 11, [Rust](https://rustup.rs) and the Visual Studio C++ tools.

```sh
./compilar.sh run     # open it
./compilar.sh test    # run the tests
```

[GUIDE.md](GUIDE.md) explains how Lup works and how it is built, and [CHANGELOG.md](CHANGELOG.md) lists what changes in each version. To contribute, fork the repository, change what you like and open a pull request. What you contribute goes under the same license.

## License
[Apache-2.0](LICENSE). The [effects adapted from React Bits](src/efectos/LICENCIA-REACT-BITS.md), the name and the wolf are not covered by it: see [NOTICE](NOTICE).
