# What changes in each version

The latest one is on top. The number is the one in `Cargo.toml`, and has three parts:

- **The first** will be 1 when kiri is considered finished. Until then, 0.
- **The middle one** goes up when there is something new, or something starts to work differently: from 0.1.0 to 0.2.0.
- **The last one** goes up when only bugs are fixed: from 0.2.0 to 0.2.1.

Changing it means editing `Cargo.toml`, `Cargo.lock` and `recursos/kiri.rc`.

## Unreleased

- **An agent crew.** Start a message with `@plan`, `@code`, `@web`, `@scout` or `@review` to hand that work to a role, which has its own chat, AI and model; only its summary comes back, in front of your next message. "Agent crew" in `Ctrl K` and the settings menu chooses them. Roles that change nothing are told no when they ask to.
- **kiri updates itself.** A card in the bottom right says there is a new version; "Update" downloads it and "Restart now" or "When I close kiri" puts it in place, with your chats, table and drafts as they were. In Settings, "Updates": tell me, update by itself or never look, and "Look now". It never restarts in the middle of work, installs only releases signed by their maker and of a higher version, and goes back to the one before if the new one does not open. With 0.5.0, this one is downloaded by hand.
- **A new default theme, Atlantic Night:** a deep navy with coral for an AI at work, butter for what waits for you and mint for what is added. Tetsu and Washi stay. If you had never chosen a theme, kiri now opens in Atlantic Night.
- **Finish,** under the themes and in `Ctrl K`: Silk, Grain or Clean, for the ground behind the panels.
- **Panels are plates,** with gaps between them that resize them. The one whose AI works is lit in coral (the accent of the theme), and a panel you add comes in with a short spring.
- **The header of a chat** says its state in a word and how much of the last answer came out of the cache.
- **A strip at the bottom** says how many AIs are working, how many chats hibernate and how much memory that gave back.
- **A crow** is kiri's mark, in the strip at the bottom and large on the start screen. A hairline of light along its edge breathes while an AI works and stands still when one needs you; with all the chats resting, it is dimmed.
- **The start screen** has it over the name, with ribbed glass behind them in Atlantic Night, and "Start" and the send button are in the accent color.

## 0.5.0 — kiri

