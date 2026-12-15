using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which part of a recording Whisper hears with the word lists (<see cref="PromptedStart"/>).</summary>
public sealed class PromptedStartTests
{
    private const int Rate = 16000;
    private const string Words = "DanyWhere, Kubernetes";

    /// <summary>A tone as speech, with digital silence in the given pauses (seconds).</summary>
    private static float[] Recording(double seconds, params (double From, double To)[] pauses)
    {
        var samples = new float[(int)(seconds * Rate)];
        for (int i = 0; i < samples.Length; i++)
        {
            double at = (double)i / Rate;
            samples[i] = pauses.Any(p => at >= p.From && at < p.To) ? 0 : 0.1f * MathF.Sin(i * 0.2f);
        }

        return samples;
    }

    private static (double From, double To, string? Prompt)[] Parts(float[] samples, string? prompt)
        => [.. PromptedStart.Parts(samples, Rate, prompt).Select(part =>
        {
            var (offset, length) = part.Samples.GetOffsetAndLength(samples.Length);
            return ((double)offset / Rate, (double)(offset + length) / Rate, part.Prompt);
        })];

    [Fact]
    public void Only_the_start_of_a_long_recording_is_decoded_with_the_word_lists()
    {
        var parts = Parts(Recording(120, (9.8, 10.2), (24.8, 25.2), (50, 51)), Words);
        Assert.Equal(2, parts.Length);
        Assert.Equal((0, Words), (parts[0].From, parts[0].Prompt));
        Assert.Equal((120, null), (parts[1].To, parts[1].Prompt));
        Assert.Equal(parts[0].To, parts[1].From);
    }

    [Fact]
    public void The_start_ends_in_the_middle_of_a_pause()
    {
        var parts = Parts(Recording(120, (9.8, 10.2), (24.8, 25.2), (50, 51)), Words);
        Assert.InRange(parts[0].To, 24.95, 25.05);
    }

    [Fact]
    public void The_start_fits_in_one_window_of_Whisper_also_without_a_pause()
    {
        // Nothing to cut at: a tone from end to end. The start must not be so short either that the rest of its window is lost on
        // the words' spelling.
        var parts = Parts(Recording(300), Words);
        Assert.Equal(2, parts.Length);
        Assert.InRange(parts[0].To, 15, 30);
    }

    [Fact]
    public void The_rest_is_never_a_scrap()
    {
        // A scrap of speech of its own is what Whisper makes sentences up for.
        foreach (double seconds in new[] { 30.1, 31, 35, 45 })
        {
            var parts = Parts(Recording(seconds, (28, 29)), Words);
            Assert.Equal(2, parts.Length);
            Assert.True(parts[1].To - parts[1].From >= 5, $"{seconds} s: a rest of {parts[1].To - parts[1].From} s");
        }
    }

    [Fact]
    public void A_recording_of_one_window_keeps_the_word_lists()
    {
        foreach (double seconds in new[] { 0.5, 12, 30 })
        {
            Assert.Equal([(0, seconds, Words)], Parts(Recording(seconds, (10, 11)), Words));
        }
    }

    [Fact]
    public void Without_word_lists_a_long_recording_stays_whole()
        => Assert.Equal([(0, 120, null)], Parts(Recording(120, (24.8, 25.2)), null));

    [Fact]
    public void Two_texts_are_joined_with_a_space()
        => Assert.Equal("Dear team, the numbers are in.", PromptedStart.Join([" Dear team, ", "the numbers are in. "]));

    [Fact]
    public void Texts_in_a_script_without_spaces_are_joined_without_one()
        => Assert.Equal("会議は明日です。資料を送ってください。", PromptedStart.Join(["会議は明日です。", "資料を送ってください。"]));

    [Fact]
    public void A_part_without_text_leaves_no_space_behind()
        => Assert.Equal("Dear team.", PromptedStart.Join(["", "Dear team.", "  "]));
}
