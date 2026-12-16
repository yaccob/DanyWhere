using System.Text;

namespace DanyWhere.LlmHost;

/// <summary>
/// Standard input, which DanyWhere holds open while it runs: the first line is the key of this start (never an argument, an
/// environment variable or a file, since every account on the computer can read a program's arguments), and the pipe's end after
/// it means the parent is gone (<c>--exit-on-stdin-eof</c>).
/// </summary>
internal static class StandardInput
{
    /// <summary>The longest key line read; DanyWhere's keys are 64 hex digits.</summary>
    public const int MaxKeyBytes = 1024;

    /// <summary>
    /// Reads the key from <paramref name="input"/>: its first line, without the line end (<c>\n</c> or <c>\r\n</c>) and the white space
    /// around it, read byte by byte so that nothing after the line is taken from the stream. Null when the line is empty, longer than
    /// <see cref="MaxKeyBytes"/>, or not ended before the input closes (a missing line, a closed input).
    /// </summary>
    public static string? ReadKey(Stream input)
    {
        var line = new List<byte>();
        while (true)
        {
            int next;
            try
            {
                next = input.ReadByte();
            }
            catch (IOException)
            {
                return null;
            }

            if (next < 0)
            {
                return null;
            }

            if (next == '\n')
            {
                break;
            }

            if (line.Count >= MaxKeyBytes)
            {
                return null;
            }

            line.Add((byte)next);
        }

        string key = Encoding.UTF8.GetString(line.ToArray()).Trim();
        return key.Length > 0 ? key : null;
    }

    /// <summary>Runs <paramref name="closed"/> on a background thread once <paramref name="input"/> reaches its end (or cannot be read).</summary>
    public static void WhenClosed(Stream input, Action closed)
    {
        var watcher = new Thread(() =>
        {
            try
            {
                var buffer = new byte[256];
                while (input.Read(buffer, 0, buffer.Length) > 0)
                {
                }
            }
            catch (IOException)
            {
            }

            closed();
        })
        {
            IsBackground = true,
            Name = "stdin watcher",
        };
        watcher.Start();
    }
}
