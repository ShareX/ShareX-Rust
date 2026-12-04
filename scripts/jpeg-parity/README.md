# JPEG parity fixtures

`crates/sharex-tools/src/image_converter/jpeg.rs` writes JPEG as Skia's encoder does through libjpeg-turbo, byte for
byte. This console app writes the files its `files_match_skias_byte_for_byte` test compares against: a fixed pattern
(flat palette cells, hard edges and noise, drawn the same way by the test's `pattern`) encoded by SkiaSharp 3.119.4, the
version the C# app ships, at several sizes, qualities and subsamplings.

```sh
dotnet run -c Release --project scripts/jpeg-parity -- crates/sharex-tools/tests/fixtures/jpeg
```

Change `Pattern` here and `pattern` in the test together. Needs the .NET 9 SDK or later; runs on Windows (the
`SkiaSharp.NativeAssets.Win32` package).
