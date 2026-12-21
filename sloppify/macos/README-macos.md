# Sloppify on macOS

macOS 11 or newer, Apple Silicon or Intel.

## Getting the app

I could not build or run this on a Mac, so the macOS version has not been tested yet. Two ways to get it:

**1. Let GitHub build it for you** (no Mac needed). Put the project in a GitHub repository, open the
*Actions* tab, pick **macOS build** and press *Run workflow*. When it is done, download the `Sloppify-macos`
artifact: it holds `Sloppify.dmg` (a universal app: Apple Silicon and Intel).

**2. Build it on your Mac:**

```
xcode-select --install                 # compiler tools (once)
brew install autoconf automake libtool # needed to build the mp3 encoder
curl https://sh.rustup.rs -sSf | sh    # Rust (once)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create -output sloppify target/aarch64-apple-darwin/release/sloppify target/x86_64-apple-darwin/release/sloppify
macos/build-app.sh sloppify .
```

(For only your own Mac, one `cargo build --release` and `macos/build-app.sh target/release/sloppify .` is enough.)

## First start

The app is not signed with an Apple developer certificate, so macOS asks before opening it the first time:
right-click `Sloppify.app` and choose *Open*, or run `xattr -dr com.apple.quarantine Sloppify.app`.

## What is different on a Mac

- Settings and playlists live in `~/Library/Application Support/sloppify`, covers in `~/Library/Caches/sloppify`.
- **Cmd+R** restarts the app (it is the same shortcut as Ctrl+R elsewhere).
- File choosers are the standard macOS ones (shown through AppleScript).
- Media keys and the Now Playing widget work through macOS' system media controls.
- The dock and menu bar show the name of the app bundle (Sloppify); the custom name from the settings is used inside the app and in the window title.
- Video backgrounds need `ffmpeg` (`brew install ffmpeg`).
- Double-clicking a `.zcfg` file does not open it in the app yet: use the import button in the app.
