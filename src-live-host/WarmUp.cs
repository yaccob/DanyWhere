namespace DanyWhere.LiveHost;

/// <summary>Whether a load runs a second of silence through a recognizer before it says that the model is loaded.</summary>
internal static class WarmUp
{
    /// <summary>
    /// On a graphics card always: the first run compiles the model's kernels there. On the CPU there is nothing to compile, and a
    /// second of silence is over in a fifth of a second, unless the model is Whisper, whose encoder takes a window of 30 s whatever it
    /// is given: there the silence costs as much as a dictation (13 s of 13 s on a slow computer with Whisper Large v3 Turbo).
    /// </summary>
    /// <param name="provider">The provider the model is loaded on.</param>
    /// <param name="whisper">Whether the model is Whisper (<see cref="WhisperDecoding"/>).</param>
    public static bool Worth(string provider, bool whisper) => provider != "cpu" || !whisper;
}
