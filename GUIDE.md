# Lup

A place of its own for working with many AIs at once, instead of VS Code. It is a Windows program made in Rust.

**To open it:** the wolf icon on the desktop, or `Lup.exe` in this folder.

## What it does
- **Threads.** Each conversation with an AI is a thread. You can have several open side by side, and send the same message to several AIs at once.
- **"What are you making?" (preview).** Under the box where you start a thread you can pick a kind of work (App, Website, Graphics, Video, Research or Fix) and see its steps as a diagram: who would do each one, with which model, and where it would stop for you. You can change the model of each step, and it is remembered per project. For now it is only shown: it does not run yet, and the model above does everything.
- **Each AI in its own copy of the project.** If you start with several in a folder that uses git, each one works in a copy of its own, made from how your folder is at that moment: it changes its files, not yours or another's. "Compare", at the top of its chat, shows them together, and "Keep this one" brings its changes into your folder without committing them to git. You can undo it and swap it for another, and whatever was done in your folder afterwards stays. If something clashes with what you did in the meantime, it touches nothing and tells you which files they are. If a file cannot be read, because another program has it, it tells you which one and carries on with the rest. The copies stay until you remove them, and before that it tells you what will be lost. You can also ask for a copy with a single AI, and with several you can turn it off: it is the switch under the box.
  - **With what it takes to run.** Git does not track the project's keys (`.env`), so the copy comes without them. Under that switch there is another, "With your keys", which is remembered for each project and starts off. And if the project has a `.worktreeinclude` list, written like a `.gitignore`, what it lists goes too. What the AI changes in those files stays in its copy.
- **The wolf takes you to the start.** Click it, top left, and the screen for starting a thread comes up over whatever you have. Everything underneath stays the same, including what is running: `Esc` takes you back.
- **It tells you.** If an AI needs permission or finishes, its thread's drawing changes, a blue button appears at the top and, if you are in another program, Windows notifies you. `Ctrl J` takes you to the one that is waiting.
- **It shows the agents Claude launches.** Above the box there is a row for each one: its task, what it is doing right now, with which model and how long it has been going. Click it to open everything it has done, and the little square stops that one and not the others. Commands left running in the background show up the same way. When there are many, the finished ones collapse into one line. If one asks for permission, its row turns blue and the request says which one it is from. The chat does not say it has finished while any of them is still working.
- **A live diagram of who sends whom.** It is in the chat itself: at the top, "Chat" and "Diagram". At the very top, the AI that hands out the work, with its logo, its model and how much it thinks; from it an arrow goes to each agent, grouped by what they do: research, plan, code, test, review. A light runs along the arrow of the one that is working, and the arrow of the one asking you for permission turns blue. Click one to see what it has done, and meanwhile you can keep typing below. With only a few, they appear in one column, without categories.
- **Each step can be read at a glance.** Changes show in color, with what was removed and what was added; commands, with what they answered and whether they failed; web searches, with their pages; and images, shown. Long things are folded and open when clicked, and several reads in a row go on one line.
- **The next message, suggested.** After an answer, Claude may write in grey, in the empty box, what you might say next. `Tab` puts it in the box to change or send; it is never sent on its own, typing hides it and `Esc` takes it away. It does not always come. It uses a little of your plan, so it is on when the chat goes with your Claude plan and off when you pay per use; turn it on or off for good in "Writing help and titles". Claude only, for now.
- **Tidy up.** With a few words written, a button with the wolf says "Tidy up". Press it, or `Ctrl E`, and what you typed is rewritten right there in the box, clearer, by Haiku unless you chose another model. Nothing is sent. Underneath, "Back to mine" returns your words (so does `Ctrl Z`), and if another model would do the job there is a button to use it: the model never changes on its own. If you type while it works, yours stays; if a file or a link got lost on the way, it shows you first. `Esc` cancels.
- **Writing help and titles.** In Settings or with `Ctrl K`: what the wolf does for you, with which model, and what it spends. What is said to the model for each thing can be read and changed, and anything that looks like a key is hidden before it is sent.
  - **Clear titles:** gives each chat a name you can understand, made from what was said: for Claude's chats or for all of them, including the ones you already had. A name you set yourself is not touched. Off until you turn it on.
  - **Catching up:** if you come back to a chat that has done a lot, or that you left hours ago, a button appears. Click it and it tells you what you asked for, what is done, what is left and what you have to do.
  - **List of steps:** Claude keeps its own, and it shows as "3 of 7". Off until you turn it on.

  Titles and catching up are offered once, when they would be useful; if you say no, they do not come back.
