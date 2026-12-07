namespace DanyWhere.LiveHost;

/// <summary>The word lists' terms as the text that conditions a prompted decoder (Whisper).</summary>
internal static class VocabularyPrompt
{
    /// <summary>
    /// How many tokens of a prompt Whisper's decoder keeps: half of its text context of 448, less the token that opens the prompt.
    /// Sharplight keeps the last so many tokens of a longer prompt, which would drop a list's first terms.
    /// </summary>
    public const int WhisperBudget = 223;

    /// <summary>
    /// The prompt for <paramref name="terms"/>, or <see langword="null"/> when there is none.
    /// </summary>
    /// <param name="terms">The terms, the most important first.</param>
    /// <param name="budget">The most tokens the prompt may have.</param>
    /// <param name="tokens">How many tokens the recognizer makes of a text.</param>
    public static string? Fit(IReadOnlyList<string> terms, int budget, Func<string, int> tokens)
        => null;
}
