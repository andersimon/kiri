kiri

A Windows program for working with many AIs at once: Claude, Codex, Copilot, Gemini, OpenCode, Grok and
Antigravity, each in its own chat, side by side. It also has a code editor, a terminal and git changes.

HOW TO OPEN IT
1. Extract the folder from the zip and put it wherever you like. There is nothing to install.
2. Open kiri.exe.
3. The first time, Windows may say it does not know the program, because it has no paid code signature. If you
   downloaded it from kiri's page, click "More info" and then "Run anyway".
4. Choose a folder and an AI. If you have none yet, click "Connect an AI" and it is installed from there. To add more,
   "Connect another AI", in the list of models.

https://github.com/[TU_USUARIO_GITHUB]/kiri

WHAT YOU NEED
Windows 11 and your account with an AI. OpenCode works without one, and you can also use your own API keys or models
on your computer. Whatever each AI costs, you pay to its maker, not to kiri.

WHAT IT SAVES
Your chats and preferences, in %APPDATA%\kiri, on your computer. What you talk with Claude is kept by Claude Code
itself, in %USERPROFILE%\.claude\projects. If you enter a key, Windows stores it, encrypted, in its Credential
Manager. If you used Lup, kiri does not bring over its data by itself: the README on kiri's page says how.

HOW TO REMOVE IT
In kiri, remove your keys and the copies of your projects first. Then delete the folder and, if you don't want to
keep your chats, %APPDATA%\kiri too.

kiri is built on Lup, by imdaricky, under Apache-2.0. The license and the notice are in LICENSE and NOTICE, and the
licenses of what is inside it in THIRD-PARTY.txt.