- **It says how full each chat is.** Next to the model there is an arc with its percentage: what the AI reads again with every message. From 40 % it turns blue and says it is worth starting fresh. Click it to see the count, start fresh right there or ask it to summarize and carry on, and choose when it starts warning you. Where it started fresh, a line remains. It only appears with the AIs that report it.
- **Going back.** When you hover over a message of yours, "Go back here" shows which files would return to how they were and what cannot be undone, and touches nothing until you choose. It works with any AI. What you changed yourself is not overwritten without telling you, and it can be undone until you send something. "Carry on from here in another thread" tries another path alongside, without touching the first one. What was said before a summary or a fresh start can always be read, dimmer, because the AI no longer remembers it.
- **Lup on your phone.** In Settings or with `Ctrl K`. Turn it on, a code appears, point the camera at it and follow your chats in the phone's browser, with any AI and no accounts. You can read, write, stop, start a thread and give permission by pressing and holding; delicate things and anything that touches a `.env` are still decided on the computer. It starts turned off every time Lup opens, only answers on your home network, each phone has its own key and one tap at the top turns it off. The first time, Windows asks whether it may use the network: private networks only.
  - **From away from home, with Claude.** In its chats, the phone button, next to send, turns on what Claude calls "Remote Control": a code appears, point the camera at it and follow the same chat from the Claude app, with your account. What you write there shows up here. The work is done on this computer, which does not go to sleep while you follow it; closing Lup turns it off.
- **Your setup.** In Settings or with `Ctrl K`: what your AIs read before they start, in one window, for everything or for one project only.
  - **Instructions:** the `CLAUDE.md`, the `AGENTS.md` or whichever each one uses, to open it, create it or have them all read the same. Before writing to several files it shows you how they will look.
  - **Variables:** those in the `.env`, hidden. It warns you if git is tracking it, and fixes that.
  - **Permissions** you have already given Claude, as sentences, so you can remove the ones you don't want.
  - **Connections (MCP)** of each AI: add, turn off, remove and see which one is failing.
  - **What they know how to do:** skills, commands, agents, hooks and scripts. If you are missing one, you describe it in one sentence and it leaves the request ready for the AI you choose; it is not sent on its own.
- **Write to it while it works.** With `Enter` the message goes out right away: Claude and Codex read it without stopping, when they finish the step they are on, and it enters the conversation right there. With `Ctrl Enter` they drop what they are doing and answer now; with nothing typed, it does that to the message that is waiting only where its line says "Ctrl Enter interrupts". With Claude, as long as it has not read it, you can take it back with the cross. The others only read when they finish, and Lup says so; with them `Ctrl Enter` stops them and they answer. A command, such as `/compact`, always waits for the end. To stop it, click the square.
- **`Esc` takes two.** One press by accident never stops the AI nor says no to it: it asks you to press again, within three seconds. In the same way, if something was already written when the AI's questions came out, `Enter` asks for a second press before answering with it.
- **Permissions with what is going to change in front of you.** `Ctrl Enter` allows, `Esc` pressed twice says no. Those Claude marks as delicate, such as touching your programs' settings, require holding the button down, so they don't slip through with a keystroke.
- **Review what it has changed.** When it finishes, the chat says how many files it touched and takes you to see them: only those of its last turn, or all of them. On one line, or several, you leave a comment, and they are sent to it all together. A piece can be removed or staged on its own, and removing it can be undone. From there you can also commit to git and push the branch to GitHub: it first says where it is going, and never overwrites what is there. Comments you have not sent, and a commit message you have not used, are still there when you close the panel or Lup.
- **"Never ask" means just that.** Whether you choose it at the start or in the middle of a chat, no more permission requests appear, and the one on screen is answered on its own. It only stops if a command is going to wipe a disk or your whole user folder, or if the AI gives you a choice between several things.
- **With `/` and `@` a list appears where you are typing.** `/`, at the beginning, brings up everything: the AI, the model and how free a hand you give it, another thread, a terminal or the changes, and after that the project's commands, that AI's and yours. The name works too: `/opus` changes the model, `/plan` the mode and `/codex` carries on with Codex in another thread. `@`, anywhere, names an agent, a folder or a file; when starting a thread, also which AI. Move with the arrows or the mouse, choose with `Enter` or `Tab` and close it with `Esc`.
- **Agents and skills are not the same.** An agent, named with `@`, does the job on its own, apart from the chat, and brings back the result. A skill or a command, typed with `/`, is a list of steps that the AI of this chat follows here, in front of you. Some exist as both, with similar names.
- **Text size.** `Ctrl K` and "bigger", or Settings, opens a slider from 12 to 20, seen as you drag it. `Ctrl +` and `Ctrl -` go one at a time, and `Ctrl 0` is back to normal.
- **Find what was said.** `Ctrl K` also searches inside conversations, the ones here and the ones you had with Claude in your folders. Type two letters or more: below the threads and files comes each message that says it, who it is from and when. Accents don't matter, and with several words they all have to be in the same message. Choosing one opens the conversation right there, with the message lit up for a moment.
- **Everything can be copied.** Drag the mouse over any text, also from one message to another, and `Ctrl C`; right-click copies a message or the whole conversation. In a terminal, if the program takes over the mouse, drag while holding `Shift`.
- **Search and replace across all files.** With `Ctrl Shift F`, in the left bar, and when you come back the results are still there. It does not look at what git does not track. Before changing anything it says how many matches there are and in which files, each with what is removed and what is put in, and you can take out the ones you don't want. It does not touch anything you have open and unsaved, or anything that has changed since you searched, and it tells you which ones. "Undo" leaves each file as it was, if nobody has touched it since.
- **The editor uses VS Code's keys,** and next to each line number you see what has changed since the last git commit: a blue bar on new lines, dots on changed ones and a notch where something is missing.
- **Ask about a piece of code.** Select it and press `Ctrl Shift L`, or right-click: it is named in the box of that folder's last chat, with its lines, and you write the rest. And the other way round: if an AI names `tema.rs:42`, clicking it opens the file at that line.
- **Files, search, editor, terminal and git changes,** in the same window.
- **Files are created, renamed and deleted from their list,** with right-click or with the two buttons at the top. The name is typed in place, and `web/styles/base.css` works: it creates the missing folders. If it cannot be done, it says so while you type. Deleting always goes to the Windows Recycle Bin, and it asks first; where there is no Recycle Bin, it does not delete. What git does not track, such as `.env` or `node_modules`, appears dimmed and at the end.
- **Several files in the same panel, with tabs.** One click opens the file as a preview, with its name in italics, and the next one takes its place. With a double click, or as soon as you type in it, it stays. `Ctrl` and click opens it alongside.
- **It remembers everything:** when you open it, the same threads are in the same place, the conversations are where they were and what you had typed and not sent is still in its box. The ones you already had with Claude in VS Code appear too: to carry one on here, close it there first, since two programs at once would overwrite each other.
- **It shows in Discord,** if you have it open: which AI you are with, how many threads are running, since when and a button to install Lup, which only others see. Never which folder or what it is about. You can turn it off in Settings, "Show in Discord".

