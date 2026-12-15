using System.Text.RegularExpressions;

namespace DanyWhere.LiveHost;

/// <summary>
/// How a recording with word lists is parted for Whisper, so that only its start is decoded with them.
/// <para>
/// Whisper decodes a recording in windows of 30 s, and Sharplight (0.6.0-alpha.1721) prompts every window with the word lists. From
/// the second window on, which may begin in the middle of a sentence, the model then skips speech now and then, or writes the word lists
/// in its place: 7 of 24 ordinary English recordings of 48 s to 5 min lost a passage with Whisper Small, none without word lists.
/// transcribe.cpp, whisper.cpp and the original Whisper prompt the first window alone. Sharplight has no option for that, so the
/// recording goes to it in two parts: a start that fits in one window, cut at a pause, with the word lists, and all the rest without
/// (sidecar note qa/2026-12-15_1141_auftrag-whisper-verliert-text-in-langen-diktaten.md).
/// </para>
/// </summary>
internal static partial class PromptedStart
{
    /// <summary>The longest start, in seconds: Whisper's window.</summary>
    private const double Longest = 30;

    /// <summary>The shortest start, in seconds: the later the cut, the more speech the word lists are there for.</summary>
    private const double Shortest = 15;

    /// <summary>The shortest rest, in seconds: Whisper makes sentences up for a scrap of speech.</summary>
    private const double ShortestRest = 5;

    /// <summary>The step, in seconds, in which the recording's loudness is looked at.</summary>
    private const double Step = 0.02;

    /// <summary>How many steps are looked at together, 0.3 s: longer than the silence inside a word.</summary>
    private const int Together = 15;

    /// <summary>How much louder than its quietest moment a pause may get, as a factor of the amplitude (6 dB).</summary>
    private const double Pause = 2;

    /// <summary>The parts of a recording, in order, each with the prompt it is decoded with.</summary>
    /// <param name="samples">The recording.</param>
    /// <param name="sampleRate">Its samples per second.</param>
    /// <param name="prompt">The word lists as a prompt, or <see langword="null"/> without any.</param>
    public static IReadOnlyList<(Range Samples, string? Prompt)> Parts(ReadOnlySpan<float> samples, int sampleRate, string? prompt)
    {
        if (prompt is null || samples.Length <= Longest * sampleRate)
        {
            return [(.., prompt)];
        }

        int end = End(samples, sampleRate);
        return [(..end, prompt), (end.., null)];
    }

    /// <summary>The texts of the parts as one: a space between two, unless either side is in a script that has none, as DanyWhere joins
    /// its own pieces (join_transcripts in danywhere-audio).</summary>
    public static string Join(IEnumerable<string> texts)
    {
        string joined = string.Empty;
        foreach (string part in texts)
        {
            string text = part.Trim();
            if (text.Length == 0)
            {
                continue;
            }

            bool space = joined.Length > 0 && !Unspaced().IsMatch(joined.AsSpan(joined.Length - 1)) && !Unspaced().IsMatch(text.AsSpan(0, 1));
            joined += space ? " " + text : text;
        }

        return joined;
    }

    /// <summary>Where the start ends: in the middle of the quietest pause that leaves both parts long enough.</summary>
    private static int End(ReadOnlySpan<float> samples, int sampleRate)
    {
        int step = (int)(Step * sampleRate);
        int from = (int)(Shortest * sampleRate);
        int to = (int)Math.Min(Longest * sampleRate, samples.Length - (ShortestRest * sampleRate));
        var levels = new double[(to - from) / step];
        for (int i = 0; i < levels.Length; i++)
        {
            double sum = 0;
            foreach (float sample in samples.Slice(from + (i * step), step))
            {
                sum += sample * sample;
            }

            levels[i] = Math.Sqrt(sum / step);
        }

        // The loudest step of each 0.3 s: one that begins or ends in speech is no pause, however quiet the rest of it is.
        int quietest = 0;
        double quiet = double.PositiveInfinity;
        for (int i = 0; i + Together <= levels.Length; i++)
        {
            double loudest = levels.AsSpan(i, Together).ToArray().Max();
            if (loudest <= quiet)
            {
                (quietest, quiet) = (i, loudest);
            }
        }

        // All of that pause, and its middle.
        double limit = quiet * Pause;
        int first = quietest;
        int last = quietest + Together - 1;
        while (first > 0 && levels[first - 1] <= limit)
        {
            first--;
        }

        while (last + 1 < levels.Length && levels[last + 1] <= limit)
        {
            last++;
        }

        return from + ((first + last + 1) * step / 2);
    }

    /// <summary>A character of a script that is written without spaces.</summary>
    [GeneratedRegex(@"[\p{IsCJKUnifiedIdeographs}\p{IsCJKUnifiedIdeographsExtensionA}\p{IsHiragana}\p{IsKatakana}\p{IsBopomofo}\p{IsThai}\p{IsLao}\p{IsKhmer}\p{IsMyanmar}\u3000-\u303f\uff00-\uffef]")]
    private static partial Regex Unspaced();
}
