LUP

A Windows program for working with many AIs at once: Claude, Codex, Copilot, Gemini, OpenCode, Grok and
Antigravity, each in its own thread, side by side. It also has a code editor, a terminal and git changes.

HOW TO OPEN IT
1. Extract the folder from the zip and put it wherever you like. There is nothing to install.
2. Open Lup.exe.
3. The first time, Windows may say it does not know the program, because it has no paid code signature. If you
   downloaded it from Lup's page, click "More info" and then "Run anyway".
4. Choose a folder and an AI. If you have none yet, click "Connect an AI" and it is installed from there. To add more,
   "Connect another AI", in the list of models.

WHAT YOU NEED
Windows 11 and your account with an AI. OpenCode works without one, and you can also use your own API keys or models
on your computer. Whatever each AI costs, you pay to its maker, not to Lup.

WHAT IT SAVES
Your threads and preferences, in %APPDATA%\Lup, on your computer. If you used it when it was called Llop, the first
time it brings them over from %APPDATA%\Llop and deletes nothing. What you talk with Claude is kept by Claude Code
itself, in %USERPROFILE%\.claude\projects. If you enter a key, Windows stores it, encrypted, in its Credential
Manager, not Lup. Discord shows nothing unless you turn on "Show in Discord" in Settings: then your profile says that
you are using Lup, with which AI, how many threads and for how long; never which folder or what it is about.

HOW TO REMOVE IT
If you have used copies of the project, remove them from Lup first. Then delete the folder and, if you don't want to
keep your threads, %APPDATA%\Lup too. Remove your keys first, from Lup.

The licenses of what is inside it are in THIRD-PARTY.txt.