## With which AI
Claude, Codex, Copilot, OpenCode, Grok, Gemini and Antigravity. All of them talk in Lup's chats: none opens in a terminal.

**Connecting them.** In "Your AIs", from Settings or `Ctrl K`, each one is there with a single button: it installs, your browser opens so you can sign in with your account and it is ready, and a drawn path shows where it has got to. If a chat needs you to sign in, the same thing appears there, and what you had typed is sent on its own when you finish. Your passwords do not go through Lup.

**With your own key.** In "Keys and providers", from Settings or `Ctrl K`, you enter the one for OpenRouter, Anthropic, OpenAI or any other, including one you have on your computer, and its models appear when choosing. Windows stores it, encrypted, in its Credential Manager: there is none in Lup's files, and only its last four characters are shown. The normal way is always your subscription. A key is pay per use, so it is only used if you choose it, and while it is in use the chat says "Pay per use". If you give it to Claude or Codex, the next thread goes back to your account.

**With which model and how much it thinks.** When you start, you choose the model, not the program. The button says which one you are going with, "Opus 5.6", and clicking it brings up a single list with those of all your AIs, grouped by who makes them: each says which way it goes and whether it is from your account, free or pay per use. The ones that run on your computer are listed apart. You can search by model, brand or program. "Compare with another" adds one more, and each works in its own thread; for now, one per program. In a thread it is the button at the bottom, "Claude, Opus 5.6", and from there you can also carry on with another AI in another thread alongside. What you choose at the start is remembered for next time. If it is pay per use, the button says so. What you change in a thread is only for that thread. Under the models is the slider, from Low to Max: drag it, click it or move it with the arrows, and the more it thinks, the more strands it has.

Which models appear is up to each AI. If one has just come out and it is not there, its program almost always needs updating: Lup checks whether there is a new version and offers it in that same list. In Antigravity, Google decides.

**What you have used.** Bottom left, for each AI, the tightest limit of your plan, how long until it resets and whether it will last at this pace: "Enough", "Just enough" or "Not enough". Click it to see all the limits, with the day and time they go back to zero and where you would end up; if it won't last, what time it runs out. It is a calculation from what you have used since the last reset, so at the start of each period it waits a little before saying. Only with the AIs that report it.

