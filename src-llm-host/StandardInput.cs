namespace DanyWhere.LlmHost;

/// <summary>Standard input as the parent's lifeline (<c>--exit-on-stdin-eof</c>): the pipe closes when the parent process is gone.</summary>
internal static class StandardInput
{
    /// <summary>Runs <paramref name="closed"/> on a background thread once standard input reaches its end (or cannot be read).</summary>
    public static void WhenClosed(Action closed)
    {
        var watcher = new Thread(() =>
        {
            try
            {
                using var input = Console.OpenStandardInput();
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
