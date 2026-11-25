# Deliberate differences from the C# Avalonia app

This is the list of things the Rust app does differently from the C# Avalonia app on purpose. A difference counts when
it is ours to decide (a platform's own convention, wording, paths, behaviour) and we chose it knowing what the C# app
does. A bug or a missing feature is not a difference: those go in `docs/rust/FEATURES.md` and the issue list.

- One row per difference. The pull request that introduces a difference adds its row. The pull request that removes the
  difference removes the row.
- The Test column names a test function that pins the Rust behaviour, either `crate::module::test_name` or just
  `test_name`. `scripts/check-differences.sh` fails when a row has an empty cell, a repeated ID, or a test that does not
  exist.
- Platform is one of `all`, `windows`, `linux`, `macos`, `wayland`, `x11`.

| ID | Area | Platform | C# behaviour | Rust behaviour | Why | PR | Test |
| --- | --- | --- | --- | --- | --- | --- | --- |
| D001 | Start screen | linux | The startup option reads "Run ShareX when Windows starts" on every platform. | The option reads "Run ShareX when you log in" everywhere except Windows, which keeps the original text. | The original text names Windows, which is wrong on Linux and macOS. | #349 | the_startup_option_names_windows_only_on_windows |
| D002 | Upload proxy | windows | The automatic proxy method reads the Windows system proxy (and the macOS one on macOS). | The automatic method reads only the proxy environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, either case). The Windows and macOS system proxy settings are not read. | Reading them needs per-platform code. Recorded as a gap in issue #136. | 41340db03 | proxy_settings_automatic_environment_variables_by_scheme |
| D003 | Upload proxy | all | An https or socks proxy URL is passed to the HTTP stack. | An `https://` or `socks://` proxy URL is refused with a logged warning and the upload goes direct. | The HTTP client speaks http proxies only, so refusing is better than failing every request. Issue #136 tracks it. | 41340db03 | client_proxy_rejects_what_it_cannot_use |
| D004 | Custom uploaders | all | `SettingsBase.Save` writes `null` for a key that was absent on load. | A key that was absent in the input JSON stays absent on save. Keys that were `null` stay `null`. | C# reads a missing key and `null` the same, and keeping them absent avoids churn on files that omit them. | #387 | missing_keys_stay_missing_on_save |
| D005 | Paths | all | A special folder token that .NET cannot resolve on this system (for example `%CommonDocuments%` on Linux) is replaced with an empty string. | The token stays as literal text, so a wrong path is visible instead of silently pointing somewhere else. | Linux and macOS have no equivalent for many Windows folders, and an empty replacement turns `%CommonDocuments%/ShareX` into `/ShareX`. | #362 | a_token_no_resolver_knows_stays_literal |
| D006 | Integration | windows | `.sxcu` and `.sxie` are registered to the running executable at every start unless portable, including with `-sandbox` and in development builds. | The startup registration is also skipped with `-sandbox` and in debug builds. | `-sandbox` promises to write nothing, and a debug build runs from a build folder that may be deleted, so registering would take the file types over from an installed ShareX. | #29 | startup_registers_only_sxcu_and_not_when_portable_sandboxed_or_a_debug_build |

## Untested differences

A difference with no test pins nothing, so it is listed here with the reason until its test exists.

- Main window tasks for screen readers (all platforms, #309). C#: the list view's tasks reach UI Automation oldest first, the reverse of the screen; the thumbnail view nests a `List` per row; each `TaskTile` has text, image and progress bar children and no invoke action; the focus moves onto the tile itself. Rust: both views give one `List` in screen order (newest first) under a focusable `Pane` that holds the keyboard focus, the focused task is AccessKit's active descendant, the items have no children, and a screen reader's activate is a click on the task. Why: screen order is what a reader expects, and the rest is how GPUI Kit's tree works (one focus handle per view, nodes only for elements with a role, `on_click` adds the click action). Untested because pinning the tree needs GPUI's test support, a crate feature the workspace doesn't enable; the C# comparison is in the pull request.
