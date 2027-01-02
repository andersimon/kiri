# kiri

A Windows program, in Rust and with GPUI, for working with many AIs at once. Its name is always lowercase. A derivative of imdaricky/LUP (`NOTICE`). What it does and why, in `GUIDE.md`.

## Commands
You need Windows 11, Visual Studio's C++ tools and **Rust 1.101 or newer**: with 1.100, Cargo does not understand `trim-paths` and does not even start compiling.

```sh
./compilar.sh check                # see if it compiles
./compilar.sh test                 # all the tests
./compilar.sh test claves::        # only one part's
./compilar.sh test --features studio   # with `/video` and the studio, off unless asked for
./compilar.sh run                  # open it
```

If your usual Rust is older, without changing it: `RUSTUP_TOOLCHAIN=1.101.0 ./compilar.sh test`.

To see the window without touching the real threads or settings:

```sh
./compilar.sh build --features manejo
node pruebas/maneja.mjs pruebas/guiones/under-way.txt <a throwaway folder>    # the photos, in pruebas/fotos/
```

The `studio-*` scripts need `build --features manejo,studio`.

## Where things are
Every file in `src/` starts by saying what it is about: read that before changing it.

- `locales/`: every text people see, one file per language. English is the default. `src/i18n.rs` checks that they match
- `src/ias.rs`: which AIs there are, how they are installed and how you sign in to each
- `src/motor/`: how kiri talks to them. `claude.rs`, `codex.rs`, and `acp.rs` for the rest
- `src/modelos.rs`, `src/selector.rs`: the models and the list where they are chosen
- `src/under_way.rs`: what a project is when its folder is chosen, and the first messages of its card (`src/lanzador/under_way.rs`)
- `src/claves/`: providers with your own key. `entorno.rs` decides what each program receives
- `src/cuentas/`: installing and signing in with each one's account
- `src/conversacion/`, `src/lanzador.rs`: the chat and the start of a thread
- `src/memory/`: what the AIs of a project have found out, shared by its chats and its isolated copies
- `src/sugerencias/`, `src/paleta.rs`: the `/` and `@` lists, and `Ctrl K`
- `src/crew/`: the agent crew (`@plan`, `@code`, `@web`, `@scout`, `@review`): roles, what is said to them and `guard.rs`, their limits, which only ever says no. The handoff is in `taller/crew.rs` and `conversacion/crew.rs`
- `src/studio/`: `/video`, the shots of a project and their film. Only built with `--features studio`: without it, the `no_studio.rs` and `no_shot.rs` files stand in. `queue.rs` is the order that keeps a shot from being paid twice: read its first lines before touching it
- `src/terminal.rs`: the terminal, on Alacritty's engine
- `src/updates/`: kiri updating itself from its signed GitHub releases; `replace.rs` says the order in which the files change, and `src/taller/updates.rs` is the card. `repartir/key.mjs` keeps the signing key; `node pruebas/updates.mjs` runs a real update in a throwaway folder
- `src/trust.rs`: whether a folder may run things: before git or an AI starts in it, its git settings are read, and if they run programs the person is asked
- `src/copias.rs`, `src/cambios.rs`, `src/volver/`: copies of the project, reviewing changes and going back
- `src/tema.rs`: the only place with colors. Atlantic Night (dark, default), Tetsu (dark) and Washi (light); `docs/brand/TOKENS.json` mirrors it
- `src/chassis.rs`: the ground behind the panels, in the finish chosen (Silk, Grain or Clean)
- `src/brand.rs`, `src/motion/`: the name and the mark, and what moves
- `assets/brand/`: the name, and the crow that is the mark; to change them, see the top of `make.mjs` there. `docs/brand/`: the brand book
- `poner-al-dia.sh` builds `kiri.exe` (`kiri-studio.exe` with `--features studio`); `repartir/hacer.mjs` packs the zip
- `pruebas/guiones/`: scripts that drive the window. `pruebas/ia-de-mentira/`: fake AIs, which cost nothing

