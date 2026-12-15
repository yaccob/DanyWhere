using System.Text.Json;

namespace DanyWhere.LiveHost;

/// <summary>
/// What a load ('L') asks for: the model's file, the provider, whether the live path is warmed up, and the update interval of
/// the model's streams. Every field but the model may be left out or null, and a field this helper doesn't know is passed over,
/// so that an app and a helper of different ages still understand each other.
/// </summary>
internal sealed record LoadHead
{
    /// <summary>The model's file.</summary>
    public required string Model { get; init; }

    /// <summary>"auto" (this system's GPU, else the CPU) or a provider's name.</summary>
    public string Provider { get; init; } = "auto";

    /// <summary>Warm the live path up too; without the field it is.</summary>
    public bool Live { get; init; } = true;

    /// <summary>The update interval of this model's streams in ms, for its live path's warm-up and every stream until the next
    /// load; <see langword="null"/> for the one the process was started with (--update-ms).</summary>
    public double? UpdateMs { get; init; }

    /// <summary>
    /// Reads the fields of <paramref name="request"/>, the load's JSON object. A field of the wrong kind is refused
    /// (<see cref="InvalidDataException"/>), as a run's (<see cref="RunHead"/>): a stream at another interval than asked for
    /// would only show as words lost at the seams of its chunks.
    /// </summary>
    public static LoadHead Read(JsonElement request)
    {
        string model = Field(request, "model") is JsonElement named && named.ValueKind == JsonValueKind.String
            && !string.IsNullOrEmpty(named.GetString())
            ? named.GetString()!
            : throw new InvalidDataException("load without a model");
        string provider = Field(request, "provider") is JsonElement chosen
            ? chosen.ValueKind == JsonValueKind.String ? chosen.GetString()! : throw Wrong("provider", "a text")
            : "auto";
        bool live = Field(request, "live") is not JsonElement warm
            || warm.ValueKind switch
            {
                JsonValueKind.True => true,
                JsonValueKind.False => false,
                _ => throw Wrong("live", "true or false"),
            };
        double? updateMs = Field(request, "update_ms") is JsonElement interval
            ? interval.ValueKind == JsonValueKind.Number && interval.TryGetDouble(out double ms) && double.IsFinite(ms) && ms > 0
                ? ms
                : throw Wrong("update_ms", "a positive number")
            : null;
        return new LoadHead
        {
            Model = model,
            Provider = provider,
            Live = live,
            UpdateMs = updateMs,
        };
    }

    /// <summary>The field <paramref name="name"/> of <paramref name="request"/>, unless it is left out or null.</summary>
    private static JsonElement? Field(JsonElement request, string name)
        => request.TryGetProperty(name, out var value) && value.ValueKind != JsonValueKind.Null ? value : null;

    private static InvalidDataException Wrong(string name, string expected)
        => new($"load whose \"{name}\" is not {expected}");
}
