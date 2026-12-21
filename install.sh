#!/bin/sh
# Automatic installer for Linux (apt, dnf, pacman, zypper), Raspberry Pi OS and macOS (Homebrew).
# It installs everything sloppify needs (libraries, ffmpeg, yt-dlp), then the app itself.
#
#   one line:   curl -fsSL https://raw.githubusercontent.com/OWNER/REPO/main/install.sh | SLOPPIFY_REPO=OWNER/REPO sh
#               downloads the prebuilt release for your system (no compiling)
#   ./install.sh                  inside the source folder: builds from source and installs
#   ./install.sh --build          build from source even when no source folder is next to the script (not needed normally)
#   ./install.sh --server         also set up the song server as a service that starts at boot (Linux)
#   ./install.sh --no-deps        skip installing system packages / Rust / yt-dlp
#   ./install.sh --dry-run        print what would be done without doing it
#
# Server options (only with --server): --music DIR  --port N  --password PW
set -eu
cd "$(dirname "$0")"

# no source next to the script (e.g. piped from curl): download a prebuilt release instead of compiling
REPO="${SLOPPIFY_REPO:-YOURNAME/sloppify}"
PREBUILT=0
[ -f Cargo.toml ] || PREBUILT=1

SERVER=0
DEPS=1
DRY=0
MUSIC=""
PORT=""
PASSWORD=""
while [ $# -gt 0 ]; do
  case "$1" in
    --server) SERVER=1 ;;
    --no-deps) DEPS=0 ;;
    --prebuilt) PREBUILT=1 ;;
    --dry-run) DRY=1 ;;
    --music) MUSIC="${2:?--music needs a folder}"; shift ;;
    --port) PORT="${2:?--port needs a number}"; shift ;;
    --password) PASSWORD="${2:?--password needs a value}"; shift ;;
    -h|--help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
  esac
  shift
done

say() { printf '\n==> %s\n' "$*"; }
run() {
  if [ "$DRY" = 1 ]; then printf '+ %s\n' "$*"; else "$@"; fi
}
have() { command -v "$1" >/dev/null 2>&1; }

OS=$(uname -s)
ARCH=$(uname -m)
SUDO=""
if [ "$(id -u)" -ne 0 ]; then
  if have sudo; then SUDO="sudo"; else
    [ "$DEPS" = 1 ] && [ "$OS" = Linux ] && { echo "sudo is needed to install packages (or run with --no-deps)" >&2; exit 1; }
  fi
fi

# ---------------------------------------------------------------- system packages
install_packages() {
  if [ "$OS" = Darwin ]; then
    if ! xcode-select -p >/dev/null 2>&1; then
      say "installing the Xcode command line tools (a window will ask for confirmation)"
      run xcode-select --install || true
      echo "run this script again when the tools have finished installing" >&2
      [ "$DRY" = 1 ] || exit 1
    fi
    if ! have brew; then
      say "installing Homebrew"
      run /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
      [ -x /opt/homebrew/bin/brew ] && eval "$(/opt/homebrew/bin/brew shellenv)"
      [ -x /usr/local/bin/brew ] && eval "$(/usr/local/bin/brew shellenv)"
    fi
    say "installing build tools, ffmpeg and yt-dlp with Homebrew"
    run brew install autoconf automake libtool pkg-config ffmpeg yt-dlp
    return
  fi

  say "installing system packages"
  if have apt-get; then
    run $SUDO apt-get update
    run $SUDO apt-get install -y build-essential pkg-config autoconf automake libtool curl ca-certificates \
      libasound2-dev libxkbcommon-dev libwayland-dev libssl-dev libdbus-1-dev libgl1-mesa-dev \
      libx11-dev libxcursor-dev libxi-dev libxrandr-dev libxkbcommon-x11-dev ffmpeg zenity fonts-noto-cjk
  elif have dnf; then
    run $SUDO dnf install -y gcc gcc-c++ make pkgconf-pkg-config autoconf automake libtool curl ca-certificates \
      alsa-lib-devel libxkbcommon-devel wayland-devel openssl-devel dbus-devel mesa-libGL-devel \
      libX11-devel libXcursor-devel libXi-devel libXrandr-devel ffmpeg-free zenity google-noto-sans-cjk-fonts
  elif have pacman; then
    run $SUDO pacman -S --needed --noconfirm base-devel pkgconf curl alsa-lib libxkbcommon wayland openssl dbus \
      libglvnd libx11 libxcursor libxi libxrandr ffmpeg zenity noto-fonts-cjk
  elif have zypper; then
    run $SUDO zypper --non-interactive install gcc gcc-c++ make pkgconf autoconf automake libtool curl ca-certificates \
      alsa-devel libxkbcommon-devel wayland-devel libopenssl-devel dbus-1-devel Mesa-libGL-devel \
      libX11-devel libXcursor-devel libXi-devel libXrandr-devel ffmpeg zenity noto-sans-cjk-fonts
  else
    echo "unknown package manager: install a C compiler, make, autoconf, automake, libtool, pkg-config, curl," >&2
    echo "ffmpeg and the development files for alsa, xkbcommon, wayland, openssl, dbus and OpenGL by hand," >&2
    echo "then run this script again with --no-deps" >&2
    exit 1
  fi
}

