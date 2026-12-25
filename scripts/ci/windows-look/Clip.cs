// A program that copies like another one: Clip.exe <plain|conceal|ole> <text>. "quiet" copies nothing: a window that
// draws its text itself and gives UI Automation none of it. It keeps its window, and so stays the
// clipboard's owner. "conceal" marks the copy as password managers do; "ole" hands out a data object whose text is
// made only when somebody reads it, as Word and Excel do. Renamed, it stands in for the program of that name.
using System;
using System.IO;
using System.Text;
using System.Windows.Forms;

class Clip : Form
{
    [STAThread]
    static void Main(string[] args)
    {
        Application.Run(new Clip(args[0], args[1]));
    }

    Clip(string way, string text)
    {
        Text = "Clip " + way;
        Width = 320; Height = 120; StartPosition = FormStartPosition.Manual; Left = 680; Top = 560;
        ShowInTaskbar = true;
        Shown += (s, e) =>
        {
            if (way == "quiet") { Text = "Quiet window"; Paint += (o, p) => p.Graphics.DrawString(text, Font, System.Drawing.Brushes.Black, 20, 20); Invalidate(); return; }
            if (way == "plain") { Clipboard.SetText(text, TextDataFormat.UnicodeText); }
            else if (way == "ole") { Clipboard.SetDataObject(new Late(text), false); }
            else
            {
                var data = new DataObject();
                data.SetData(DataFormats.UnicodeText, text);
                data.SetData("ExcludeClipboardContentFromMonitorProcessing", new MemoryStream(new byte[4]));
                data.SetData("CanIncludeInClipboardHistory", new MemoryStream(new byte[4]));
                data.SetData("CanUploadToCloudClipboard", new MemoryStream(new byte[4]));
                Clipboard.SetDataObject(data, true);
            }
            Text = "Clip done";
        };
    }

    class Late : IDataObject
    {
        readonly string text;
        public Late(string text) { this.text = text; }
        bool Knows(string format) { return format == DataFormats.UnicodeText || format == DataFormats.Text; }
        public object GetData(string format, bool convert) { return Knows(format) ? text : null; }
        public object GetData(string format) { return GetData(format, true); }
        public object GetData(Type format) { return format == typeof(string) ? text : null; }
        public bool GetDataPresent(string format, bool convert) { return Knows(format); }
        public bool GetDataPresent(string format) { return Knows(format); }
        public bool GetDataPresent(Type format) { return format == typeof(string); }
        public string[] GetFormats(bool convert) { return new[] { DataFormats.UnicodeText, DataFormats.Text }; }
        public string[] GetFormats() { return GetFormats(true); }
        public void SetData(string format, bool convert, object data) { }
        public void SetData(string format, object data) { }
        public void SetData(Type format, object data) { }
        public void SetData(object data) { }
    }
}
