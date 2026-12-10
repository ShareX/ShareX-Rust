# ShareX 22.5 settings files

The three settings files as ShareX 22.5 (`legacy/`) writes them, read by `tests/it/csharp_22_5_roundtrip.rs` to
prove a 22.5 user's settings reach the Rust app whole.

| Folder | What it holds |
|---|---|
| `main` | Every serialised member of `ApplicationConfig`, `HotkeysConfig` and `UploadersConfig` set, recursively, to a value that is not its default: text `x_<path>`, numbers, flipped booleans, each enum's last value, two-flag combinations, colours with alpha, two-item lists and dictionaries, one of each image effect type, three hotkeys with their own task settings. |
| `nullstr`, `nullcoll`, `nullobj` | The same, with every text member, every list, or every nested object `null`, as Json.NET writes a member with no value. |
| `dpapifail` | `UploadersConfig.json` as 22.5's own `SettingsBase` saves it after it could not decrypt the `[JsonEncrypt]` members (a profile from another computer or Windows user): each of them `null`. |

The values are made up; none is a real account, password or token. `UploadersConfig.json` in `main` is written
without encryption, so it reads the same on every computer (22.5 itself encrypts the `[JsonEncrypt]` members with
DPAPI on Windows; `generator` also writes that file, not kept here, as it decrypts only for the user who made it).

## Making them again

`generator/` fills the classes by reflection and writes them with `SettingsBase`'s own (private) `SaveToStream`, so
the JSON is exactly what 22.5 writes. It runs on Windows against a build of the legacy app:

```powershell
dotnet build legacy/ShareX/ShareX.csproj -c Debug -o $env:TEMP\cs225
dotnet build crates/sharex-uploaders/tests/fixtures/csharp-22.5/generator -o $env:TEMP\cs225gen -p:ShareXBin=$env:TEMP\cs225
Copy-Item $env:TEMP\cs225\* $env:TEMP\cs225gen -Recurse -Force
& $env:TEMP\cs225gen\spgen.exe gen $env:TEMP\cs225out
```

Then copy the five folders above from `$env:TEMP\cs225out` over these ones. `spgen reload <input folder> <Rust output
folder>` reads files Rust saved back with 22.5's loader settings, to check that 22.5 can still read them.
