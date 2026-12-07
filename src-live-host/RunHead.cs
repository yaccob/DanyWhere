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

    /// <summary>
    /// Reads the fields of <paramref name="request"/>, the run's JSON object. A field that is left out or null asks for nothing.
    /// A field of the wrong kind is refused (<see cref="InvalidDataException"/>) instead of the run going on without it: a word
    /// list dropped without a word would only show as names spelled wrong.
    /// </summary>
    public static RunHead Read(JsonElement request)
    {
        string? language = Field(request, "language") is JsonElement named
            ? named.ValueKind == JsonValueKind.String ? named.GetString() : throw Wrong("language", "a text")
            : null;
        var vocabulary = new List<string>();
        if (Field(request, "vocabulary") is JsonElement terms)
        {
            if (terms.ValueKind != JsonValueKind.Array)
            {
                throw Wrong("vocabulary", "a list of texts");
            }

            foreach (var term in terms.EnumerateArray())
            {
                vocabulary.Add(term.ValueKind == JsonValueKind.String ? term.GetString()! : throw Wrong("vocabulary", "a list of texts"));
            }
        }

        return new RunHead
        {
            Language = string.IsNullOrEmpty(language) ? null : language,
            Vocabulary = vocabulary,
            Translate = Flag(request, "translate"),
            Retry = Flag(request, "retry"),
        };
    }

    /// <summary>The field <paramref name="name"/> of <paramref name="request"/>, unless it is left out or null.</summary>
    private static JsonElement? Field(JsonElement request, string name)
        => request.TryGetProperty(name, out var value) && value.ValueKind != JsonValueKind.Null ? value : null;

    private static bool Flag(JsonElement request, string name)
        => Field(request, name) is JsonElement value
            && value.ValueKind switch
            {
                JsonValueKind.True => true,
                JsonValueKind.False => false,
                _ => throw Wrong(name, "true or false"),
            };

    private static InvalidDataException Wrong(string name, string expected)
        => new($"run whose \"{name}\" is not {expected}");
}
