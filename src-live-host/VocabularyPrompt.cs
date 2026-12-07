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
    /// The prompt for <paramref name="terms"/>: the terms joined with ", ", as many from the front of the list as fit
    /// <paramref name="budget"/>; <see langword="null"/> when there is no term or not even the first fits.
    /// <para>
    /// A list that is too long loses its last terms, as in transcribe.cpp (whisper_generic_prompt_ids), which DanyWhere's word
    /// lists are ordered for: the list switched on for the topic at hand comes first. The first term that doesn't fit ends the
    /// list; no later, shorter one takes its place.
    /// </para>
    /// </summary>
    /// <param name="terms">The terms, the most important first; empty ones are left out, blanks around one are dropped.</param>
    /// <param name="budget">The most tokens the prompt may have.</param>
    /// <param name="tokens">How many tokens the recognizer makes of a text. It is asked about the prompt with the space before
    /// it that the recognizer encodes it with.</param>
    public static string? Fit(IReadOnlyList<string> terms, int budget, Func<string, int> tokens)
    {
        string? prompt = null;
        foreach (string term in terms)
        {
            string trimmed = term.Trim();
            if (trimmed.Length == 0)
            {
                continue;
            }

            string longer = prompt is null ? trimmed : prompt + ", " + trimmed;
            if (tokens(" " + longer) > budget)
            {
                break;
            }

            prompt = longer;
        }

        return prompt;
    }
}
