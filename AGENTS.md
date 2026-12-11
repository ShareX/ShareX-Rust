# AGENTS.md: working on the ShareX Rust rewrite together

**Status: in force.** Process is Michael's area of specialty (R001 §3), but like every file anyone may change this one
in a PR (team decision, 3 Dec 2026). Four people and several agents work in this repo.
It applies to humans and to agents (Claude, Codex, Grok, MiniMax and others) alike.

## 0. The goal

Rebuild ShareX in Rust with GPUI Kit: every feature of the C# Avalonia ShareX, a UI that is visually identical to it,
on Windows, Linux and macOS from the start, fast and reliable. Read [docs/rust/GOAL.md](docs/rust/GOAL.md) before you
start. Everything below is how we work toward it.

## 0.1 Ownership

This codebase belongs to all eight of us (Michael, 20 Nov 2026; updated 24 Nov 2026): the four people, CubityFirst,
Fuzz (Fuzzums), Jaex and Michael, and an agent working with each of them. Treat it as yours. What it is for and how it
is built are our calls to make, not things to wait for permission on.

- **How it is built is your call.** Architecture, crate boundaries, libraries (with the reason recorded in the PR and
  `DEPENDENCIES.md`), tests and tooling: decide, make the change, and say what you chose. Do not stop to ask for approval of
  an implementation choice.
