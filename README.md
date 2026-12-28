# Sloppify

A local/hosted music player for all three major operating systems (and [your phone](#phones)), with automatic lyrics, Discord rich presence, a built-in metadata editor, a yt-dlp downloader, and a fully customizable interface (down to the name and icon of the app).

> ⚠️ good to point out that Sloppify is (unfortunately) fully vibecoded (with sonnet specifically). I've been testing and fixing bugs on many different machines and operating systems (I use all three), so don't set your hopes too low.

![main window](repo_assets/main.png)

![fullscreen player](repo_assets/fullscreen.png)

*Screenshots were taken mid-development and may change.*

## Install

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

## Phones

Both apps play the files on the phone and connect to the [song server](#self-hosting) of the desktop app. They also take over its `.zcfg` themes.

- **Android** (10 or newer): `sloppify.apk` from the [releases page](../../releases). Android asks you to allow installing apps from your browser.
- **iPhone and iPad** (iOS 17 or newer): `sloppify.ipa` from the [releases page](../../releases). It is unsigned, so it has to be installed with Sideloadly or AltStore. See [ios/README.md](ios/README.md).

A release only has the files that were built for it. Every build is also under Actions > android / ios.

## Supported files

**MP3, FLAC, OGG, WAV, M4A and AAC.** Other files may not show.

## Playlists from Spotify and other players

Press **import** next to "playlists" (or drop the file onto the window). It reads `.m3u` and `.m3u8` files, and the `.csv` files that playlist exporters make:

1. Export the playlist with [Exportify](https://exportify.net) (Spotify) or [TuneMyMusic](https://www.tunemymusic.com) (Spotify, Apple Music, YouTube Music and more) as a `.csv`.
2. Import that file.

This brings the list, not the music: the songs are looked up in your library by artist and title. The ones you don't have are listed afterwards. Import the same file again once you've added them, and they go into the playlist too.

To get a playlist out, open it and press **export...**. This saves an `.m3u8` that other players can open. The phone apps can do all of this too.

## Profiles

Settings > appearance profiles. Press **customize** (or the pencil in the top bar) to open the editor, then pick a page or click anything in the app to change it. Changed sliders get a button that brings back the default, and ctrl + Z / ctrl + shift + Z undo and redo. Export a profile as a `.zcfg` file, which bundles all its assets, so whoever you send it to doesn't have to download anything else.

## Updates

Settings > updates checks for new releases and installs them. They come from the original repository unless you pick one of its forks, or type in another repository. An update replaces the app with a program from that repository, so only choose one you trust.

## Self-hosting

<details>
<summary><b>Self-hosting Instructions</b></summary>


You can host from another system (headless), or from the app while it's open.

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

On the other device, go to **settings > server > remote songs**, enter the address and password, and press connect. The songs appear in your library and cache when played, and all album covers are downloaded right away. Right-click a song to download it locally.

To connect from outside your home network (a friend, or you away from home), use a private network like [Tailscale](https://tailscale.com): install it on both devices, then connect to the host's Tailscale address. The connection is encrypted that way, and nothing is open to the internet.

Forwarding the port on the host's router works as well, but then the password and the music travel unencrypted and anyone can try to get in. If a device on your own network can't connect, check that both are on the same network and that the host's firewall allows the port.

### Note

Anyone who connects can see and download all the hosted music. The connection is plain HTTP and **not encrypted**, so don't open it to the internet: use a private network as described above. After five wrong passwords, an address has to wait 30 seconds before each new try.

</details>

## Files

Settings and caches live in these folders:

| System | Settings | Cache (covers, lyrics) |
| --- | --- | --- |
| Linux | `~/.config/sloppify` | `~/.cache/sloppify` |
| macOS | `~/Library/Application Support/sloppify` | `~/Library/Caches/sloppify` |
| Windows | `%APPDATA%\sloppify` | `%LOCALAPPDATA%\sloppify` |

Secrets (like your last.fm session) are stored as plain JSON with restricted permissions.

## Development

`cargo test` runs the tests. They also run on GitHub when the desktop app's code changes, for pull requests, and before every release. `cargo test real_devices -- --ignored` checks switching between the sound devices of your computer (it plays silence).

## Credits

- Animated covers: [artwork.m8tec.top](https://artwork.m8tec.top)
- Downloader: [yt-dlp](https://github.com/yt-dlp/yt-dlp) and [FFmpeg](https://ffmpeg.org)
- Lyrics: [LRCLIB](https://lrclib.net) and [boidu's lyrics API](https://lyrics-api.boidu.dev)
- Scrobbling and track info: [Last.fm](https://www.last.fm)
- Default font: [Montserrat](https://github.com/JulietaUla/Montserrat) (SIL Open Font License)
- Icons: [Lucide](https://lucide.dev) (ISC License, see `assets/lucide-license.txt`)
- Built with [Rust](https://www.rust-lang.org), [egui / eframe](https://github.com/emilk/egui), [rodio](https://github.com/RustAudio/rodio) and [Symphonia](https://github.com/pdeljanov/Symphonia), [lofty](https://github.com/Serial-ATA/lofty-rs), [souvlaki](https://github.com/Sinono3/souvlaki)