## Keys
| Key | What it does |
|---|---|
| `Ctrl K` | Search for a thread, a file or something that was said, or do something |
| `Ctrl P` | Search for a file; with `tema.rs:42` it opens at that line |
| `Ctrl Shift F` | Search in all files |
| `Enter`, `Ctrl Enter` | In a chat, send; and, if it is working, have it drop that and answer now |
| `Tab` | In an empty box, take the suggested message |
| `Ctrl E` | Tidy up what you have typed |
| `Ctrl N` | New thread |
| `Alt Home` | Back to the start, like clicking the wolf |
| `Alt 1` to `Alt 9` | When starting, add or remove each AI |
| `Ctrl J` | Go to the one waiting for you |
| `Ctrl Shift T` | New terminal |
| `Ctrl Shift G` | See the changes; with the message written, `Ctrl Enter` commits them |
| `Ctrl 1` to `Ctrl 9`, `Ctrl Tab` | Go to another panel |
| `Ctrl Alt` and arrow | Move the panel |
| `Ctrl PgDn`, `Ctrl PgUp` | Go to another tab in the panel |
| `Ctrl W` | Close the tab or, if there are no more, the panel (the thread stays in the list) |
| `F2`, `Del` | In the file list, rename and delete. The arrows move through it and `Enter` opens |
| `Ctrl B` | Show or hide the list |
| `Ctrl +`, `Ctrl -`, `Ctrl 0` | Text size, and back to normal |

Inside a terminal, the `Ctrl` keys belong to the terminal alone: add Shift.

And in a file:

| Key | What it does |
|---|---|
| `Ctrl S` | Save |
| `Ctrl F`, `Ctrl H` | Find in the file, and replace |
| `Ctrl G` | Go to a line |
| `Ctrl Ç` or `Ctrl Shift 7` | Comment, or uncomment |
| `Alt` and arrow | Move the line up or down; with Shift, duplicate it |
| `Ctrl L`, `Ctrl Shift K` | Select the line, and delete it |
| `Ctrl D` | Also select the next match |
| `Ctrl Alt` and up or down arrow | Another cursor |
| `Ctrl Shift L` | Ask about the selection |

## Where it keeps things
In `%APPDATA%\Lup`: the list of threads, where each one was, what you have typed and not sent, your preferences and the commands each AI has in each folder. Claude's conversations are still kept by Claude where they always are: to search them quickly, Lup only notes in `lo-dicho.json` where in the file each message is, not what it says. Anyone who used it when it was called Llop finds everything the same: the first time it opens, it copies what was in `%APPDATA%\Llop` and deletes nothing.

The copies of the project go in `%LOCALAPPDATA%\Lup\copias`, each on its own git branch, `lup/…` (the older ones, `llop/…`, stay where they were), and the list of them, in `copias.json`, with the rest. They do not carry what git does not track, such as `node_modules`; the keys, only if you ask. What was in your folder before you kept one is saved in the project's `.git/lup` until you remove it. If Lup closed halfway through bringing something over, what was set aside then is never removed on its own.

## The brand
- **The name.** "Lup" is wolf in Romanian. Until December 27, 2026 it was called Llop, and the threads, preferences and copies from then still work.
- **The wolf.** Shown in profile, with a half-lidded eye and half a smile: it was chosen among those that came out of an image generator, and is redrawn with clean curves. It peeks out from behind the typing box, chin resting on it, and blinks. It has two faces: calm, and attentive, with the eye open and the eyebrow raised, when you type to it or are about to click it; if nothing happens for a while, it falls asleep and only its ear shows. For small sizes there is a simpler drawing.
- **Light runs along the strand.** It is the only idea of movement. When you open it, what you are about to ask comes in from the left and fans out on the other side, with a blue strand for each chosen AI. In each chat, the strand passes over the typing box and never stops; everything else is still. If animations are turned off in Windows, everything appears already in place.
- **Black, white and one blue,** `#2B66FF`. Blue only points: what is waiting for you, the cursor and what has been added. A solid blue button means "your turn". Red, only if something has failed.
- **Fonts:** Wix Madefor Text and Cascadia Mono, both free.
- **The strand** next to each thread says how it is going: it ripples if it is working, ties a knot if it is waiting for you and breaks if something fails.
- **The big strand in each chat** says the same, and no two are alike: it comes from the thread's number. The blue one is the AI's voice: at half light when calm, lit when working. Each letter you type gives it a pluck, what you send runs off along it and what the AI answers arrives as lights. In a very low panel it is thinner and has no wolf.
- The drawings and the icon come from `recursos/marca/dibuja.mjs`; the two earlier wolves, the front-facing one and the one that came out of the black, are in `recursos/marca/aparcado/`. The colors are only in `src/tema.rs`.
- **The effects** (`src/efectos/`) come from studying React Bits, a collection for web pages: the strand that comes in and fans out, the letters that light up, the light that follows the mouse along the edge and the button that fills while you hold it. They are remade in Rust. Their license allows using them inside a program, also to make money, but not selling or distributing them on their own.

