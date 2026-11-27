// Runs the C# Background remover service (legacy/ShareX.Tools/Tools/BackgroundRemover) on an image, as the reference
// for the Rust port. Usage: BgRef <model.onnx> <image> <out.png> [Auto|GPU|CPU]
using ShareX.Tools;
using SkiaSharp;

using SKBitmap source = SKBitmap.Decode(args[1]);
FileInfo file = new(args[0]);
BackgroundRemovalModel model = new() { FilePath = file.FullName, FileName = file.Name, FileSize = file.Length };
BackgroundRemovalDevice device = args.Length > 3 ? Enum.Parse<BackgroundRemovalDevice>(args[3]) : BackgroundRemovalDevice.CPU;
using BackgroundRemovalService service = new();
service.RemoveBackground(source, model, device).Image.Dispose();
BackgroundRemovalResult result = service.RemoveBackground(source, model, device);
Console.WriteLine($"{result.ExecutionDevice}: setup {result.SessionSetupMilliseconds} ms, pre {result.PreprocessingMilliseconds} ms, inference {result.InferenceMilliseconds} ms, post {result.PostprocessingMilliseconds} ms");
using SKImage image = SKImage.FromBitmap(result.Image);
using SKData png = image.Encode(SKEncodedImageFormat.Png, 100);
File.WriteAllBytes(args[2], png.ToArray());
result.Image.Dispose();
