<p align="center"><img src="icon/diver.svg" width="112" alt=""></p>
<h1 align="center">Diver</h1>
<p align="center">A free, open source music player for Windows, for your own files and online songs.<br>No ads, no account, no tracking.</p>
<p align="center"><b><a href="https://github.com/Azraellk/diver/releases">Download the beta</a></b></p>

> [!NOTE]
> **Diver is in beta.** It works, but so far it has only been tested on one computer. Please [report anything that breaks](https://github.com/Azraellk/diver/issues).

![Home, with mixes that learn your taste](docs/home.png)

## What it does

- **Plays your files:** MP3, FLAC, WAV, OGG, M4A/AAC and AIFF, with gapless playback, crossfade, ReplayGain and a 10-band equalizer
- **Plays online songs:** full songs from Audius and Jamendo, and a small YouTube player for songs found nowhere else
- **Learns your taste:** mixes change with what you finish, like and skip, and that stays on your computer
- **Shows lyrics:** synced, over the whole window, from `.lrc` files, tags or LRCLIB
- **Brings your playlists:** from Spotify, Apple Music, iTunes and YouTube Music exports (CSV, JSON, XML, TXT, M3U, PLS or XSPF)
- **Keeps your things together:** playlists with their own pictures, likes, history, listening stats and backups in one file
- **Fits in:** media keys, a mini player that stays on top, and your song on Discord if you want

| | |
| --- | --- |
| ![Full player with synced lyrics](docs/lyrics.png) | ![Search](docs/search.png) |
| ![Albums as a grid](docs/albums.png) | ![Equalizer](docs/equalizer.png) |

## Set it up

You need Windows 10 or 11, 64-bit.

1. Open the [releases page](https://github.com/Azraellk/diver/releases) and download the file that ends in `-setup.exe`.
2. Run it. Windows may say **"Windows protected your PC"**, because Diver isn't signed yet: certificates cost money, and this is a free project. If you downloaded it from the page above, choose **More info**, then **Run anyway**. The release page lists the file's SHA-256, so you can check that it's the same one.
3. Follow the installer. It doesn't need administrator rights.

That's all you need for online songs from Audius. The rest is optional.

### Add your own music

Open **Settings, Music folders** and choose **Add folder**. Diver plays the files from where they are and never changes them.

### Bring your playlists

1. Export your playlists from the other app. For Spotify, a free site such as [Exportify](https://exportify.net) makes a CSV file.
2. In Diver, open **Library, Transfer** and choose **Choose playlist files**.

### Turn on YouTube

Without this, songs that aren't in your files, on Audius or on Jamendo say that they can't be streamed. With it, they play in a small YouTube player. It needs your own free key, which takes about five minutes:

1. Go to [console.cloud.google.com](https://console.cloud.google.com) and sign in with a Google account.
2. Create a project. Any name works.
3. Open **APIs & Services, Library**, search for **YouTube Data API v3** and choose **Enable**.
4. Open **APIs & Services, Credentials**, choose **Create credentials**, then **API key**, and copy the key.
5. In Diver, open **Settings, YouTube**, paste the key and choose **Save**.

Keep the key to yourself. Each new song uses about 1% of its usual daily limit, and Diver remembers what it finds for 28 days. YouTube only lets songs play while its player shows, so hiding the player pauses the song.

### Add Jamendo

Jamendo has more free songs by independent artists. Make a free developer account at [devportal.jamendo.com](https://devportal.jamendo.com), create an application, and paste its Client ID into **Settings, Jamendo**.

### Update or uninstall

Diver tells you when a new version is out. Download its installer and run it over the old one; your library stays. To uninstall, use **Windows Settings, Apps**. Your library is only deleted if you tick **Delete the application data**.

## If something doesn't work

| What you see | What to do |
| --- | --- |
| "can't be streamed for free" | No artist shares that song on Audius or Jamendo. Add the file, or turn on YouTube. |
| YouTube didn't accept the key | Check that YouTube Data API v3 is enabled in the same project as the key, then wait a few minutes. |
| The daily limit is used up | It starts again at midnight Pacific time. Songs you've already found still play. |
| The online library couldn't start | Restart Diver. If it stays, check that your antivirus didn't remove `diver-proxy.exe`. |

## Privacy

Your library, taste and keys stay on your computer. [PRIVACY.md](PRIVACY.md) lists what each online service receives.

## Build it yourself

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and a C compiler. In PowerShell:

```
cd apps/desktop
npm install
npm run build
cargo build -p diver-proxy
cargo run -p diver --features custom-protocol
```

Run the tests with `cargo test -p diver-core -p diver-audio -p diver-storage -p diver-proxy`.

To make the installer, shown for the `x86_64-pc-windows-gnu` toolchain, start in the project folder:

```
node tools/credits.mjs
cargo build -p diver-proxy --profile server
mkdir apps/desktop/src-tauri/binaries
copy target\server\diver-proxy.exe apps\desktop\src-tauri\binaries\diver-proxy-x86_64-pc-windows-gnu.exe
cd apps/desktop
npx tauri build --features custom-protocol --config src-tauri/tauri.installer.conf.json
```

It appears in `target/release/bundle/nsis`. The first build downloads NSIS from Tauri's GitHub.

| Folder | Contents |
| --- | --- |
| `crates/audio` | Decoding, mixing, equalizer and sound output |
| `crates/core` | Library scan, queue, lyrics, playlist transfer and taste |
| `crates/storage` | SQLite database |
| `crates/api` | Types shared with the proxy |
| `services/proxy` | Online search, finding where songs stream, and your keys |
| `apps/desktop/src-tauri` | App window, commands, media keys and Discord |
| `apps/desktop/src` | Interface, in React |

Keys never reach the interface: they are in Windows Credential Manager, and only `diver-proxy` reads them. The interface can only call the commands listed in `apps/desktop/src-tauri/capabilities/main.json`.

## Credits and licence

Diver is free under the [MIT licence](LICENSE). [THIRD-PARTY.txt](THIRD-PARTY.txt) lists the open source software it uses.

Songs come from [Audius](https://audius.co), [Jamendo](https://www.jamendo.com) and [YouTube](https://www.youtube.com), song details and charts from [Deezer](https://www.deezer.com), and lyrics from [LRCLIB](https://lrclib.net). Diver isn't made or endorsed by any of them. Music, covers and lyrics belong to their owners.