# ---------------------------------------------------------------- rust
need_rust() {
  have cargo || return 0
  v=$(cargo --version 2>/dev/null | sed 's/^cargo \([0-9]*\)\.\([0-9]*\).*/\1 \2/')
  set -- $v
  [ "${1:-0}" -gt 1 ] && return 1
  [ "${1:-0}" -eq 1 ] && [ "${2:-0}" -ge 80 ] && return 1
  return 0
}

install_rust() {
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
  need_rust || return 0
  say "installing Rust (the version in your package manager is too old)"
  # an old Rust from the package manager would make rustup refuse to install
  tmp=$(mktemp -d)
  # -4 and the retries help on connections that reset partway through
  run curl -4 --retry 10 --retry-all-errors --retry-delay 3 --proto '=https' --tlsv1.2 -sSf \
    https://static.rust-lang.org/rustup/dist/"$ARCH"-unknown-linux-gnu/rustup-init -o "$tmp/rustup-init" 2>/dev/null || true
  if [ "$OS" = Darwin ]; then
    run curl --retry 10 --retry-all-errors --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$tmp/rustup.sh"
    run sh "$tmp/rustup.sh" -y
  elif [ -s "$tmp/rustup-init" ]; then
    run chmod +x "$tmp/rustup-init"
    run env RUSTUP_INIT_SKIP_PATH_CHECK=yes "$tmp/rustup-init" -y
  else
    run curl --retry 10 --retry-all-errors --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$tmp/rustup.sh"
    run env RUSTUP_INIT_SKIP_PATH_CHECK=yes sh "$tmp/rustup.sh" -y
  fi
  rm -rf "$tmp"
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
  if [ "$DRY" = 0 ] && need_rust; then
    echo "could not install Rust. Try again, or install it from https://rustup.rs and re-run with --no-deps" >&2
    exit 1
  fi
}

# ---------------------------------------------------------------- yt-dlp (for the youtube downloader tool)
install_ytdlp() {
  have yt-dlp && return 0
  [ -x "$HOME/.local/bin/yt-dlp" ] && return 0
  case "$OS-$ARCH" in
    Linux-x86_64) f=yt-dlp_linux ;;
    Linux-aarch64|Linux-arm64) f=yt-dlp_linux_aarch64 ;;
    Darwin-*) f=yt-dlp_macos ;;
    *) echo "no yt-dlp download for $OS $ARCH: install it from https://github.com/yt-dlp/yt-dlp" >&2; return 0 ;;
  esac
  say "installing yt-dlp"
  run mkdir -p "$HOME/.local/bin"
  run curl -4 --retry 5 --retry-all-errors -fL "https://github.com/yt-dlp/yt-dlp/releases/latest/download/$f" -o "$HOME/.local/bin/yt-dlp" \
    || { echo "could not download yt-dlp (the youtube tool needs it): https://github.com/yt-dlp/yt-dlp" >&2; return 0; }
  run chmod +x "$HOME/.local/bin/yt-dlp"
}

if [ "$DEPS" = 1 ]; then
  install_packages
  [ "$PREBUILT" = 1 ] || install_rust
  install_ytdlp
else
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
fi

