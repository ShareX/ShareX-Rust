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
| D006 | Integration page | linux | The C# app runs on Windows only: the Integration page's first card is titled "Windows", its option reads "Run ShareX when Windows starts" and an entry turned off outside ShareX reads "Startup has been disabled in Task Manager". | Outside Windows the card is titled "System", the option reads "Run ShareX when you log in" and an entry the desktop turned off reads "Startup has been disabled in the system settings". Windows keeps the original texts. | The original texts name Windows and Task Manager, which are wrong on Linux and macOS. Issue #405. | #28 | the_option_takes_clicks_only_while_sharex_owns_the_state |
| D007 | Start with the system | linux | No Linux build; on Windows the option creates `ShareX.lnk` in the Startup folder. | The option writes `~/.config/autostart/ShareX.desktop`, starting this executable (`$APPIMAGE` in an AppImage) with `-silent`; `Hidden=true` or `X-GNOME-Autostart-enabled=false` count as turned off by the user. In Flatpak and Snap the option is disabled. | XDG autostart is how a Linux desktop starts programs at login. Issue #405. | #28 | an_entry_the_desktop_turned_off_is_disabled_by_the_user |
| D008 | Start with the system | macos | No macOS build; on Windows the option creates `ShareX.lnk` in the Startup folder. | The option writes the launch agent `~/Library/LaunchAgents/com.getsharex.ShareX.plist`, starting this executable with `-silent` at login (`RunAtLoad`). | A launch agent works for an unsigned executable as well as a bundle; a login item (`SMAppService`) needs a signed bundle. Issue #405. | #28 | the_launch_agent_starts_sharex_silently_at_login |

## Untested differences

None yet. A difference with no test pins nothing, so it is listed here with the reason until its test exists.
