using System.Text.Json.Nodes;
using ShareX.PixelEditor.Core;
using static PixelEditorRef.Golden;

namespace PixelEditorRef;

/// <summary>PE-04 part 2: frames, their timing, tags, frame and cel operations and the playback sequences.</summary>
public static class FrameScenarios
{
    /// <summary>The sprite dump plus the total duration and the tag at each frame.</summary>
    public static JsonObject Dump(Sprite sprite)
    {
        JsonObject dump = DocumentScenarios.Dump(sprite);
        dump["total_duration"] = sprite.TotalDuration;
        dump["tag_at"] = new JsonArray([.. Enumerable.Range(-1, sprite.Frames.Count + 2).Select(f => (JsonNode?)sprite.TagAt(f)?.Name)]);
        return dump;
    }

    /// <summary>
    /// 6x4, six frames with durations 100..600. Layer "Body" has a cel in every frame, frames 1 and 2 linked; layer "Hat"
    /// (in group "Props") has cels in frames 0, 3 and 5; layer "Empty" has none. Tags: Walk 0..2, Jump 2..4 (ping-pong,
    /// repeat 2), Idle 5..5 (reverse), Long 0..5.
    /// </summary>
    public static Sprite FrameSprite(Rng rng)
    {
        Sprite sprite = new(6, 4) { Title = "Frames" };
        GroupLayer root = new();
        PixelLayer body = new() { Name = "Body" };
        CelImage shared = new(rng.Buffer(6, 4));
        for (int f = 0; f < 6; f++) body.Cels.Add(f is 1 or 2 ? new Cel(shared) { Opacity = 200 + f } : new Cel(new CelImage(rng.Buffer(6, 4))));
        body.Parent = root;
        root.Children.Add(body);
        GroupLayer props = new() { Name = "Props" };
        PixelLayer hat = new() { Name = "Hat", Opacity = 180 };
        for (int f = 0; f < 6; f++) hat.Cels.Add(f is 0 or 3 or 5 ? new Cel(new CelImage(rng.Buffer(6, 4))) : null);
        hat.Parent = props;
        props.Children.Add(hat);
        props.Parent = root;
        root.Children.Add(props);
        PixelLayer empty = new() { Name = "Empty" };
        empty.Parent = root;
        root.Children.Add(empty);
        List<FrameInfo> frames = [.. Enumerable.Range(1, 6).Select(i => new FrameInfo { Duration = i * 100 })];
        List<Tag> tags =
        [
            new() { Name = "Walk", From = 0, To = 2 },
            new() { Name = "Jump", From = 2, To = 4, Direction = TagDirection.PingPong, Repeat = 2, Color = 0xFFAA2200 },
            new() { Name = "Idle", From = 5, To = 5, Direction = TagDirection.Reverse },
            new() { Name = "Long", From = 0, To = 5, Direction = TagDirection.PingPongReverse },
        ];
        sprite.Adopt(root, frames, tags);
        sprite.History.Initialize("Open");
        return sprite;
    }

    private static PixelLayer Layer(Sprite sprite, string name) => (PixelLayer)sprite.AllLayers.First(l => l.Name == name);

    private static void Paint(Sprite sprite, PixelLayer layer, int frame, Rng rng)
    {
        PixelBuffer target = sprite.GetWritable(layer, frame);
        for (int i = 0; i < 3; i++) target[rng.Int(sprite.Width), rng.Int(sprite.Height)] = rng.Color() | 0xFF000000;
    }

