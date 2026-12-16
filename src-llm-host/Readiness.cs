using System.Security.Cryptography;
using System.Text;

namespace DanyWhere.LlmHost;

/// <summary>
/// How DanyWhere knows that the helper it started is ready, and that it is this helper: the helper takes a free port itself
/// (<c>--listen http://127.0.0.1:0</c>) and names it in one line on standard output (<see cref="PortLine"/>), which only the process
/// DanyWhere started can write; there it answers <see cref="Path"/> with 200 only to a request that carries the key from standard
/// input as its bearer token (<see cref="Admits"/>). It listens only once the model is loaded. DanyWhere's side is
/// <c>danywhere_llm::helper</c> (<c>READY_PATH</c>, <c>PORT_LINE</c>).
/// </summary>
internal static class Readiness
{
    /// <summary>The readiness question.</summary>
    public const string Path = "/danywhere/ready";

    /// <summary>How the line on standard output begins that names the port; the port follows.</summary>
    public const string PortLinePrefix = "danywhere-llm-host port ";

    /// <summary>
    /// The line that names the port of the first of <paramref name="urls"/> (the addresses the server listens on once started) that
    /// has one; null when none has.
    /// </summary>
    public static string? PortLine(IEnumerable<string> urls)
    {
        foreach (string url in urls)
        {
            if (Uri.TryCreate(url, UriKind.Absolute, out var uri) && uri.Port > 0)
            {
                return $"{PortLinePrefix}{uri.Port}";
            }
        }

        return null;
    }

    /// <summary>Whether <paramref name="authorization"/>, a request's Authorization header, carries <paramref name="key"/> as its bearer token.</summary>
    public static bool Admits(string? authorization, string key)
    {
        const string Bearer = "Bearer ";
        if (string.IsNullOrEmpty(key) || authorization is null || !authorization.StartsWith(Bearer, StringComparison.Ordinal))
        {
            return false;
        }

        byte[] given = Encoding.UTF8.GetBytes(authorization[Bearer.Length..]);
        byte[] wanted = Encoding.UTF8.GetBytes(key);
        return CryptographicOperations.FixedTimeEquals(given, wanted);
    }
}