2026-12-31. The first version of kiri, an independent derivative of [Lup](https://github.com/imdaricky/LUP).

- **A new name:** kiri, always in lowercase. The program is `kiri.exe`, its data is in `%APPDATA%\kiri`, project copies are in `%LOCALAPPDATA%\kiri\copias` on `kiri/…` branches, keys are saved under `kiri/…`, the port of a copy is in `KIRI_PORT` and a project's folder is `.kiri/`.
- **A new look:** the name in plain lowercase letters, a simple monogram as the icon for now, two themes, Tetsu (dark, the default) and Washi (light), and new movement written for kiri.
- **Removed:** the wolf and its drawings, the Discord pictures and every effect adapted from React Bits.
- **Discord** presence is not available for now: kiri has no application number of its own yet.
- **From Lup it still reads** `.lup/studio` (in builds with the studio), the memory in `.git/lup` and the keys Lup saved, and changes none of them.
- **Lup's data folder is not brought over by itself.** The README gives the command that copies it.
- The download has no video studio: that is only in builds made with `--features studio`.
- It also has what Lup listed as unreleased, below.

# Lup's history, before the fork

What follows is Lup's changelog as it was, with its names.

## Unreleased

- Splitting the screen can be seen now. A button at the top of each chat opens a half beside it that asks which chat goes there, or "New chat". A thread of the list, or a panel by its header, can be dragged onto the left or right half of another, which turns blue where it will land. With the mouse over a thread in the list, a small button opens it alongside. "Move left" and "Move right" only show when the move would do something.
- Lup takes much less memory with several chats open. The AI of a chat that has been idle for ten minutes, or three if it is not on the screen, closes with the tools it had opened, and opens again when you start typing, where it was. It stays open while it works or waits for you, with something left running, on `/away`, from the phone, and when you have allowed something only for that session.
- OpenCode chats in different folders share one OpenCode instead of opening one each: with three, about a third of the memory. Two chats in the same folder, one with other keys, one in a copy and one on `/away` keep their own.

## 0.5.0

- "Go back here" now also lists what console commands, or you, changed since that message: files rewritten, renamed, deleted or new. They are not ticked, so your own edits stay unless you tick them; what you tick goes back as it was before that turn, and "Undo" reverses it with the rest. The list says what it does not cover: files git ignores, secrets such as `.env`, files over 20 MB that git does not hold, locked files and anything behind a folder link. In folders with git, for the last 20 turns of each chat.
- Each copy of the project has a port of its own, always the same for that copy, in `LUP_PORT` and `PORT` for whatever its AI or its terminal starts. Two AIs working on the same web app, each in its copy, no longer fight over port 3000. It is a number between 20000 and 39999 worked out from the copy's name; a program that does not read `PORT` has to be told to use `LUP_PORT`.
- A folder whose git settings run commands no longer runs them by being chosen, as a downloaded one could. Lup reads those settings first, without git, and asks: "Trust this folder" or "Choose another". Until then neither git nor any AI starts there. It is asked once, the first time a folder is seen, also for projects you already had if theirs do (husky and Git LFS put some); most never see it. Apart from that, Lup no longer runs a project's git hooks except when you commit or push.
- Closing the window no longer stops the AIs. With something working or waiting for you, X leaves Lup in the notification area, with an icon that says how many are working and how many wait; a notification says when each one finishes or needs you, and opens it. "Quit", on the icon, says first what would stop, and ends what the AIs and terminals left running, except programs with a window of their own. With nothing working, X closes Lup as before. The gear menu has "Close, asking first" if you prefer.
- The "What are you making?" preview is gone from the start screen: its steps never ran. The card "Where you are", of a project already under way, stays, and each of its buttons leaves the start of a message in the box, to finish and send.
- Going back, discarding a change in the review, keeping or taking out what a copy did, and search and replace no longer reach behind a folder link: a file there is not written, deleted or sent to the Recycle Bin, also if the folder became a link after the list was shown. It says which ones stay, and keeping or taking out a copy then changes nothing at all.
- "Show in Discord" is off until you turn it on, also if you come from a version that had it on without asking, and its line says what others see. While it is off Lup does not connect to Discord.
- The window where AIs are connected is now called "Agents", and has a second tab, "API keys & local models": what was "Keys and providers". Its rows say how each one is with their button or "Ready", without the round marks, and if you are signed in nowhere one line leads to the second tab.
- `/away`: leave a chat working while you are not there. What you send next is the goal, and it goes on until that is done and checked. `/away off` or "Stop" ends it. Only on your plan or with a free model, never with a key or anything that is, or may be, paid for each use.
- Before `/away` sends anything, it saves the files of the project as they are, also what is not committed and what is new, in the project's own git, without touching your branch, your changes or your stash. Once it is off, "Go back" shows what would change and puts the files back, also from the runs before, for a month at least. The chat names what it could not save, and if it cannot save them it does not start. Without git it starts, and says that there is no way back.
- With `/away` on, Claude cannot force a push, delete a remote branch, change anything outside the project and the folders your goal names, nor open secret files such as `.env`. It is told so and goes on with the rest. Other worktrees can be changed only if their files were saved, or if they were made since. OpenCode is held to the same in "Never ask", and needs Git for Windows for it; if it ever runs something without asking Lup, `/away` goes off and says what ran. The other AIs cannot be held yet, and the chat says so. A program that the AI writes and then runs is not seen.
- After a crash or a restart of Windows, a chat on your plan that had `/away` on goes on by itself: its files are saved again first, twice in a row at the most, and only within a day. Every other chat that was working shows "Carry on", and one that is paid for each use says so and never goes by itself. If you closed Lup, nothing goes on. While `/away` is on, Lup opens by itself when you sign in to Windows.
- With your Anthropic key, the list of models offers Claude run by Claude Code, marked "Pay per use", after those of your account. OpenCode's wait behind "More". The key lasts for one thread.
- When Claude or Codex reach the limit of your plan halfway through some work, Lup waits until it resets and tells them to carry on, with nobody in front. Above the box it says at what time, and "Stop" cancels it. Only with a plan, never with a key, and only if the limit resets within six hours: the week's does not count. Lup has to stay open. While an AI works or waits for this, the computer does not go to sleep by itself.
- A chat with Claude or Codex that fills up in the middle of a long turn no longer waits for its end to have a fresh context. From two minutes on, past your limit, Lup asks it to finish what it is on and stop at a good place, without cutting anything; the context is refreshed as always, and Lup tells it to carry on. It is said in the chat each time. What you write goes first, and it happens three times at most until you write again. Only with "Refresh the context" on "By itself", or with `/away` on.
- A step that takes more than five seconds says how long it has been going, on its own line, so that a long command no longer looks like a chat that has got stuck. What you write meanwhile says it too: "It reads it after this step, 2 min 10 s so far", beside "Right now", which interrupts it.
- Lup spends less of the processor. While an AI writes, only its chat is made again and not all the ones in sight. With nothing going on for half a minute the moving lines slow down until they stop, and set off again as soon as something happens. With another window in front, everything moves more slowly.
- A chat with OpenCode is no longer given a fresh context while a command it left in the background is still running: that closed the command. The chat now says that it goes on, and its button stops it.
- OpenCode leaves Claude 432,000 tokens of room even if the model has a million. In the panel of the arc, "Claude's room in OpenCode" gives it all of it. It is off until you choose it: the context refreshes later, and with a paid key each step costs more. Beside "From", how many tokens that percentage is.
- Choosing a folder that already has a project in it no longer asks as if you were starting from nothing. A card says where it was left: what it is made of, its branch, its last commit, how many files are not committed and the notes to carry on from. "Continue where you left" leaves a first message in the box for you to read and send, and "Add something", "Fix something" and "Something else" open what there already was. It is worked out on this computer, without asking any AI.
- Each project has a memory that its chats share, also those that work at the same time in isolated copies. The AIs keep in it, on their own, what you decide about the project and what they find out, and look things up in it; Lup adds where a chat stood when its context is refreshed, and the note of "Go back with a note", without asking any AI. A new chat starts with the few notes that have to do with your first message. If the files a note is about have changed much since, it says so. There is nothing to set up. Its file stays on this computer and never goes up with your code; the notes an AI is given go to its provider, like the rest of your message.
- Beside the arc, "Cache 93%": how much of the last turn was read from the provider's cache, for Claude and Codex. Passing over it gives the exact tokens and, with Claude, whether its list of tools changed. It turns amber when a big turn found less than half there.
- With a key for DeepSeek, OpenRouter or another address that is not Anthropic's, Claude Code no longer puts its billing line before everything else, which changed from one chat to the next and kept a new chat from finding what another had left in the cache.
- Taking away a copy of a project can no longer delete what is behind a folder link inside it: git 2.52 follows them, and Lup now takes them out first.
- A skill that runs apart shows as a helper, under its name and with its steps, and what it answered is still there when the chat is opened again.
- "Your setup" says of each skill whether Claude runs it apart, runs commands before reading it or only uses it for some files, and lists the rules Claude also reads, with when.
- Focus view, off until you ask for it: of each turn only your message, the last answer, warnings, errors, images and what needs you stay. Steps, thinking and what was said along the way fold into one line, which says how much there was, what it is doing while it works, and opens with a click. Switch it with `/focus` in any chat, in the menu beside "Text size" or with `Ctrl K`. `/focus`, `/freeze` and `/unfreeze` are Lup's own: they are never sent to an AI.
- You can lock a chat with Claude to one folder of its project: type `/freeze src/api`, or right click the folder beside the mode. Its edits to files then stay inside it, also in "Never ask", and a command that plainly writes outside asks you first. Scripts, build tools and connected programs can still change other files. `/unfreeze`, or the label's menu, takes it away. Off until you use it.
- Going back to an earlier message has one more button for Claude, "Go back with a note": before anything goes back, the same AI, which still remembers the attempt, writes down what it tried, what failed and what to avoid. The note appears under your message in the box, to read and change. It costs one short answer, and only if you press it; it can use no tool while it writes it.
- A chat says which folder it works in, beside the mode and the model, and whether it is a copy. Passing over it shows the whole path; a click opens it in Windows.
- Images open large inside Lup: click one in a chat to see it over the whole window, zoom, move through the others, copy it or save a copy. `Esc` closes it without stopping the AI.
- Images you could not see now have small frames: those you sent, those a tool answered with and the image files an answer names. In the box, a click opens an attached image and its X removes it.
- Drawing an answer no longer fetches anything: an image with an internet address is a link, and a path to another computer is never looked at, not even to see whether it exists.
- While the AI works the arrow to send stays in its place, and the square is gone: stopping is said in words beside the time, `Esc twice to stop`, which you can also click. The empty box says you can write.
- A chat that reaches 50 % can be given a clean context before it fills up: the same chat, a fresh session behind it with a note of where things stood, and a checkpoint of the files. Lup asks you first, at the end of a turn; with `/away` on it does it by itself, and in the panel of the arc you can have it always do so, or never. "See the note" shows what the fresh session is told.
- "Go back", on that line, takes up the session from before, leaving the files as they are or putting them back as at the checkpoint. It shows the list first, what was made since goes to the Recycle Bin, and what is in no copy is not touched.
- In the arc's panel, "Start fresh here" is now "Start from nothing" where a clean context can be given.
- A new mode for Claude, between "Edit without asking" and "Never ask": "Ask only if risky" works without stopping, but asks before deleting or pushing, and Claude blocks what it finds dangerous.
- Copying no longer closes Lup. It happened every time with `Ctrl C`, or the right button, when what was marked included a message of yours.
- As you type, grey shows how a message of yours that began the same way went on. `Tab` takes all of it, `Ctrl →` one word and `Esc` hides it. It is free, it comes from your own messages on your computer, and it can be turned off in "Writing help and titles".
- A file you attach or name with `@` is a label in the box, with its icon and its name. Click it to open it, and one press of `Backspace` removes it whole. It stands out in the message once sent, and the AI still gets the whole path.
- "Tidy up" only rewrites what you wrote. It no longer adds questions for you inside your own message, and its button shows from about 20 words, where it is of use. `Ctrl E` works with shorter ones too.
- In a chat, `↑` in the empty box brings back your earlier messages, one by one, and `↓` comes back.
- What an AI writes on its own after its turn, when a helper or a command it left running ends, is saved. Until now, closing Lup lost it, and the chat opened again on an older message.
- When Lup is opened again with an `after-restart.json`, the chats it names carry on, also those paid with a key, unless they have been used since it was written. `/away` is still not for those.

## 0.4.0

**A new wolf.** It looks at you head on, with one half-shut blue eye under a heavy brow. It is in the window, the icon, the phone and Discord.

- In each chat its face says what is going on: it looks from side to side while the AI works, raises its brow when it needs you, winks when it finishes and frowns if something fails.

**Fewer accidents, less typing.**

- One `Esc` no longer stops the AI, or says no to a permission: it takes two, within 3 seconds.
- After an answer, Claude suggests your next message in grey, in the empty box. `Tab` puts it there. It is never sent on its own.
- "Tidy up" is a button in the box, and one press rewrites what you typed. `Ctrl E` does the same.
- "Text size" has its own panel, with a slider. `Ctrl 0` goes back to normal.
- The `@` and `/` lists say in a line what an agent is and what a skill is.
- A commit message being typed is no longer lost, a question that appears is not answered by what you were typing, and with large text the sidebar buttons fit.

**The start screen is in English.** Also the model list, the top bar and the sidebar, whatever language Windows is in.

- The texts live in `locales/`, one file per language. Spanish is kept as it was; choosing a language comes later.
- Every workflow step has a new name, in the world of its kind of work, and its own icon.
- The chat, the "/" and "@" lists and `Ctrl K` are in English too.
- Lup's own commands are now `/ai`, `/model`, `/mode`, `/thread`, `/terminal` and `/changes`. The Spanish ones (`/ia`, `/modelo`, `/modo`, `/hilo`, `/cambios` and the rest) still work when typed, but are not shown. A mode is also found by its Spanish name. As before, if the AI or you have a command with the same name, that one wins.
- When you name some lines of a file to an AI other than Claude, it is now written "(lines 26 to 29)".
- So are reviewing changes, committing and pushing, the copies of the project, "Go back here", the file list, search and replace, the editor and the messages about the Recycle Bin. The review comments you send to an AI are written in English.
- So are "Your AIs" and connecting inside a chat, "Keys and providers", "Your setup", the wolf, what shows on your Discord profile and the warnings about damaged memory. Prices are written as money is in the language: "$0.10 and $0.50 per million tokens".
- So are Lup on your phone, and what Lup tells an AI on its own. The AI still answers in your language.

**"What are you making?", on the start screen.** For now it is only shown: it does not run yet.

- With a folder chosen, pick one of six kinds of work: App, Website, Graphics, Video, Research or Fix. Its steps appear as a diagram, each with a short name, what happens in it, the model that would do it and how much it thinks.
- Say how you want to work ("Show me everything", "Only what matters" or "You do it") and a hand marks where it would stop for you.
- Press a step to change its model. The task, the way of working and the changed models are remembered for each project.
- "Start" does what it always did: the model above does everything.

## 0.3.0

**Go back, files included, with any AI.** Before, "Go back here" only restored files with Claude.

### New
- "Go back here" restores files with OpenCode, Codex, Copilot, Grok, Gemini and Antigravity, whether you use git or not. Lup notes how each file was before the AI touched it.
- If another thread, another program or you have changed a file in the meantime, it stays as it is, and Lup says so. You can ask for it to be restored too.
- "Can't be undone" names the files whose earlier state is unknown. This mostly happens when the AI changes a file without having read it, and the folder does not use git or git does not track that file.
- If you refuse a change, or it fails, whatever is in the file is not treated as the AI's.

### Good to know
- What a console command changes is not undone.
- Except for Claude and Codex, these AIs cannot forget just the end: they start a new conversation, and what came before is passed to them in writing with your next message.
- It works for the messages you send from this version on.
- The copies go in Lup's data folder, in `puntos`. Lup removes those of threads that have not been used for a month.
- A file the AI has moved goes back to where it was, or stays where it is. If one of the two places holds something of yours, both stay. The same if, instead of moving it, it copies it and deletes the old one, unless it leaves it very different.
- If a program formats the file after the AI writes it, Lup cannot know it was not you: it stays as it is, and you can ask for it to be restored.
- What Lup cannot notice: you change a file while the AI is working, it looks at it with a console command and writes it whole with your change inside. Going back removes your change too. As long as you send nothing, "Undo" gets it back.

### Changes
- For what OpenCode writes, you see the lines even when it does not report how the file ended up.

## 0.2.0

**The model comes first.** Before, you chose a program and then its model. Now you choose the model, and Lup knows which program it goes with.

### New
- A single list with the models of all your AIs, grouped by who makes them. The ones that run on your computer are listed apart.
- Each model says which way it goes and how it is paid for: "Your account", "Free", "Pay per use" or "May cost money".
- You can search by model, brand or program.
- "Compare with another" adds one more model, and each works in its own thread. For now, one per program.
- "See … models" asks an AI when it is not known whether you have signed in to it. It does not open on its own.

### Changes
- The button on the start screen shows the model, and also says if it is pay per use. You also see this when sending comments to a new chat and when starting one from your phone.
- If you switch AI after asking the wolf to tidy up what you wrote, the text it proposes stays but not the model, which was meant for the other one.

### Fixed
- Claude on your plan shows as "Your account" again. With Claude 2.1.358 it had stopped being reported.
- A model that has not been opened yet no longer says how much it thinks: before, it showed another one's setting.
- While models are still arriving in the list, `Enter` chooses the one you see highlighted, not the one that has taken its place.

## 0.1.0

The first with the code published, on December 27, 2026. What it did then is already in `GUIDE.md`: threads with seven AIs, copies of the project, reviewing changes, going back, your own keys, the phone, the editor and the terminal.