    public static Golden FrameChecks()
    {
        Golden g = new("frames");
        Rng rng = new(7);

        Sprite s = FrameSprite(rng);
        g.Add("start", Dump(s));

        // Insert: an empty frame takes the duration of the frame before it; a copy shares the pixels until painted; a linked
        // copy shares the image.
        s.InsertFrame(2);
        g.Add("insert_empty", Dump(s));
        s.InsertFrame(0);
        g.Add("insert_empty_first", Dump(s));
        s.InsertFrame(99, 2);
        g.Add("insert_copy_end", Dump(s));
        s.InsertFrame(-4, 4, true);
        g.Add("insert_linked_first", Dump(s));
        Paint(s, Layer(s, "Body"), 0, rng);
        g.Add("insert_linked_painted", Dump(s));
        Paint(s, Layer(s, "Body"), s.Frames.Count - 1, rng);
        g.Add("insert_copy_painted", Dump(s));
        s.History.Push("Insert");

        // Remove: tags shrink, move or go; the active frame moves to the first frame after the removed ones.
        Sprite r = FrameSprite(rng);
        r.SetActiveFrame(4);
        r.RemoveFrames(1, 2);
        g.Add("remove_middle", Dump(r));
        r.RemoveFrames(3, 99);
        g.Add("remove_to_end", Dump(r));
        r.RemoveFrames(-2, 0);
        g.Add("remove_first", Dump(r));
        Sprite all = FrameSprite(rng);
        all.RemoveFrames(0, 5);
        g.Add("remove_all", Dump(all));
        Paint(all, Layer(all, "Body"), 0, rng);
        int before = all.Version;
        all.RemoveFrames(0, 0);
        g.Add("remove_last_one", Dump(all));
        g.Add("remove_last_one_touched", new JsonArray(all.Version - before));
        Sprite tagged = FrameSprite(rng);
        tagged.RemoveFrames(2, 2);
        g.Add("remove_tag_edges", Dump(tagged));
        tagged.RemoveFrames(4, 4);
        g.Add("remove_single_frame_tag", Dump(tagged));

        // Move a block of frames; the range follows it.
        Sprite m = FrameSprite(rng);
        m.MoveFrames(1, 2, 3);
        g.Add("move_right", Dump(m));
        m.MoveFrames(3, 5, 0);
        g.Add("move_left", Dump(m));
        m.MoveFrames(0, 1, 50);
        g.Add("move_past_end", Dump(m));
        int version = m.Version;
        m.MoveFrames(2, 3, 2);
        g.Add("move_in_place_untouched", new JsonArray(m.Version == version));

        Sprite v = FrameSprite(rng);
        v.ReverseFrames(1, 4);
        g.Add("reverse", Dump(v));
        v.ReverseFrames(0, 5);
        g.Add("reverse_all", Dump(v));

        // Copy frames: new frames with their durations, cels sharing pixels until painted.
        Sprite c = FrameSprite(rng);
        SpriteOps.CopyFrames(c, 1, 3, 5);
        g.Add("copy_frames", Dump(c));
        SpriteOps.CopyFrames(c, 0, 0, 99);
        g.Add("copy_frames_end", Dump(c));
        SpriteOps.CopyFrames(c, 4, 5, -3);
        g.Add("copy_frames_start", Dump(c));
        Paint(c, Layer(c, "Body"), 0, rng);
        g.Add("copy_frames_painted", Dump(c));

        // Move and copy cels between frames and layers; cels past the end are dropped.
        Sprite mc = FrameSprite(rng);
        SpriteOps.MoveCels(mc, Layer(mc, "Body"), 0, 2, Layer(mc, "Hat"), 2, false);
        g.Add("move_cels", Dump(mc));
        SpriteOps.MoveCels(mc, Layer(mc, "Hat"), 3, 5, Layer(mc, "Empty"), 4, true);
        g.Add("copy_cels_past_end", Dump(mc));
        SpriteOps.MoveCels(mc, Layer(mc, "Body"), 3, 4, Layer(mc, "Body"), 4, false);
        g.Add("move_cels_overlapping", Dump(mc));
        SpriteOps.MoveCels(mc, Layer(mc, "Empty"), 4, 5, Layer(mc, "Body"), -1, true);
        g.Add("copy_cels_before_start", Dump(mc));
        Paint(mc, Layer(mc, "Empty"), 5, rng);
        g.Add("copied_cel_painted", Dump(mc));

        // Link and unlink.
        Sprite l = FrameSprite(rng);
        SpriteOps.Link(l, Layer(l, "Hat"), 1, 4);
        g.Add("link", Dump(l));
        Paint(l, Layer(l, "Hat"), 2, rng);
        g.Add("link_painted", Dump(l));
        SpriteOps.Link(l, Layer(l, "Empty"), 0, 5);
        g.Add("link_nothing", Dump(l));
        SpriteOps.Unlink(l, Layer(l, "Hat"), 3);
        Paint(l, Layer(l, "Hat"), 3, rng);
        g.Add("unlink_painted", Dump(l));
        SpriteOps.Unlink(l, Layer(l, "Empty"), 0);
        g.Add("unlink_nothing", Dump(l));

        // Playback sequences.
        JsonObject sequences = [];
        foreach (TagDirection direction in Enum.GetValues<TagDirection>())
        {
            sequences[$"{direction}_2_5"] = Ints(SpriteOps.FrameSequence(2, 5, direction));
            sequences[$"{direction}_3_3"] = Ints(SpriteOps.FrameSequence(3, 3, direction));
            sequences[$"{direction}_3_4"] = Ints(SpriteOps.FrameSequence(3, 4, direction));
        }
        g.Add("frame_sequence", sequences);
        Sprite p = FrameSprite(rng);
        g.Add("animation_sequence", Ints(SpriteOps.AnimationSequence(p)));
        JsonArray playback = [];
        for (int f = 0; f < 6; f++)
        {
            p.SetActiveFrame(f);
            playback.Add(Ints(SpriteOps.PlaybackSequence(p, true)));
        }
        playback.Add(Ints(SpriteOps.PlaybackSequence(p, false)));
        g.Add("playback_sequence", playback);
        p.Tags.Clear();
        p.Tags.Add(new Tag { Name = "Over", From = 4, To = 9, Repeat = 3 });
        p.Tags.Add(new Tag { Name = "Back", From = 1, To = 2, Direction = TagDirection.Reverse });
        p.Tags.Add(new Tag { Name = "Same bounds", From = 1, To = 2, Direction = TagDirection.PingPong, Repeat = 2 });
        p.Tags.Add(new Tag { Name = "Inside", From = 1, To = 1, Repeat = 2 });
        p.Tags.Add(new Tag { Name = "Broken", From = 3, To = 2 });
        g.Add("animation_sequence_odd_tags", Ints(SpriteOps.AnimationSequence(p)));
        p.SetActiveFrame(4);
        g.Add("playback_sequence_past_end", Ints(SpriteOps.PlaybackSequence(p, true)));

        // Undo across frame operations restores frames, cels, links and tags.
        Sprite u = FrameSprite(rng);
        u.InsertFrame(1, 1, true);
        u.History.Push("New Frame");
        u.RemoveFrames(3, 4);
        u.History.Push("Delete Frames");
        SpriteOps.CopyFrames(u, 0, 1, 2);
        u.History.Push("Copy Frames");
        u.History.Undo();
        u.History.Undo();
        g.Add("undo_frames", Dump(u));
        u.History.Redo();
        g.Add("redo_frames", Dump(u));
        return g;
    }
}
