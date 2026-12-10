#!/usr/bin/env bash
# Puts the DanyWhere package under test into the image of the desktop check for Linux
# (scripts/ci/desktop-check-linux.Containerfile), so that /usr/bin/danywhere starts it.
#
#   desktop-check-linux-install.sh <folder>
#
# The folder is the build's context as scripts/ci/desktop-check-linux.sh fills it: this script and exactly one
# package, an .rpm or an .AppImage.
#
#   rpm       installed with dnf, the way README.md tells a user; what it depends on comes with it.
#   AppImage  nothing installs an AppImage, and it declares no dependencies. The image gets the libraries of a desktop
#             that an AppImage takes from the system (DESKTOP_LIBRARIES below) and nothing of what the rpm would pull
#             in: WebKitGTK, the layer shell and OpenBLAS the AppImage has to bring itself. It is copied, made
#             executable and unpacked (a container has no FUSE), and /usr/bin/danywhere becomes a launcher that sets
#             what an AppImage's runtime sets (APPIMAGE, APPDIR) and becomes the AppImage's AppRun. It has to become
#             it, not start it: the check signals the process it started, and that process must be the app.
#
# Exit code 0 when /usr/bin/danywhere is there, 1 when the package could not be put into the image, 2 on wrong use.
#
# Environment, for the test (scripts/ci/desktop-check-linux.test.ts):
#   DESKTOP_CHECK_ROOT  a folder in the place of /, for what this script writes itself
set -u

usage() {
  echo "usage: $0 <folder with one .rpm or one .AppImage>" >&2
  exit 2
}
fail() {
  echo "ERROR: $*" >&2
  exit 1
}

[ $# -eq 1 ] && [ -d "$1" ] || usage
folder=$1
root=${DESKTOP_CHECK_ROOT:-}
program="$root/usr/bin/danywhere"

packages=()
while IFS= read -r file; do
  packages+=("$file")
done < <(find "$folder" -maxdepth 1 -type f \( -name '*.rpm' -o -name '*.AppImage' \) | sort)
if [ "${#packages[@]}" -ne 1 ]; then
  echo "error: $folder must hold exactly one .rpm or .AppImage, and holds ${#packages[@]}" >&2
  exit 2
fi
package=${packages[0]}
name=$(basename "$package")

# What an AppImage takes from the system: the libraries of a desktop, which no AppImage brings. The list is what
# DanyWhere's AppImage was seen to take from the bare images of nine distributions.
DESKTOP_LIBRARIES="libEGL.so.1 libGL.so.1 libX11-xcb.so.1 libX11.so.6 libasound.so.2 libdrm.so.2 libexpat.so.1
  libfontconfig.so.1 libfreetype.so.6 libfribidi.so.0 libgbm.so.1 libharfbuzz.so.0 libvulkan.so.1
  libwayland-client.so.0 libxcb.so.1 libcom_err.so.2 libgpg-error.so.0"

case "$package" in
  *.rpm)
    dnf -y install "$package" || fail "$name could not be installed with dnf"
    rpm -q dany-where || fail "$name is installed, and rpm knows no package dany-where"
    ;;
  *.AppImage)
    capabilities=()
    for library in $DESKTOP_LIBRARIES; do
      capabilities+=("$library()(64bit)")
    done
    dnf -y install --setopt=install_weak_deps=False "${capabilities[@]}" ||
      fail "the libraries of a desktop could not be installed with dnf"
    home="$root/opt/danywhere-appimage"
    appdir="$home/squashfs-root"
    rm -rf "$home"
    { mkdir -p "$home" "$root/usr/bin" && cp "$package" "$home/$name" && chmod +x "$home/$name"; } ||
      fail "$name could not be copied to $home"
    (cd "$home" && "./$name" --appimage-extract > /dev/null) || fail "$name could not be unpacked"
    [ -x "$appdir/AppRun" ] || fail "$name unpacked without an AppRun"
    echo "$name unpacked to $appdir: an AppImage is not installed"
    # By name and size, what the AppImage brings for the screen: an AppImage built another way shows here.
    for library in "$appdir"/usr/lib/libgtk-3.so* "$appdir"/usr/lib/libgdk-3.so* \
      "$appdir"/usr/lib/libwebkit2gtk-4.1.so* "$appdir"/usr/lib/libjavascriptcoregtk-4.1.so* \
      "$appdir"/usr/lib/libgtk-layer-shell.so* "$appdir"/usr/lib/libwayland-*.so* "$appdir"/usr/lib/libglib-2.0.so*; do
      [ -e "$library" ] || continue
      echo "  it brings $(basename "$library"), $(wc -c < "$library" | tr -d ' ') bytes"
    done
    cat > "$program" << LAUNCHER
#!/bin/sh
# DanyWhere's AppImage, unpacked: what an AppImage's runtime sets, then its AppRun in this process's place.
export APPIMAGE="$home/$name"
export APPDIR="$appdir"
exec "\$APPDIR/AppRun" "\$@"
LAUNCHER
    chmod +x "$program"
    ;;
esac

[ -x "$program" ] || fail "$name is in the image, but there is no program at /usr/bin/danywhere"
ls -l "$program"
