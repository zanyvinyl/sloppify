# Sloppify on Windows

## Just running it

`sloppify.exe` is a single file. Put it anywhere (for example `C:\Program Files\Sloppify\`) and start it.
Windows 10 or newer. Nothing else has to be installed.

Optional:
- **Video backgrounds** need `ffmpeg.exe`: put it next to `sloppify.exe` (or anywhere on your PATH).
- Settings, playlists and profiles are kept in `%APPDATA%\sloppify`, covers in `%LOCALAPPDATA%\sloppify`.
- Moving over from Linux: copy `~/.config/sloppify` to `%APPDATA%\sloppify`.

What works the same as on Linux: playback (WASAPI), crossfade / gapless, lyrics, Last.fm, Discord presence
(through its named pipe), profiles and `.zcfg` files, the tools page, Ctrl+R restart, pick-up-where-I-left-off.

What is different:
- File choosers are the normal Windows dialogs (shown through PowerShell, which every Windows has).
- The media keys and the "now playing" overlay work through Windows' system media controls.
- "update my app launcher entry" does nothing here: the taskbar already uses the window's name and icon.
- The window title is the name you set in settings.

This Windows build was cross-compiled on Linux and has not been run on a real Windows machine yet:
if something does not work, please report what you see.

## Installer (optional)

`windows/sloppify.iss` is an [Inno Setup](https://jrsoftware.org/isinfo.php) script. Put `sloppify.exe` next to it and
compile it: it installs the app, adds a start menu entry and makes double-clicking a `.zcfg` file open it in Sloppify.

## Building it yourself

On Windows (MSYS2 is needed because the mp3 encoder (LAME) is built with `configure` / `make`):

1. Install Rust (https://rustup.rs) and choose the `x86_64-pc-windows-gnu` toolchain:
   `rustup default stable-x86_64-pc-windows-gnu`
2. Install MSYS2 (https://www.msys2.org), open its **MINGW64** shell and run:
   `pacman -S --needed mingw-w64-x86_64-toolchain make autoconf automake libtool`
3. In that same MINGW64 shell: `cd` to this folder and run `cargo build --release`.
   The program is `target/release/sloppify.exe`.

Cross compiling from Linux also works (`gcc-mingw-w64-x86-64` + the `x86_64-pc-windows-gnu` Rust target):
`cargo build --release --target x86_64-pc-windows-gnu`.
