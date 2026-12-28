# sloppify for iPhone and iPad

A native SwiftUI version. It plays files from your phone and from the desktop app's song server,
imports desktop `.zcfg` themes (including their font, not their stickers) and `.zico` icon packs, downloads from YouTube, and adds lyrics in the lock screen player and animated lock screen covers (a separate lyrics card with Dynamic Island can be switched on).

## Getting the .ipa

On GitHub: **Actions → ios → Run workflow**, then download `sloppify-ipa` from the finished run.
The .ipa is unsigned: install it with Sideloadly or AltStore, which sign it with your own Apple ID
(a free Apple ID needs a refresh every 7 days).

On a Mac with Xcode: `brew install xcodegen && cd ios && xcodegen generate && open sloppify.xcodeproj`.

## Playlists from Spotify and other players

Export the playlist with [Exportify](https://exportify.net) or [TuneMyMusic](https://www.tunemymusic.com) as a `.csv`, then playlists → + → import a playlist file. `.m3u` and `.m3u8` files work too. The songs have to be on your phone or on your song server already: only the list is imported.

## Notes

- iOS 17 or newer. Animated lock screen covers need iOS 26.
- OGG files are not supported by iOS.
