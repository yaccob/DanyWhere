// A program whose whole content is a WebView2, as the new Teams and the new Outlook are: WebProbe.exe <address>.
using System;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

class WebProbe : Form
{
    [STAThread]
    static void Main(string[] args)
    {
        Application.Run(new WebProbe(args[0]));
    }

    WebProbe(string address)
    {
        Text = "Web probe";
        Width = 1000; Height = 700; StartPosition = FormStartPosition.Manual; Left = 0; Top = 0;
        var view = new WebView2 { Dock = DockStyle.Fill };
        Controls.Add(view);
        Load += async (s, e) =>
        {
            var folder = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "webprobe-" + Guid.NewGuid().ToString("N"));
            await view.EnsureCoreWebView2Async(await CoreWebView2Environment.CreateAsync(null, folder));
            view.CoreWebView2.Navigate(address);
            view.Focus();
        };
    }
}
