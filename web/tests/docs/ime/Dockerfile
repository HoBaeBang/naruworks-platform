FROM debian:trixie-slim
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
  nodejs chromium dbus-x11 ibus ibus-hangul ibus-gtk3 xdotool xvfb xauth fonts-noto-cjk fonts-noto-color-emoji \
  && rm -rf /var/lib/apt/lists/*
ENV LANG=C.UTF-8 GTK_IM_MODULE=ibus XMODIFIERS=@im=ibus
WORKDIR /work
USER nobody
ENV HOME=/tmp/home