## To change it
- `./compilar.sh test` runs the tests and `./poner-al-dia.sh` builds the final program and leaves it in `Lup.exe`. It can be done with Lup open: the change shows when you open it again. `accesos.ps1` puts the wolf on the desktop and in the Start menu.
- **To see it working without touching your own things:** `./compilar.sh build --features manejo` and `node pruebas/maneja.mjs pruebas/guiones/estreno.txt .` drive it off screen, with a separate memory, and leave the photos in `pruebas/fotos/`. How to write a script is at the top of `pruebas/maneja.mjs`.
- **To give it to someone else:** `./poner-al-dia.sh` and `node repartir/hacer.mjs` leave in `repartir/salida/Lup.zip` the program, how to open it and the licenses. If this computer's user name showed up inside the program, it does not do it. The page for GitHub is `repartir/README.md`. `node repartir/para-github.mjs "what changes"` copies it to the root of this repository with the zip and commits it, signed without showing the email; a person pushes it. It commits everything there is in the folder, so look at `git status` first.
- **Discord** (`src/discord.rs`) carries the application number from discord.com/developers, which is not secret, and the link of the install button. The moving wolf is two drawings in `repartir/discord/` (made by `recursos/marca/discord.mjs`): one with something running and one with everything stopped. Discord reads them from the public repository, folder `discord/`: their names are not to be changed there. To try it with Discord open: `./compilar.sh test de_verdad -- --ignored --nocapture`.
- Each file in `src/` starts by saying what it takes care of. How Lup talks to each AI is in `src/motor/`.
- **The agents** (`src/agentes.rs`) keep who each one is, what it does and how it ended; how they look is in `src/conversacion/en_marcha.rs`. To see them with a fake AI, the scripts `agentes`, `agentes-muchos` and `agentes-uno`.
- **The helper wolf** (`src/ayuda/`) runs each errand with `claude -p` and your account's sign-in, without tools, without reading your settings and without saving the conversation (`recado.rs`). Anything new goes in the same panel, with what it uses and with its instructions in view, and nothing runs without being turned on or pressed; the suggested message, which Claude makes itself in the chat (`src/conversacion/suggestion.rs`), is the one exception, and only with the plan. What is asked and what is understood for each thing, in `titulos.rs`, `al_dia.rs` and `peticion.rs`. The scripts `ayuda`, `titulos`, `al-dia`, `ordenar`, `tidy`, `next-message` and `ofertas` run with a fake AI; `titulos-de-verdad` and the tests `de_verdad_ordena` and `de_verdad_cuenta` spend from the account.
- **The copies of the project** (`src/copias.rs`) are "git worktree". Bringing the changes into the real folder is all or nothing (`src/copias/llevar.rs`), and removing one first says everything that will be lost (`src/copias/quitar.rs`): if you touch something there, its tests come first, because a bug takes away someone's work.
- **Deleting** (`src/papelera.rs`) asks Windows, before anything is touched, whether it is going to the Recycle Bin, and if not, stops it. With `manejo` it does not go to the real one, but to a folder next to the test memory. Creating and renaming (`src/disco.rs`) never write over anything.
- **Searching and replacing in files** (`src/rastreo/`). The replacing part (`cambia.rs`) works with the file as it is written on disk: what is not changed stays the same to the last byte. As with the copies, its tests come first.
- **The editor keys** (`src/archivo/teclado.rs`) are functions that take the text and the selection and say what to change (`lineas.rs`, `comentario.rs`): they are tested without opening any window.
- **The window is drawn in two layers** (`src/capas.rs`). What is still is kept painted and only redone if it changes; what moves is painted on top, to the beat of a single clock (`src/efectos/reloj.rs`). Anything that has to come out in front of the strand goes inside `deferred`.
- **Searching what was said** (`src/dicho/`) reads the files backwards and in chunks, from newest to oldest, because some conversations weigh more than a gigabyte. To try it with made-up conversations there is `pruebas/guiones/buscar.txt`.
- **To see what it uses:** `pruebas/gasto.ps1` opens it off screen and measures the processor, as a percentage of one core.
- The licenses of what is inside it, in `THIRD-PARTY.md`.
