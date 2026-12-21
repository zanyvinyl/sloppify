> At this time, Sloppify is still being worked on so the first official release is fully polished. You can download it now if you'd like but don't expect the perfect experience.

# Sloppify

A local/hosted music player for all three major operating systems, with automatic lyrics, Discord rich presence, a built-in metadata editor, a yt-dlp downloader, and a fully customizable interface (down to the name and icon of the app).

> ⚠️ good to point out that Sloppify is (unfortunately) fully vibecoded (Sonnet 5.5, specifically). I've been testing and fixing bugs on many different machines and operating systems (I use all three), so don't set your hopes too low.

![main window](repo_assets/main.png)

![fullscreen player](repo_assets/fullscreen.png)

*Screenshots were taken mid-development and may change.*

## Install

The installers set up everything Sloppify needs, **including ffmpeg and yt-dlp**.

### Linux / macOS

```sh
curl -fsSL https://raw.githubusercontent.com/zanyvinyl/sloppify/main/install.sh | SLOPPIFY_REPO=zanyvinyl/sloppify sh
```

On macOS you can also open `Sloppify.dmg` from the [releases page](../../releases) (ffmpeg and yt-dlp then need `brew install ffmpeg yt-dlp`).

### Windows

Download and run `sloppify-setup.exe` from the [releases page](../../releases). Leave "Install ffmpeg and yt-dlp" ticked. Or in PowerShell:

```powershell
$env:SLOPPIFY_REPO="zanyvinyl/sloppify"; irm https://raw.githubusercontent.com/zanyvinyl/sloppify/main/install.ps1 | iex
```

### Build from source

```sh
git clone https://github.com/zanyvinyl/sloppify && cd sloppify
./install.sh
```

This installs the build tools, Rust, ffmpeg and yt-dlp, then builds and installs the app. (Arch users can also run `cargo run --release` after `sudo pacman -S --needed base-devel rust alsa-lib dbus libxkbcommon wayland libglvnd zenity`.)

## Supported files

**MP3, FLAC, OGG, WAV, M4A and AAC.** Other files may not show.

## Profiles

Settings > appearance profiles. Press **customize the interface** (or the pencil in the top bar) to enter edit mode, then click any element to change it. Export a profile as a `.zcfg` file, which bundles all its assets, so whoever you send it to doesn't have to download anything else.

## Self-hosting

<details>
<summary><b>Host your music and play it on other devices</b></summary>

You can host from a separate always-on machine (headless), or from the app while it's open.

### Headless

```sh
sloppify --serve
```

When ran, it'll ask to provide a path, port, and a password, these will all be used to create a host. To redo the setup, run `sloppify --serve --setup`.

To skip the questions: `sloppify --serve --port 8765 --password yourpassword /home/me/Music`

To start it at every boot on Linux, run this in the Sloppify source folder on the server:

```sh
./install.sh --server
```

### In the app

Go to settings > server, tick **host my songs**, and set a port and password. If you change the port or password while it's running, the server restarts by itself. The address to connect to is shown there (hidden until you press reveal).

### Connecting

On the other device, go to settings > server > **remote songs**, enter the address and password, and press connect. The songs appear in your library and cache when played. Right-click a song to download it locally.

Connecting from outside your home network (a friend, or you away from home) needs port forwarding for that port on the host's router, and you connect with the host's public IP. If a device on your own network can't connect, check that both are on the same network and that the host's firewall allows the port.

### Note

Anyone who connects can see and download all the hosted music. The connection is plain HTTP and **not encrypted**, so be very careful before opening it to the internet.

</details>

## Files

Settings and caches live in these folders:

| System | Settings | Cache (covers, lyrics) |
| --- | --- | --- |
| Linux | `~/.config/sloppify` | `~/.cache/sloppify` |
| macOS | `~/Library/Application Support/sloppify` | `~/Library/Caches/sloppify` |
| Windows | `%APPDATA%\sloppify` | `%LOCALAPPDATA%\sloppify` |

Secrets (like your last.fm session) are stored as plain JSON with restricted permissions.

## Credits

- Animated covers: [artwork.m8tec.top](https://artwork.m8tec.top)
- Downloader: [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org)
- Lyrics: [LRCLIB](https://lrclib.net) and [boidu's lyrics API](https://lyrics-api.boidu.dev)
- Scrobbling and track info: [Last.fm](https://www.last.fm)
- Default font: [Montserrat](https://github.com/JulietaUla/Montserrat) (SIL Open Font License)
- Built with [Rust](https://www.rust-lang.org), [egui / eframe](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio) and [Symphonia](https://github.com/pdeljanov/Symphonia), [lofty](https://github.com/Serial-ATA/lofty-rs), [souvlaki](https://github.com/Sinono3/souvlaki)
