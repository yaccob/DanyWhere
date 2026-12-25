"""Fetches and builds what the look needs beside the app: tools.py <folder> [clip,webprobe,keepass,vscode]. Each part
that fails is left out and said so; collect.py then notes its steps as not looked at."""

import glob
import json
import os
import platform
import subprocess
import sys
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ARM = platform.machine().lower() in ("arm64", "aarch64") or os.environ.get("RUNNER_ARCH") == "ARM64"


def fetch(url, target, agent="Mozilla/5.0"):
    request = urllib.request.Request(url, headers={"User-Agent": agent})
    with urllib.request.urlopen(request, timeout=300) as answer, open(target, "wb") as written:
        while True:
            part = answer.read(1 << 20)
            if not part:
                break
            written.write(part)
    print(f"fetched {url} -> {os.path.getsize(target)} bytes", flush=True)
    return target


def unpack(package, folder):
    # tar unpacks a zip on Windows and is much faster than Python for VS Code's thousands of files.
    os.makedirs(folder, exist_ok=True)
    tar = os.path.expandvars(r"%SystemRoot%\System32\tar.exe")
    subprocess.run([tar, "-xf", package, "-C", folder], check=True)


def vscode(folder):
    arch = "win32-arm64-archive" if ARM else "win32-x64-archive"
    unpack(fetch(f"https://update.code.visualstudio.com/latest/{arch}/stable", os.path.join(folder, "vscode.zip")),
           os.path.join(folder, "vscode"))


def keepass(folder):
    package = os.path.join(folder, "keepass.zip")
    fetch("https://downloads.sourceforge.net/project/keepass/KeePass%202.x/2.58/KeePass-2.58.zip", package,
          agent="curl/8.7.1")  # SourceForge answers a browser's name with 403
    unpack(package, os.path.join(folder, "keepass"))
    # Its first start asks whether it may look for updates.
    with open(os.path.join(folder, "keepass", "KeePass.config.xml"), "w", encoding="utf-8") as config:
        config.write("<?xml version=\"1.0\" encoding=\"utf-8\"?><Configuration><Application><Start><CheckForUpdate>false"
                     "</CheckForUpdate><CheckForUpdateConfigured>true</CheckForUpdateConfigured></Start></Application>"
                     "</Configuration>")
    subprocess.run([sys.executable, "-m", "pip", "install", "--quiet", "pykeepass"], check=True)
    made = os.path.join(folder, "probe.kdbx")
    subprocess.run([sys.executable, "-c", (
        "import sys, pykeepass\n"
        "base = pykeepass.create_database(sys.argv[1], password='look')\n"
        "base.add_entry(base.root_group, 'Probe entry', 'probe-user', 'not-a-real-password-1')\n"
        "base.save()"), made], check=True)


def compiler():
    found = glob.glob(os.path.expandvars(r"%SystemRoot%\Microsoft.NET\Framework64\v4*\csc.exe"))
    found += glob.glob(os.path.expandvars(r"%SystemRoot%\Microsoft.NET\Framework*\v4*\csc.exe"))
    return found[0]


def clip(folder):
    target = os.path.join(folder, "Clip.exe")
    subprocess.run([compiler(), "/nologo", "/target:winexe", f"/out:{target}", "/r:System.Windows.Forms.dll", "/r:System.Drawing.dll",
                    os.path.join(HERE, "Clip.cs")], check=True)


def webprobe(folder):
    index = "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/"
    with urllib.request.urlopen(index + "index.json", timeout=60) as answer:
        version = [v for v in json.load(answer)["versions"] if "-" not in v][-1]
    package = fetch(f"{index}{version}/microsoft.web.webview2.{version}.nupkg", os.path.join(folder, "webview2.zip"))
    place = os.path.join(folder, "webprobe")
    os.makedirs(place, exist_ok=True)
    with zipfile.ZipFile(package) as held:
        names = held.namelist()
        wanted = [n for n in names if n.startswith("lib/net4") and n.endswith(
            ("Microsoft.Web.WebView2.Core.dll", "Microsoft.Web.WebView2.WinForms.dll"))]
        wanted.append(f"runtimes/{'win-arm64' if ARM else 'win-x64'}/native/WebView2Loader.dll")
        for name in wanted:
            with open(os.path.join(place, name.rsplit("/", 1)[-1]), "wb") as target:
                target.write(held.read(name))
    subprocess.run([compiler(), "/nologo", "/target:winexe", f"/out:{os.path.join(place, 'WebProbe.exe')}",
                    "/r:System.Windows.Forms.dll", "/r:System.Drawing.dll",
                    "/r:" + os.path.join(place, "Microsoft.Web.WebView2.Core.dll"),
                    "/r:" + os.path.join(place, "Microsoft.Web.WebView2.WinForms.dll"),
                    os.path.join(HERE, "WebProbe.cs")], check=True)


def main():
    folder = os.path.abspath(sys.argv[1])
    os.makedirs(folder, exist_ok=True)
    subprocess.run([sys.executable, "-m", "pip", "install", "--quiet", "websocket-client", "comtypes"], check=True)
    only = sys.argv[2].split(",") if len(sys.argv) > 2 and sys.argv[2] else None
    for part in (clip, webprobe, keepass, vscode):
        if only and part.__name__ not in only:
            continue
        try:
            part(folder)
            print(f"TOOL {part.__name__}: there", flush=True)
        except Exception as error:  # the look goes on without it
            print(f"TOOL {part.__name__}: MISSING, {error!r}", flush=True)


if __name__ == "__main__":
    main()
