using Xunit;

namespace DanyWhere.LiveHost.Tests;

/// <summary>Which piece of a text the app is told of, and where it begins (<see cref="LastPiece"/>).</summary>
public sealed class LastPieceTests
{
    private static LastPiece? Of(params (double Part, double Start, string Text)[] pieces)
        => LastPiece.Of(pieces.Select(piece => (TimeSpan.FromSeconds(piece.Part), TimeSpan.FromSeconds(piece.Start), piece.Text)));

    [Fact]
    public void The_last_of_several_pieces_is_told_with_where_it_begins()
        => Assert.Equal(new LastPiece(" Vielen Dank.", 60000), Of((0, 0, "Bis morgen."), (0, 58.82, " Vielen Dank."), (0, 60, " Vielen Dank.")));

    [Fact]
    public void A_piece_of_the_second_part_begins_that_much_later()
    {
        // With word lists a long recording is decoded in two parts (PromptedStart), each with times of its own.
        Assert.Equal(new LastPiece("Vielen Dank.", 60000), Of((0, 0, "Bis morgen."), (24.5, 35.5, "Vielen Dank.")));
    }

    [Fact]
    public void A_text_of_one_piece_has_none()
    {
        Assert.Null(Of());
        Assert.Null(Of((0, 0, "Vielen Dank.")));
    }

    [Fact]
    public void Pieces_that_say_nothing_do_not_count()
    {
        Assert.Null(Of((0, 0, " "), (0, 3, "Vielen Dank.")));
        Assert.Equal(new LastPiece("Vielen Dank.", 3000), Of((0, 0, "Bis morgen."), (0, 3, "Vielen Dank."), (0, 4, "")));
    }
}
