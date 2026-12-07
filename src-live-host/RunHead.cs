using System.Text.Json;

namespace DanyWhere.LiveHost;

/// <summary>
/// What a run of a whole recording ('R') asks for beside its number: the object before the samples. Every field may be left out,
/// and a field this helper doesn't know is passed over, so that an app and a helper of different ages still understand each other.
/// </summary>
internal sealed record RunHead
{
    /// <summary>The language spoken, as the model names it, or <see langword="null"/> to leave it to the model.</summary>
    public string? Language { get; init; }

    /// <summary>The word lists' terms, the most important first, for a model that takes them as a prompt; empty without any.</summary>
    public IReadOnlyList<string> Vocabulary { get; init; } = [];

    /// <summary>Translate the speech into English instead of transcribing it.</summary>
    public bool Translate { get; init; }

    /// <summary>Decode again what looks failed (repetitive or unlikely text), as whisper.cpp does out of the box.</summary>
    public bool Retry { get; init; }

    /// <summary>Reads the fields of <paramref name="request"/>, the run's JSON object.</summary>
    public static RunHead Read(JsonElement request)
    {
        string? language = request.TryGetProperty("language", out var named) ? named.GetString() : null;
        return new RunHead { Language = string.IsNullOrEmpty(language) ? null : language };
    }
}
