namespace DanyWhere.LiveHost;

/// <summary>
/// The last of the pieces a recording's text came in, for the app: where the model says it begins tells whether anybody spoke then.
/// Whisper writes a sentence of its own ("Vielen Dank.", "Thank you.") for a moment of quiet that is left after the last word of a
/// recording longer than one window; the app hears the recording's loudness there and drops it (made_up_ending.rs in danywhere-core).
/// </summary>
/// <param name="Text">What the piece says, as the model wrote it.</param>
/// <param name="StartMs">Where it begins, in milliseconds from the beginning of the recording.</param>
internal readonly record struct LastPiece(string Text, long StartMs)
{
    /// <summary>The last of <paramref name="pieces"/> that says something, or <see langword="null"/> when fewer than two do: a text of
    /// one piece has none before it.</summary>
    /// <param name="pieces">Every piece in order: where its part of the recording begins, where it begins in that part, and its text.</param>
    public static LastPiece? Of(IEnumerable<(TimeSpan Part, TimeSpan Start, string Text)> pieces)
    {
        var said = pieces.Where(piece => !string.IsNullOrWhiteSpace(piece.Text)).ToList();
        if (said.Count < 2)
        {
            return null;
        }

        var (part, start, text) = said[^1];
        return new LastPiece(text, Math.Max(0, (long)Math.Round((part + start).TotalMilliseconds)));
    }
}
