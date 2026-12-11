# The image of the desktop check for Linux (scripts/ci/desktop-check-linux.sh): a distribution with a compositor that
# needs no screen, a sound server and the DanyWhere package under test: an rpm, installed the way README.md tells a
# user, or an AppImage, unpacked. The build's context is a folder that holds the package and
# scripts/ci/desktop-check-linux-install.sh, which puts it into the image, and nothing else.
#
# What the tools are for:
#   sway, Xwayland        the compositor (headless backend, software rendering) and X11 for the x11 variant
#   grim                  pictures of the screen
#   PulseAudio            the virtual microphone the recording is played into
#   dbus-daemon           the session bus the app and the sound server expect
#   Mesa, the Vulkan loader   software rendering for the compositor and WebKit; no graphics card is there
#   Python                the clock with milliseconds and the copy of History
# `which` is left out on purpose: a fresh Fedora has none, and the app must find its tools without it.
ARG BASE=fedora:44
FROM ${BASE}

RUN dnf -y install --setopt=install_weak_deps=False \
        sway grim xorg-x11-server-Xwayland dbus-daemon \
        mesa-dri-drivers mesa-libEGL mesa-libgbm vulkan-loader mesa-vulkan-drivers \
        gsettings-desktop-schemas python3 procps-ng findutils \
    && dnf clean all

# PulseAudio itself where the distribution still has it; else PipeWire in its place.
RUN dnf -y install --setopt=install_weak_deps=False pulseaudio pulseaudio-utils \
    || dnf -y install --setopt=install_weak_deps=False pipewire pipewire-pulseaudio wireplumber pulseaudio-utils; \
    dnf clean all

COPY . /package/
RUN bash /package/desktop-check-linux-install.sh /package && dnf clean all
