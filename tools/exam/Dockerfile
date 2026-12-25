# The computer of the exam: a small desktop with a real browser and an office. docker build -t joki-exam - < tools/exam/Dockerfile
FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    ca-certificates curl file g++ make cmake pkg-config libssl-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev \
    libpipewire-0.3-dev libasound2-dev libgtk-layer-shell-dev xvfb xauth x11-utils x11-xserver-utils xclip imagemagick dbus-x11 at-spi2-core \
    gnome-keyring xfwm4 xfconf mousepad fonts-noto-core pulseaudio python3-gi gir1.2-gtk-3.0 libxkbcommon-x11-0 libxcursor1 libxi6 ffmpeg \
    libespeak-ng1 espeak-ng sox xdotool wmctrl python3 thunar libreoffice-calc libreoffice-gtk3 fonts-noto-color-emoji fonts-noto-cjk gir1.2-atspi-2.0 \
 && curl -fsSL -o /tmp/chrome.deb https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb && apt-get install -y /tmp/chrome.deb \
 && rm -rf /var/lib/apt/lists/* /tmp/chrome.deb && useradd -m -u 1001 dev