# ---------------------------------------------------------------- get the app (download or build)
BIN=target/release/sloppify
ASSETS=assets
DL=$(mktemp -d)
trap 'rm -rf "$DL"' EXIT
if [ "$PREBUILT" = 1 ]; then
  BASE="https://github.com/$REPO/releases/latest/download"
  case "$REPO" in YOURNAME/*) echo "set SLOPPIFY_REPO=owner/name to the GitHub repository that has the releases" >&2; [ "$DRY" = 1 ] || exit 1 ;; esac
  if [ "$OS" = Darwin ]; then
    say "downloading Sloppify.dmg"
    run curl -fL --retry 5 --retry-all-errors "$BASE/Sloppify.dmg" -o "$DL/Sloppify.dmg"
    if [ "$DRY" = 0 ]; then
      mnt="$DL/mnt"; mkdir -p "$mnt"
      hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$DL/Sloppify.dmg" >/dev/null
      mkdir -p "$HOME/Applications"
      rm -rf "$HOME/Applications/Sloppify.app"
      cp -R "$mnt/Sloppify.app" "$HOME/Applications/Sloppify.app"
      hdiutil detach "$mnt" >/dev/null || true
      # the app is not notarized: let it open without the "unidentified developer" block
      xattr -dr com.apple.quarantine "$HOME/Applications/Sloppify.app" 2>/dev/null || true
    else
      echo "+ copy Sloppify.app from the dmg to ~/Applications"
    fi
    echo "installed to ~/Applications/Sloppify.app"
    say "done"
    exit 0
  fi
  case "$ARCH" in
    x86_64) T=linux-x86_64 ;;
    aarch64|arm64) T=linux-aarch64 ;;
    *) echo "no prebuilt release for $ARCH: clone the source and run ./install.sh there" >&2; exit 1 ;;
  esac
  say "downloading the $T release"
  run curl -4 -fL --retry 5 --retry-all-errors "$BASE/sloppify-$T.tar.gz" -o "$DL/app.tar.gz"
  run tar -xzf "$DL/app.tar.gz" -C "$DL"
  BIN="$DL/sloppify"
  ASSETS="$DL/assets"
else
  say "building sloppify (the first build takes a while)"
  run cargo build --release --locked
fi

# ---------------------------------------------------------------- install
if [ "$OS" = Darwin ]; then
  say "making Sloppify.app"
  out=$(mktemp -d)
  run macos/build-app.sh target/release/sloppify "$out"
  run mkdir -p "$HOME/Applications"
  run rm -rf "$HOME/Applications/Sloppify.app"
  run cp -R "$out/Sloppify.app" "$HOME/Applications/Sloppify.app"
  rm -rf "$out"
  echo "installed to ~/Applications/Sloppify.app"
else
  say "installing"
  run install -Dm755 "$BIN" "$HOME/.local/bin/sloppify"

  # a custom app name / icon set in the app must survive re-installing
  CFG="${XDG_CONFIG_HOME:-$HOME/.config}/sloppify/settings.json"
  DESK="$HOME/.local/share/applications/sloppify.desktop"
  OLD_NAME=""
  [ -f "$DESK" ] && OLD_NAME=$(grep -m1 '^Name=' "$DESK" | cut -d= -f2-)
  CUSTOM_ICON=0
  [ -f "$CFG" ] && grep -q '"app_icon": *"[^"]' "$CFG" && CUSTOM_ICON=1
  [ "$CUSTOM_ICON" = 0 ] && run install -Dm644 "$ASSETS"/sloppify.png "$HOME/.local/share/icons/hicolor/512x512/apps/sloppify.png"

  run install -Dm644 "$ASSETS"/sloppify-zcfg.xml "$HOME/.local/share/mime/packages/sloppify-zcfg.xml"
  run mkdir -p "$HOME/.local/share/applications"
  if [ "$DRY" = 0 ]; then
    sed "s|^Exec=.*|Exec=$HOME/.local/bin/sloppify %f|" "$ASSETS"/sloppify.desktop > "$DESK"
    if [ -n "$OLD_NAME" ]; then
      ESC=$(printf '%s' "$OLD_NAME" | sed 's/[&|\\]/\\&/g')
      sed -i "s|^Name=.*|Name=$ESC|" "$DESK"
    fi
  fi
  # a launcher that opens a terminal and asks for the music folder (sloppify --serve)
  [ "$DRY" = 0 ] && sed "s|^Exec=.*|Exec=$HOME/.local/bin/sloppify --serve|" "$ASSETS"/sloppify-server.desktop > "$HOME/.local/share/applications/sloppify-server.desktop"
  have update-mime-database && run update-mime-database "$HOME/.local/share/mime" || true
  have update-desktop-database && run update-desktop-database "$HOME/.local/share/applications" || true
  echo "installed to ~/.local/bin/sloppify (make sure ~/.local/bin is in your PATH)"
fi

# ---------------------------------------------------------------- song server as a service
if [ "$SERVER" = 1 ]; then
  [ "$OS" = Linux ] || { echo "--server sets up systemd, which only exists on Linux" >&2; exit 1; }
  say "setting up the song server"
  if [ -t 0 ]; then
    [ -n "$MUSIC" ] || { printf 'music folder to share [%s/Music]: ' "$HOME"; read -r MUSIC; }
    [ -n "$PORT" ] || { printf 'port [8765]: '; read -r PORT; }
    [ -n "$PASSWORD" ] || { printf 'password: '; read -r PASSWORD; }
  fi
  MUSIC="${MUSIC:-$HOME/Music}"
  PORT="${PORT:-8765}"
  [ -n "$PASSWORD" ] || { echo "a password is required (--password)" >&2; exit 1; }
  run mkdir -p "$MUSIC" "$HOME/.config/sloppify"
  ENVF="$HOME/.config/sloppify/server.env"
  if [ "$DRY" = 0 ]; then
    umask 077
    printf 'SLOPPIFY_PASSWORD=%s\n' "$PASSWORD" > "$ENVF"
    UNIT=$(mktemp)
    cat > "$UNIT" <<EOF
[Unit]
Description=sloppify song server
After=network-online.target
Wants=network-online.target

[Service]
User=$(id -un)
EnvironmentFile=$ENVF
ExecStart=$HOME/.local/bin/sloppify --serve --port $PORT $MUSIC
Restart=on-failure

[Install]
WantedBy=multi-user.target
EOF
    $SUDO install -m644 "$UNIT" /etc/systemd/system/sloppify-server.service
    rm -f "$UNIT"
  else
    echo "+ write $ENVF and /etc/systemd/system/sloppify-server.service"
  fi
  run $SUDO systemctl daemon-reload
  run $SUDO systemctl enable --now sloppify-server
  echo "the server shares $MUSIC on port $PORT and starts at every boot"
  echo "other devices connect to: $(hostname -I 2>/dev/null | awk '{print $1}'):$PORT"
fi

say "done"
