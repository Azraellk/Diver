# Privacy

Diver has no accounts, no ads and no tracking, and its makers receive nothing about you.

## What stays on your computer

Your library, playlists, likes, history, listening stats, taste, name, pictures, recent searches and settings are kept in `%APPDATA%\app.diver.player`. Your YouTube key and Jamendo Client ID are kept in Windows Credential Manager.

To remove all of it, uninstall Diver with "Delete the application data" ticked, then delete the entries that end in `.Diver` in Credential Manager.

## What is sent, and to whom

These services see your IP address, like any website you visit, along with what is listed here.

| Service | When | What is sent |
| --- | --- | --- |
| Deezer | You search, or open Home, an artist, an album or a chart | The search text, or which page. Covers load from its servers. |
| Audius | You search, open Home or a mix, or play an online song | The search text, or the song's title and artist |
| Jamendo | The same, only if you added a Client ID | The same, with your Client ID |
| YouTube | You play a song found nowhere else, only if you added a key and YouTube is on | The song's title and artist, with your key. The song plays in YouTube's own player, which has [Google's privacy policy](https://policies.google.com/privacy). |
| LRCLIB | You open lyrics for a song that has none of its own. Settings, Playback turns this off. | The song's title, artist and length |
| GitHub | Diver starts. Settings, About turns this off. | A request for the list of releases |
| Discord | Only if you turn it on | The song you are playing, to the Discord app on your computer |

By adding a YouTube key you use YouTube's API services, so the [YouTube Terms of Service](https://www.youtube.com/t/terms) apply. You can take back a key's access at any time in the [Google Cloud console](https://console.cloud.google.com/apis/credentials).
