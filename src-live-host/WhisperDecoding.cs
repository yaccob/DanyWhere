using System.Text.RegularExpressions;

namespace DanyWhere.LiveHost;

/// <summary>
/// How the helper has Sharplight decode Whisper. As Sharplight comes (0.6.0-alpha.1721), Whisper loses passages of short recordings
/// and adds sentences nobody said; with the three settings here it writes the text transcribe.cpp writes: the same words in 1373 of
/// 1383 short recordings in 18 languages, in 1050 without them (sidecar note
/// qa/2026-12-15_0338_auftrag-whisper-umweg-fuer-kurze-aufnahmen-messen.md).
/// <list type="number">
/// <item><see cref="Timestamps"/>: Whisper's timestamp tokens, which a recording longer than 30 s is decoded with anyway. Without them a
/// sentence in the middle of a shorter one goes missing now and then.</item>
/// <item>SPEECH_COMPACT_SILENCE=0: no shortening of pauses before the model hears the recording. Sharplight takes quiet speech (below
/// -50 dBFS, or less than 12 dB above the quietest moment) for a pause and cuts it out.</item>
/// <item>SPEECH_CONTINUE_END=0: no decoding on where sound follows the end of the text. Whisper makes up an ending there, "Thank you." or
/// "ご視聴ありがとうございました".</item>
/// </list>
/// <para>
/// The last two are switches Sharplight has for diagnosis and promises nothing about: a newer version may drop one, and nothing would
/// say so. scripts/ci/live-host-whisper-check.py notices it by recordings that each need one of the three; run it with every new
/// Sharplight in sharplight.lock.
/// </para>
/// </summary>
/// <param name="Timestamps">Whether a run asks for timestamp tokens.</param>
/// <param name="Switches">Sharplight's feature toggles to set before the recognizer is built. They hold for the whole process and are read
/// once; the app keeps one model per process.</param>
internal sealed partial record WhisperDecoding(bool Timestamps, IReadOnlyDictionary<string, string> Switches)
{
    /// <summary>
    /// How many times its compressed size a window's text may have before it counts as a loop and is decoded again, for a run that asks
    /// for second tries.
    /// <para>
    /// Whisper's own limit is 2.4. transcribe.cpp measures the numbers of the tokens by it, as Hugging Face transformers do, Sharplight the
    /// text, which compresses far better: a sentence said three times in one window is over it there, and second tries at rising
    /// temperatures take its place, which leave speech out: of 27 recordings of a sentence said again and again for 90 s, 26 lost some of
    /// it with Whisper Small at 2.4, and no more than with transcribe.cpp from 7 on. Such a sentence comes to 3 to 7. A loop that fills
    /// the window comes to more than 9, and at 10 one of a whole sentence, made up in noise, was kept.
    /// </para>
    /// </summary>
    public const double LoopRatio = 8;

    /// <summary>
    /// Whether Whisper got caught in a loop in <paramref name="text"/>: a piece of 2 to 40 characters ten times in a row. A window that
    /// loops only at its end is under <see cref="LoopRatio"/> ("the agreements of the past 200.00.00.00…", a hundred times): the ordinary
    /// text before it compresses like any other. Nobody says so short a piece so often, and no recording we measured that people
    /// repeat themselves in has one.
    /// </summary>
    public static bool Loops(string text) => ShortPieceTenTimes().IsMatch(text);

    [GeneratedRegex(@"(.{2,40}?)\1{9}", RegexOptions.Singleline)]
    private static partial Regex ShortPieceTenTimes();

    /// <summary>Every other model: decoded as Sharplight comes, without timestamps.</summary>
    private static readonly WhisperDecoding s_others = new(false, new Dictionary<string, string>());

    private static readonly WhisperDecoding s_whisper = new(true,
        new Dictionary<string, string> { ["SPEECH_COMPACT_SILENCE"] = "0", ["SPEECH_CONTINUE_END"] = "0" });

    /// <summary>How to decode a model whose decoder has <paramref name="decoder"/> as its metadata.</summary>
    /// <param name="decoder">The decoder's metadata, or <see langword="null"/> for a model without such a component.</param>
    /// <param name="timestampToken">The key that names a decoder's first timestamp token. Whisper's decoder has one; Canary's, which has the
    /// same architecture for Sharplight, hasn't.</param>
    public static WhisperDecoding For(IReadOnlyDictionary<string, object>? decoder, string timestampToken)
        => decoder?.ContainsKey(timestampToken) == true ? s_whisper : s_others;
}
