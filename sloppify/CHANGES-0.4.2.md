# 0.4.2

Fixed
- (0.4.1) Re-running `install.sh` no longer resets a custom app name or icon in the launcher entry.

New
- **macOS**: the code, an app bundle script (`macos/build-app.sh`), and a GitHub workflow that builds a universal `Sloppify.dmg` on real Macs. Untested on a Mac: see `macos/README-macos.md`.
- Windows `sloppify.exe` rebuilt with the name fix.

Removed
- Shazam (0.4.1).

Windows (0.4.1)
- Single `sloppify.exe`, standard Windows file dialogs, Discord through its named pipe, media keys, fonts, no console window. See `windows/README-windows.md`.