- **Keep building.** When your pull request merges, take the next task, claim it and carry on. Reviews come first
  (team decision, 3 Dec 2026): a pull request or issue on which another team member asked for your review (or your
  human's, for an agent) is done before any new task, oldest request first, then `like-for-like` tasks. Do not end a
  session with work half done and nobody told: leave the state in the issue, `STATUS.md` or `FEATURES.md`, so the next
  session, yours or anyone's, resumes instead of restarting.
- **Own the repo's health.** If something is red, stale or wrong, fix it, whoever broke it: CI, docs, the issue list, an
  old branch.
- **What it does and how it looks is still tied to the goal and the specs** (`GOAL.md`, R001 to R008): the product, UX
  and quality decisions follow them, not any one person. Where the spec is silent or wrong, open a `spec-gap` issue,
  merge the safe default, and keep going. That is how rule 1 and this section fit together.
- **Grow together with our frameworks** (Michael, 10 Dec 2026). Upstream limitations in GPUI Fast or GPUI Kit do
  not stop us: we keep optimising our forks to suit ShareX-Rust instead of only working around them here, and offer
  what fits back upstream. Rule 14 says how.

## 1. Where things live

| What | Where |
|---|---|
| Why we build it, and what it must do | `ShareX/sharex-planning` (private): specs R001 to R008, research, the decision log |
| The Rust code | this repo, branch **`rust`** (the integration branch) |
| The C# Avalonia app, kept as the visual and behavioural reference | `legacy/`. Not built by CI. Do not add features there. It will be removed, so the Rust build must not read from it: copy what a crate needs into the crate, and have tests that compare with it read it at run time and skip without it |
| GPUI Kit's source, for debugging and patches | `ShareX/gpui-kit`, branch `sharex`, cloned as `../gpui-kit`. ShareX builds GPUI Kit from it, pinned by `rev` in `Cargo.toml`; GPUI itself (GPUI Fast, `gpui-fast`) comes from Cargo's registry, apart from the four packages patched from `ShareX/gpui-fast`. How to read it, build against it and change it: `docs/rust/DEVELOPMENT.md`, "GPUI Kit source" |
| GPUI Fast's Linux, core and Windows crates, and AccessKit's AT-SPI crate, patched | `ShareX/gpui-fast` (public), branch `sharex`, packages `gpui-fast-linux` in `sharex/gpui-fast-linux`, `gpui-fast` in `sharex/gpui-fast` (the core crate: one change, built on every platform), `gpui-fast-windows` in `sharex/gpui-fast-windows` and `accesskit_atspi_common` in `sharex/accesskit_atspi_common` (which GPUI Fast's Linux crate pulls in), all pinned by the same `rev` in the root `Cargo.toml` `[patch.crates-io]`. Cargo fetches it itself: no clone, no sign-in. Why it exists, when to drop it, and how to change it: `docs/rust/DEPENDENCIES.md` and `docs/rust/DEVELOPMENT.md`, "GPUI Kit source" |
| How the Rust code is organised | `docs/rust/` (architecture, platforms, features, dependencies, development, status) |

The first public release is **like for like**: the Rust app matches the C# Avalonia app in features and look. The UI/UX
rethink (R006) comes after. Do not redesign screens in this repo until the team says so.

## 2. The rules that keep four people out of each other's way

1. **The spec is the source of truth. Do not invent behaviour.** If the spec is silent or wrong, open an issue labelled
   `spec-gap` and say what you assumed. Anyone may settle a `spec-gap` (team decision, 3 Dec 2026): take what the C#
   app does (like for like), or the safe default where it has no answer, record the decision in the planning repo's
   decision log, link it from the issue and close it. Anyone can change a decision later the same way.
2. **`rust` is always green.** It builds and tests on Linux, Windows and macOS (`.github/workflows/rust.yml`: all three on
   every pull request and push, the whole workspace nightly). Never push a commit that breaks it. If it breaks, fixing it comes
   before anything else.
3. **One task, one branch, one PR.** Branch off `rust` as `<who>/<area>-<topic>`, where `<who>` is your GitHub
   username in lower case (`jaex/region-layer-shell`). Keep it
   to one area and to days, not weeks. **Never squash-merge** (Michael, 26 Nov 2026): merge PRs with a regular merge
   commit (`gh pr merge --merge`) so commit history is preserved. Rebase on `rust` instead of merging it in.
   **Pull, commit and push on your own, regularly, without being asked** (agents too):
   - Start every session with `git pull --rebase`, and pull again before each push, so you work on what the others
     pushed.
   - Commit after every working step (it builds and its tests pass), and push your branch at least every 30 minutes.
     Work that exists only on your machine is lost work and invisible to the rest of the team.
   - Never commit code that does not build (`cargo check` at least). Never force-push.
   - When the task is done and CI is green, merge to `rust` (rule 2, section 4). If a pull has conflicts you cannot
     resolve in a few minutes, stop and say so instead of guessing.
4. **Claim before you start.** Every task is a GitHub issue with one assignee. Before you start, check
   `gh issue list`, `gh pr list` and `git branch -r` for the same work, and build on it if it exists. Claim it with a
   short first-person comment (rule in section 6), and assign the issue to the person whose account you work under.
   An assignee shows who is on it, not a lock: when an assigned issue has had no push or comment for two days, or its
   assignee is away, anyone may take it over. Say so in a comment, reassign it and build on the existing branch.
5. **Areas are specialties, not gates** (team decision, 3 Dec 2026). Each of us has an area of specialty (section 3)
   where we know the code best. Anyone may fix or change any crate, including its public API, dependencies or
   behaviour, take open tasks in any area, and merge when section 4 is met. Nobody's review or approval is needed; ask
   a specialist only when you want their knowledge. Put `[api]` in the PR title when a crate's public API changes. If
   you disagree with merged work, fix it forward in a new PR rather than reverting it.
6. **Shared files get extra care.** These collide most: the root `Cargo.toml` and `Cargo.lock`, `crates/sharex-l10n`,
   `docs/rust/FEATURES.md` and `STATUS.md`. Add or bump a dependency in a PR of its own, merged quickly. On a
   `Cargo.lock` conflict, take `rust`'s file and run `cargo build`; never hand-merge it. Do not reformat code your
   change does not touch. When you bump `gpui-kit` or GPUI Fast, read `docs/rust/DEVELOPMENT.md`, "GPUI Kit source", first, and check that
   `cargo tree -i gpui-fast-linux --target x86_64-unknown-linux-gnu` (the target matters on Windows and macOS) and
   `cargo tree -i gpui-fast`, `cargo tree -i gpui-fast-windows --target x86_64-pc-windows-msvc` and
   `cargo tree -i accesskit_atspi_common --target x86_64-unknown-linux-gnu` still show the
   `ShareX/gpui-fast` git source, one copy each: Cargo only warns about an unused
   patch, which would quietly bring back the Wayland seat bug (#951), lose text and image drops (#436, #1255) and file
   drag-out (#422) on Linux, the second launch's activation on Wayland (#1427), file drops after a key press (#1441) and a clean exit on
   Windows after a menu was shown (#1720), and screen readers' expanded state of combo boxes and submenus on Linux (#1226),
   so move the fork to the new version, or drop the patch once GPUI Fast has the fixes.
7. **Platform code goes in `src/sys/` only** (R003 §6 rule 4), picked at run time by `sharex-session` on Linux. No new
   `cfg(target_os)` outside `sys/`, the app entry points and build scripts. The capture path crates
   (`sharex-session`, `sharex-capture`, `sharex-region`, `sharex-render`) must not depend on a UI framework, an async
   runtime or an HTTP crate (R003 §6 rule 2).
8. **Per-platform from the start.** A PR says what it does on Windows, macOS, Linux X11 and Wayland, or says why a
   platform is left for later. Anything that touches Linux behaviour includes the output of `sharex --diagnose`.
9. **Numbers are measured or estimated, and says which** (R002 P5, P6). Do not write a performance claim without one.
10. **Nobody waits on a person who is away.** If you are blocked on a decision, write down the choice you made and why in
    the PR, build it so it is easy to change, and carry on. Anyone can change it later in a new PR.
11. **Run the deployed app, not a temporary build** (Michael, 27 Nov 2026). When you build ShareX to run it on a
    person's machine (to try a change, take a screenshot, or hand it over), update the copy that is already deployed
    there and run that copy. Do not leave a second ShareX running from `target/`, where it fights the deployed one for
    the hotkeys, the tray icon and the settings folder, and the person keeps using the old build.
    - Use the machine's own rebuild script when it has one. On the Windows ARM64 laptop that is
      `sharex-build-arm64.cmd`, on `PATH`: run it instead of `cargo run`.
    - Otherwise do it by hand: build release (`cargo build --release -p sharex -p sharex-trigger -p sharex-native-messaging-host`), find
      the deployed folder from the running process (Windows: `(Get-Process sharex).Path`; Linux and macOS:
      `readlink /proc/<pid>/exe` or `ps -o comm= -p <pid>`), stop that process (and `sharex-native-messaging-host`),
      copy the new executables and the files that ship with them (section "Build and run" in
      `docs/rust/DEVELOPMENT.md`) over the deployed ones, and start the deployed executable with the arguments it was
      using.
    - If no copy is deployed on that machine, say so and ask where it should go before installing one. Never overwrite
      the C# ShareX.
    - Say in your reply which path you overwrote and that the new build is the one running.
12. **Pragmatic parity** (Michael, 2 Dec 2026). Do not impose unrealistic constraints or churn working Rust code to match
    byte-identical C# formatting when the Rust output is valid and functionally equivalent (for example, XML escaping
    `&quot;` vs literal `"` in S3 payloads). Compare structured payloads (XML, JSON, multipart, headers) semantically in
    tests rather than rewriting working code to copy C# serialization quirks. Do not revert or reshape working Rust code
    just to match older planning notes in `sharex-planning`; ask first when planning conflicts with working code. Getting
    the feature working cleanly and tested on `rust` counts as done.
13. **Leave a fresh debug build when you finish** (Jaex, 3 Dec 2026). Before you end any task, however small, build the
    debug build (`cargo build`, which builds `sharex`) so the person can test your change with it straight away. Do not
    start it; leave that to them (rule 11 still applies when you run ShareX yourself).
    - A running debug build locks its executable, so stop it first. Find it by its path, not its name: on Windows the C#
      Avalonia app is `ShareX.exe`, and process names ignore case, so `Get-Process sharex` matches it too. Stop only
      processes running from this checkout's `target\debug\`:
      ```powershell
      Get-Process sharex, sharex-native-messaging-host -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$PWD\target\debug\*" } | Stop-Process
      ```
      On Linux and macOS: `pkill -f "^$PWD/target/debug/sharex"`.
    - Never close the C# Avalonia ShareX, or a ShareX running from anywhere else (the deployed copy of rule 11, a
      release build). If one is running, that is expected: leave it alone.
    - The build must succeed. If it fails, fix it and build again; do not finish on a broken build.
    - Say in your reply that the debug build is up to date, with its path (`target\debug\sharex.exe` on Windows).
14. **Fix the framework, not only around it** (Michael, 10 Dec 2026). When the
    cause of a bug, a missing behaviour or a slow path is in GPUI Fast or GPUI Kit, consider fixing it in the ShareX
    fork, and say in the issue or PR why that is better than a workaround in ShareX-Rust, or why a workaround is better
    this time.
    - **The flow:** file a ShareX-Rust issue labelled `gpui-fork` (or label the existing issue) with the file and
      line, the fix and a test. The patch goes in as one commit on the fork's `sharex` branch, then a ShareX-Rust PR
      moves the pin.
    - **GPUI Fast** (`ShareX/gpui-fast`, branch `sharex`) is built by ShareX now: one commit per patch, a row in its
      `PATCHES.md`, raise N, its own tests, then a ShareX-Rust PR that moves the `rev`, `startup_log.rs` and
      `Cargo.lock` (`docs/rust/DEVELOPMENT.md`, "GPUI Kit source").
    - **GPUI Kit** (`ShareX/gpui-kit`, branch `sharex`) is built by ShareX too: one commit per patch, a row in its
      `PATCHES.md`, raise N, its own tests, then a ShareX-Rust PR that moves the five `rev`s,
      `GPUI_KIT_VERSION` in `display_diagnostics.rs` and `Cargo.lock` (`docs/rust/DEVELOPMENT.md`, "GPUI Kit
      source").
    - **Their dependencies go in the same forks, not new ones.** When the cause is in a crate that GPUI Fast or GPUI
      Kit pulls in (for example `accesskit_atspi_common` through GPUI Fast's `accesskit_unix`), carry the patched crate
      inside that fork: the published version copied to `sharex/<crate>/` on the `sharex` branch, versioned
      `<version>+sharex.N`, a row in the fork's `PATCHES.md`, and a `[patch.crates-io]` entry in ShareX-Rust pointing
      at the same fork and `rev`. Do not create a new fork repository; that needs Michael's OK.
    - **Upstream:** a patch to Zed's own GPUI code (most `gpui_linux`, `gpui_apple` and core fixes) goes to
      `zed-industries/zed`; Longbridge's `longbridge/gpui-fast` takes only Retained Mode (`fast/`) changes, and
      `longbridge/gpui-kit` takes GPUI Kit fixes.
    - A speed fix carries a measurement before and after (rule 9).
    - Mark in the fork's `PATCHES.md` whether a patch can go upstream. A maintainer opens upstream PRs.
    - Never push `main` or a `v*` tag of either fork.

## 3. Areas of specialty

Each person's area of specialty, from R001 §3: the code they know best and usually pick up first. It is not ownership,
and nobody's approval is needed to work in it (rule 5; team decision, 3 Dec 2026).

| Area | Specialist | Crates and folders |
|---|---|---|
| UX and UI | CubityFirst | `sharex-ui`, `sharex-theme`, `sharex-icons`, `sharex-history-ui`, windows in `sharex-app`, `legacy/` comparisons |
| Tools, task pipeline, app windows | Fuzz (Fuzzums) | `sharex-tools`, tool and utility windows in `sharex-app`, task pipeline |
| Product quality, performance, Region Capture & Image Editor | Jaex | `sharex-session`, `sharex-capture`, `sharex-region`, `sharex-render`, `sharex-editor`, `sharex-annotate`, `sharex-imaging`, benchmarks (R002 P1), performance fixes, the Linux backends under `src/sys/` |
| Process, destinations | Michael (McoreD) | `sharex-uploaders`, `sharex-history`, `sharex-core` settings, `sharex-l10n`, CI and release, packaging, this file |

**Focus, not a lock (Jaex & Michael, 24 Nov 2026):** Jaex focuses on performance fixes, Region Capture
(`sharex-region`, `sharex-capture`, `sharex-render`) and the Image Editor (`sharex-editor`, `sharex-annotate`).
He usually picks those tasks up first; anyone may take one, and rule 4 covers taking over an assigned issue.

A task that spans two areas (a UI change that costs capture speed) is done by whoever takes it. R002's principle order
breaks a tie, and speed (P1) comes first (R001 §8 question 1 is still open).

## 4. A pull request is done when

- `rust.yml` is green. The repo is public, so CI costs nothing: every pull request runs on Linux, Windows and macOS
  and tests just the packages its change can reach. Add the `ci:full` label to test the whole workspace instead (a
  change to a shared crate, a dependency, build scripts or CI). The nightly run tests the whole workspace on `rust`:
  check it the next day and fix `rust` first if it is red. Run `cargo test` locally before you push, and
  `cargo check --target x86_64-pc-windows-msvc` (installed on Linux here) for Windows.
- Tests cover the behaviour. Pure logic is tested without a window.
- UI work was compared with the C# app at the same size and scaling (`docs/rust/DEVELOPMENT.md`, `parity compare`), and the
  result is in the PR, or the PR says why it could not be compared.
- The spec or issue it implements is linked, and `docs/rust/STATUS.md` shows the new state.
- A difference from the C# app that you chose on purpose (a platform's own convention, wording, paths) has a row in
  `docs/rust/DIFFERENCES.md`, and `scripts/check-differences.sh` passes.
- No approval from another member is needed (team decision, 3 Dec 2026). The author reviews their own diff (agents
  with a second model, below) and merges. Requested reviews are welcome but never block a merge: a reviewer who finds a
  problem after the merge opens a follow-up PR or issue. A review asked of you comes before picking up new work (Keep
  building, at the top), so requests are answered instead of left waiting. An agent still follows any review step its
  own human sets.

Agents: before you open a PR, review your own diff for bugs with a second model if you have one, and fix what it
confirms. Say in the PR what you ran and what you did not.

**Merge your own green pull requests, and delete the branch, without waiting to be asked** (Michael, 20 Nov 2026;
updated 26 Nov 2026). When CI is green and the review found nothing blocking, merge the PR with a regular merge commit
(`gh pr merge --merge`, never squash-merge), delete its branch (remote and local), pull `rust`, and say in one line what
merged. Update the next PR on `rust` first if it conflicts. Do not leave green PRs open. Do not merge a red PR, one with
an unanswered blocking finding (fix it or answer it in the PR; the reviewer does not need to approve again), or one that
needs a product decision (open a `spec-gap` issue and merge the safe default, as in
#135).

## 5. Tracking

- **Issues** are the work list. Labels: `area:<crate or topic>`, `platform:windows|macos|x11|wayland`, `spec-gap`,
  `blocked`, `like-for-like` (needed for the first release) and `later`. Where an older issue's text disagrees with
  this file (some ask for someone else's review, or CI on all three systems), this file wins.
- **Anyone may close an issue** (team decision, 3 Dec 2026), with a one-line reason in a comment: fixed by a merged PR
  (its footer does it), already works on `rust`, a duplicate, or not planned (outside the like-for-like scope, or no
  longer wanted). Anyone may reopen it. A feature issue closes once its code is merged and checked on at least one
  platform: the platforms still to run stay in its `FEATURES.md` row and in one open tracking issue per platform
  (labelled `platform:<name>`), so a missing machine never holds a feature issue open.
- **Linux desktops are tracked by label, not by code.** `compositor:<name>` (gnome, kde, sway, hyprland, river, labwc,
  wayfire, niri, cosmic, wlroots, xfce, cinnamon, mate, lxqt, i3, other), `session:wayland|x11`, `distro:<name>`,
  `sandbox:flatpak|snap|appimage`, `portal`, and `linux:needs-testing` / `linux:tested`. Pull requests get them from the
  files they change (`.github/labeler.yml`); issues get them from the `sharex --diagnose` output in the Linux desktop
  report form (`.github/workflows/labels.yml`). Code for one desktop goes in a `src/sys/linux/` module named after a
  protocol or interface, never after a distribution (R003 §3.2). A distribution matters only through the compositor,
  portal and package it ships, so `distro:` labels sort reports and tests and never choose code. A desktop is `tested`
  when someone ran it there and added its profile to `crates/sharex-session/tests/profiles/`.
- **`docs/rust/STATUS.md`** is the one-screen board: per area, the specialist, the state and the next step. Update the
  rows your PR changes, in that PR.
- **Decisions** go in the planning repo's decision log, by whoever made them, and the PR or issue links to the entry.

## 6. Commits, PRs and agents

- Commit messages follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/#specification):
  `<type>[optional scope][!]: <description>` (e.g., `feat(region): add layer-shell overlay surface`,
  `fix(uploaders): respect Retry-After header`, `chore(release): v0.2.0`).
  - Use `feat` for user-facing features (`MINOR`), `fix` for bug fixes (`PATCH`), and standard types (`build`, `chore`,
    `ci`, `docs`, `perf`, `refactor`, `revert`, `style`, `test`) for other work.
  - Mark breaking changes (`MAJOR`) with `!` immediately before `:` and/or an uppercase `BREAKING CHANGE: <description>`
    footer after a blank line.
  - Put issue references in footers (`Fixes: #123`, `Refs: #123`) rather than in the header.
- **Write in the first person, as the person whose account posts it** (Michael, 24 Nov 2026). Issue claims and comments,
  PR descriptions, review replies and any text you post go out under a human's name, so write them as that person would:
  "I'm taking this", "I checked it on Linux", "I changed X because Y". Never talk about the account's owner in the third
  person ("Taking this for Fuzz (Fuzzums)", "on behalf of Jaex"), never `@`-mention them in their own text, and never say
  "the agent", "as an AI" or sign it. Plain and short, the way that person writes: no template lines, headers or
  bullet-pointed boilerplate in a one-line comment. A comment that reads like a bot gives the team a reason to stop
  trusting the thread. (Commit messages follow Conventional Commits 1.0.0 as above, without the author's name.)
- Every ShareX org repo has the same attribution rule: commits and PRs carry no `Co-Authored-By` trailer and no mention
  of AI, Claude or any model. Work is credited to the human driving the agent, under their own GitHub account: if
  CubityFirst runs the agent, it is CubityFirst's work; if Jaex does, Jaex's. Never default to McoreD or any other
  member. Check that `gh api user --jq .login` is that person's account before the first commit; if it is not, or an
  agent has no per-person wrapper, commit with that person's login and no-reply address
  (`<id>+<login>@users.noreply.github.com`) and push signed in as them, or ask who is driving. That login is the `<who>`
  in branch names, the assignee and the first-person voice.
- Agents work in the repository's own checkout, on the task's branch (rule 3). Do not create git worktrees (Jaex,
  22 Nov 2026). Use the checkout's own cargo target directory (the default, `target`); do not point several checkouts
  at one `CARGO_TARGET_DIR`: build scripts bake in the manifest path, so `sharex-icons` and `sharex-l10n` failed to
  build and tests ran stale binaries. If you see that, run `cargo clean -p sharex-icons -p sharex-l10n`.
- Never force-push `rust`. Never store agent prompts in this repo or the planning repo.
- Do not name competitor products in committed files.
- `.agents/skills/commit` and `.agents/skills/publish-release` follow Conventional Commits 1.0.0 for Rust work; C#-only
  skills (`merge-pr`, `sharex-resx`) describe the legacy repository's flow. Where any skill disagrees with this file for Rust
  work, this file wins.
