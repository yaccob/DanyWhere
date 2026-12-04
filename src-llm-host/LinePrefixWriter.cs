using System.Text;

namespace DanyWhere.LlmHost;

/// <summary>Writes every line to <paramref name="inner"/> with <paramref name="prefix"/> in front. Thread-safe: a line is never split.</summary>
internal sealed class LinePrefixWriter(TextWriter inner, string prefix) : TextWriter
{
    private readonly Lock _lock = new();
    private bool _atLineStart = true;

    public override Encoding Encoding => inner.Encoding;

    public override void Write(char value) => Write(new ReadOnlySpan<char>(in value));

    public override void Write(char[] buffer, int index, int count) => Write(buffer.AsSpan(index, count));

    public override void Write(string? value) => Write(value.AsSpan());

    public override void Write(ReadOnlySpan<char> buffer)
    {
        lock (_lock)
        {
            Append(buffer);
        }
    }

    public override void WriteLine(string? value)
    {
        lock (_lock)
        {
            Append(value.AsSpan());
            Append(CoreNewLine);
        }
    }

    public override void WriteLine()
    {
        lock (_lock)
        {
            Append(CoreNewLine);
        }
    }

    public override void Flush() => inner.Flush();

    private void Append(ReadOnlySpan<char> text)
    {
        while (!text.IsEmpty)
        {
            if (_atLineStart)
            {
                inner.Write(prefix);
                _atLineStart = false;
            }

            int end = text.IndexOf('\n');
            if (end < 0)
            {
                inner.Write(text);
                break;
            }

            inner.Write(text[..(end + 1)]);
            _atLineStart = true;
            text = text[(end + 1)..];
        }

        inner.Flush();
    }
}
