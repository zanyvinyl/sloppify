pkgname=sloppify
pkgver=0.4.0
pkgrel=1
pkgdesc="local music player with last.fm, synced lyrics, discord presence and a customizable interface"
arch=('x86_64')
url="https://github.com/YOURNAME/sloppify"
license=('custom')
depends=('alsa-lib' 'dbus' 'libxkbcommon' 'wayland' 'libglvnd')
makedepends=('cargo' 'base-devel')
optdepends=('zenity: file browser dialogs' 'ffmpeg: video backgrounds')
source=("$pkgname-$pkgver.tar.gz::$url/archive/v$pkgver.tar.gz")
sha256sums=('SKIP')

build() {
  cd "$pkgname-$pkgver"
  cargo build --release --locked
}

package() {
  cd "$pkgname-$pkgver"
  install -Dm755 target/release/sloppify "$pkgdir/usr/bin/sloppify"
  install -Dm644 assets/sloppify.desktop "$pkgdir/usr/share/applications/sloppify.desktop"
  install -Dm644 assets/sloppify.png "$pkgdir/usr/share/icons/hicolor/512x512/apps/sloppify.png"
  install -Dm644 assets/sloppify-zcfg.xml "$pkgdir/usr/share/mime/packages/sloppify-zcfg.xml"
}