## Rules
- **100% English-only code**: every new or modified identifier, function, struct, variable, comment, doc-comment, log and commit message must be strictly in English, with zero Spanish. Legacy Spanish filenames and symbols may only be referenced when importing existing modules, never expanded or renamed in Spanish in passing. Everything new is in plain English: names, comments, texts, commits, descriptions; what is still in Spanish is translated apart.
- A text people see goes in `locales/`, never in the code. Texts sent to an AI, and anything saved or used to find things, are not visible texts: translating them can break something.
- Nobody pays by accident: the subscription is the normal way, and a key is only used if the person chooses it.
- Keys go to the Windows Credential Manager. Never to a file, a log or a program's arguments.
- kiri does not touch passwords or account sign-ins: each AI opens its own with its own program.
- What installs a program is only `src/updates/`, and only one signed with the maker's key and of a higher version. A change there starts with its test.
- What pays for a video is sent from one place, `studio/queue.rs`, once, after being written on the disk. An unclear answer is `Unknown` and is never repeated.
- `.kiri/studio/manifest.json` may come from someone else's project: nothing in it is taken as an address for a key, nor as a file outside its folder.
- In `copias/`, `cambios/`, `volver/`, `rastreo/` and `papelera.rs`, a bug deletes someone's work: the test comes first.
- Color by meaning: `live()` an AI at work, `waits()` it waits for you, `good()` added or cached, rose only if something failed. Depth is wanted but cheap: nothing textured behind a chat, code or a file, no texture as big as the window, and the smoke stays small (seal, pill, 2px meter). The brands' logos keep their own color.
- Tests marked `#[ignore]` can use real accounts and spend money: they are not run without permission.

## Which model does what
A must whenever an AI works in this folder, asked for by the owner on December 30, 2026: the other way is slow and spends too much.
- **Writing code: Sonnet 5.6**, as an agent with a clear brief. Effort by difficulty: `medium` for the ordinary, `high` for what touches several parts, `xhigh` for what is delicate (money, files, sessions, unsafe code).
- **Planning, judging and reviewing blind: Opus 5.6, `high`.** The chat that leads plans, hands over, reads the diff and decides. It writes code itself only when handing it over would take longer than doing it.
- Whoever wrote it does not review it. Pieces that do not touch the same files go side by side, three at most without asking.

## Traps
- `git worktree remove --force` of git 2.52 on Windows follows folder links and deletes what is behind them (seen on December 29, 2026). In kiri, only through `remove_worktree` in `src/copias/quitar.rs`, which takes them out first.
- `el_navegador_que_se_abre_no_se_cierra_con_kiri` can fail when other tests run beside it. If it does, run it alone.
- A script without `claude de mentira`, `cuentas` or `memoria` opens the real Claude, and if it sends something it spends from the account: `permiso-delicado` and `sin-preguntar`, for example. Look before running one.
- The fake AIs write files in the folder the script works in: give it a throwaway one, not `.`.
- With the Windows screen at 200%, scripts that click by coordinates need `TAM=3200x2000`.
- Two working folders with the same `CARGO_TARGET_DIR` fool cargo: it can say "Finished" in a second and leave the program of the other one (seen on December 29, 2026). Run `touch src/main.rs` in the one you are going to build, and look at the time of the file.
- `./compilar.sh test | tail` hides a failure: look at the real exit code.

## Contributing
A branch and a small pull request for each thing. Say what changes, how you checked it and what you could not check. Do not include a zip or an exe with a code change.

## Autonomous Delivery Workflow
Every model and agent working in this repository must follow this workflow by default without asking the user to run git or build commands manually:
1. **Sync before starting (when safe):** Run `git status --short` and check if the branch is behind upstream; if behind and clean (or via `git pull --rebase --autostash`), sync before editing.
2. **Test + Release Build:** After any Rust code change in `src/` and passing targeted tests (`cargo +1.101.0 test ...`), ALWAYS run `cargo +1.101.0 build --release --bins`.
3. **Lock-safe binary swap (Windows):** Replace `./kiri.exe` and `./kiri-crew-broker.exe` from `target/release/`. If Windows locks a running `.exe`, remove any stale `.exe.old` if possible, rename the running `.exe` to `.exe.old`, copy the new release `.exe` into place, and confirm timestamps match `target/release/`.
4. **Commit, Push & PR:** Stage only relevant tracked/new source & doc files (never binaries, `.old`, `.env`, or secrets), create a concise commit, and `git push` the current branch (setting upstream with `-u` if needed). If working on a non-default branch and `gh` is authenticated, create or update the PR automatically when convenient (or report in 1 line if `gh` is unauthenticated instead of failing).
5. **Hard safety limits:** NEVER run `git push --force`, `git reset --hard`, delete branches, or revert unrelated dirty files without explicit user instruction.
6. **Final status line:** Always end with commit hash, push/PR status, and whether `./kiri.exe` is ready to close & reopen.
