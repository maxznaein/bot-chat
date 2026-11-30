#!/bin/bash
# Builds Bot Chat on this Mac and puts "Bot Chat" in your Applications folder. Double-click to run.
cd "$(dirname "$0")/source" || { echo "Couldn't find the source folder next to this file."; read -n 1 -s -r -p "Press any key to close."; exit 1; }

say() { printf '\n== %s\n' "$1"; }
stop() { echo; read -n 1 -s -r -p "Press any key to close."; echo; exit "$1"; }

say "Checking this Mac"
if ! xcode-select -p >/dev/null 2>&1; then
  echo "Bot Chat needs Apple's free command line tools."
  echo "A window is opening: press Install, wait for it to finish, then double-click this file again."
  xcode-select --install
  stop 1
fi

if [ ! -x "$HOME/.cargo/bin/cargo" ] && ! command -v cargo >/dev/null 2>&1; then
  say "Installing Rust (the free tool that builds Bot Chat). This takes a few minutes."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal || { echo "Couldn't install Rust. Check the internet and try again."; stop 1; }
fi
export PATH="$HOME/.cargo/bin:$PATH"

say "Building Bot Chat (the first time takes about 10 to 20 minutes; the fan may spin up)"
if ! cargo build --release; then
  echo
  echo "The build stopped with an error. Take a photo of this window and send it to Max."
  stop 1
fi

say "Making the app"
APP="$HOME/Applications/Bot Chat.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" || stop 1
cp target/release/bot-chat "$APP/Contents/MacOS/bot-chat" || stop 1
chmod +x "$APP/Contents/MacOS/bot-chat"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Bot Chat</string>
  <key>CFBundleDisplayName</key><string>Bot Chat</string>
  <key>CFBundleIdentifier</key><string>app.botchat.mac</string>
  <key>CFBundleExecutable</key><string>bot-chat</string>
  <key>CFBundleIconFile</key><string>BotChat</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Bot Chat uses the microphone when you talk to a Bot.</string>
</dict>
</plist>
PLIST

# The icon: Bot Chat's face, at every size a Mac wants.
ICONS="$(mktemp -d)/BotChat.iconset"
mkdir -p "$ICONS"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" icon.png --out "$ICONS/icon_${s}x${s}.png" >/dev/null 2>&1
  sips -z "$((s * 2))" "$((s * 2))" icon.png --out "$ICONS/icon_${s}x${s}@2x.png" >/dev/null 2>&1
done
iconutil -c icns "$ICONS" -o "$APP/Contents/Resources/BotChat.icns" >/dev/null 2>&1 || echo "(The icon couldn't be made, but Bot Chat will still work.)"

# Built on this Mac, so there's nothing to unblock; this just clears any download label.
xattr -cr "$APP" >/dev/null 2>&1

say "Done! Bot Chat is in your Applications folder (Applications, next to Safari). Opening it now."
open "$APP"
echo
echo "Next time, open Bot Chat from Launchpad or your Applications folder. You don't need this file again."
stop 0
