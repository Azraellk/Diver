import { useState, type CSSProperties } from "react";
import { api, type Service } from "../ipc";
import { Avatar, Button, Choice, Icon, IconButton, Modal, Toggle } from "../components/ui";
import { useStore } from "../store";

export type SettingsPage =
  | "Profile"
  | "Playback"
  | "Equalizer"
  | "Shortcuts"
  | "Appearance"
  | "Music folders"
  | "Backup"
  | "YouTube"
  | "Jamendo"
  | "Discord"
  | "About";

type Page = SettingsPage;

const SECTIONS: { group: string; pages: Page[] }[] = [
  { group: "You", pages: ["Profile"] },
  { group: "Player", pages: ["Playback", "Equalizer", "Shortcuts"] },
  { group: "Interface", pages: ["Appearance"] },
  { group: "Library", pages: ["Music folders", "Backup"] },
  { group: "Connections", pages: ["YouTube", "Jamendo", "Discord"] },
  { group: "Application", pages: ["About"] },
];

/** What the settings search looks through. */
const INDEX: Record<Page, string[]> = {
  Profile: ["Your name", "Your picture", "Recent searches"],
  Playback: ["Crossfade", "Even out volume", "Find lyrics online", "Sound quality"],
  Equalizer: ["Equalizer", "Bass, vocal and bright presets"],
  Shortcuts: ["Keyboard shortcuts", "Media keys"],
  Appearance: ["Background", "Liquid glass", "Low power", "React to music", "Reduce motion"],
  "Music folders": ["Add folder", "Scan again"],
  Backup: ["Back up library and settings", "Restore a backup"],
  YouTube: ["Play from YouTube"],
  Jamendo: ["More free songs"],
  Discord: ["Show songs on Discord"],
  About: ["Version", "Check for updates", "Licence"],
};

const BANDS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  Bass: [6, 5, 4, 2, 0, 0, 0, 0, 0, 0],
  Vocal: [-2, -2, -1, 1, 3, 4, 3, 1, 0, -1],
  Bright: [0, 0, 0, 0, 0, 1, 2, 4, 5, 5],
};

function Profile() {
  const { prefs, setPrefs, library, run } = useStore();
  const pick = () => void run(api.pickPicture(null));
  const facts = [
    [library.liked.length, "liked"],
    [library.playlists.length, "playlists"],
    [library.tracks.length, "files"],
  ] as const;
  return (
    <>
      <div className="card flex items-center gap-5 rounded-2xl p-5">
        <button
          type="button"
          aria-label="Change your picture"
          onClick={pick}
          className="lift group relative shrink-0 rounded-full"
        >
          <Avatar name={prefs.name} portrait={library.portrait} className="size-24 text-4xl" />
          <span className="reveal absolute inset-0 grid place-items-center rounded-full bg-black/55 text-[13px] font-semibold">
            Change
          </span>
        </button>
        <div className="min-w-0 flex-1">
          <label className="block">
            <span className="font-semibold">Your name</span>
            <input
              value={prefs.name}
              maxLength={40}
              autoComplete="off"
              placeholder="What should Diver call you?"
              aria-label="Your name"
              onChange={(e) => setPrefs({ name: e.target.value })}
              className="focus:border-accent mt-2 w-full rounded-xl border border-white/10 bg-white/6 px-4 py-2 outline-none"
            />
          </label>
          <div className="mt-3 flex gap-2">
            <Button onClick={pick}>{library.portrait === null ? "Add a picture" : "Change picture"}</Button>
            {library.portrait !== null && (
              <Button onClick={() => void run(api.clearPicture(null))}>Remove picture</Button>
            )}
          </div>
        </div>
      </div>
      <div className="card flex rounded-2xl px-4 py-3 text-center">
        {facts.map(([n, what]) => (
          <p key={what} className="flex-1">
            <span className="font-display block text-2xl tabular-nums">{n.toLocaleString()}</span>
            <span className="text-mist text-[13px]">{what}</span>
          </p>
        ))}
      </div>
      <div className="card flex items-center gap-3 rounded-2xl px-4 py-3">
        <p className="min-w-0 flex-1">
          <span className="block font-semibold">Recent searches</span>
          <span className="text-mist text-[13px]">
            {prefs.searches.length ? "Shown when you open Search" : "Nothing saved"}
          </span>
        </p>
        <Button disabled={!prefs.searches.length} onClick={() => setPrefs({ searches: [] })}>
          Clear
        </Button>
      </div>
      <p className="text-mist px-1 text-[13px]">
        Your profile is saved on this computer, so there's no password. A backup takes it to another one.
      </p>
    </>
  );
}

function Appearance() {
  const { prefs, setPrefs } = useStore();
  return (
    <>
      <Choice
        label="Background"
        value={prefs.background}
        options={[
          ["Glow", "Subtle Glow"],
          ["Dots", "Minimal Dots"],
          ["Off", "Off"],
        ]}
        onChange={(background) => setPrefs({ background })}
      />
      <Choice
        label="Glass"
        hint="Liquid moves and bends light. Pick a simpler one if the app feels slow."
        value={prefs.glass}
        options={[
          ["Liquid", "Liquid"],
          ["Frosted", "Frosted"],
          ["Solid", "Low power"],
        ]}
        onChange={(glass) => setPrefs({ glass })}
      />
      <Toggle
        label="React to music"
        hint="The background and glass move with the bass of the song"
        on={prefs.dots_react && !prefs.reduce_motion}
        disabled={prefs.reduce_motion}
        onChange={(dots_react) => setPrefs({ dots_react })}
      />
      <Toggle
        label="Reduce motion"
        hint="Keeps everything still. This is always on if Windows animations are off."
        on={prefs.reduce_motion}
        onChange={(reduce_motion) => setPrefs({ reduce_motion })}
      />
    </>
  );
}

function Playback() {
  const { prefs, setPrefs } = useStore();
  return (
    <>
      <Toggle
        label="Find lyrics online"
        hint="Sends a song's title, artist and length to lrclib.net when it has no lyrics of its own"
        on={prefs.online_lyrics}
        onChange={(online_lyrics) => setPrefs({ online_lyrics })}
      />
      <div className="card rounded-2xl px-4 py-3">
        <h3 className="font-semibold">Sound quality</h3>
        <p className="text-mist text-[13px]">
          Your files play at their full quality. Online songs play in the quality that each service offers.
          If you have a song's file, that plays instead.
        </p>
      </div>
      <label className="card block rounded-2xl px-4 py-3">
        <span className="flex justify-between font-semibold">
          Crossfade
          <span className="text-mist font-normal tabular-nums">
            {prefs.crossfade > 0 ? `${prefs.crossfade} s` : "Off"}
          </span>
        </span>
        <span className="text-mist text-[13px]">
          For your own files. When this is off, they follow each other without a gap.
        </span>
        <input
          type="range"
          className="slider mt-2 w-full"
          style={{ "--part": prefs.crossfade / 12 } as CSSProperties}
          min={0}
          max={12}
          step={1}
          value={prefs.crossfade}
          onChange={(e) => setPrefs({ crossfade: Number(e.target.value) })}
        />
      </label>
      <Toggle
        label="Even out volume"
        hint="Uses the ReplayGain tags in your files. Songs without them play as they are."
        on={prefs.normalize}
        onChange={(normalize) => setPrefs({ normalize })}
      />
    </>
  );
}

function Equalizer() {
  const { prefs, setPrefs } = useStore();
  return (
    <>
      <Toggle
        label="Equalizer"
        hint="Changes everything you play, except songs in YouTube's player"
        on={prefs.eq_on}
        onChange={(eq_on) => setPrefs({ eq_on })}
      />
      <div className="card rounded-2xl p-4">
        <div className="mb-4 flex flex-wrap gap-2">
          {Object.entries(PRESETS).map(([name, eq]) => (
            <Button key={name} onClick={() => setPrefs({ eq, eq_on: true })}>
              {name}
            </Button>
          ))}
        </div>
        <div className={`flex justify-between ${prefs.eq_on ? "" : "opacity-45"}`}>
          {BANDS.map((band, i) => (
            <label key={band} className="flex flex-col items-center gap-2 text-xs">
              <span className="tabular-nums">{prefs.eq[i] ?? 0}</span>
              <input
                type="range"
                aria-label={`${band} hertz, decibels`}
                min={-12}
                max={12}
                step={1}
                value={prefs.eq[i] ?? 0}
                onChange={(e) =>
                  setPrefs({
                    eq: prefs.eq.map((g, n) => (n === i ? Number(e.target.value) : g)),
                    eq_on: true,
                  })
                }
                className="h-32 w-5 [direction:rtl] [writing-mode:vertical-lr]"
              />
              <span className="text-mist">{band}</span>
            </label>
          ))}
        </div>
      </div>
    </>
  );
}

function Shortcuts() {
  const keys = [
    ["Play or pause", "Space"],
    ["Search", "Ctrl K"],
    ["Jump 5 seconds, with the song position selected", "Left, Right"],
    ["Move a song in the queue", "Alt Up, Alt Down"],
    ["Close a window or the full player", "Esc"],
  ];
  return (
    <>
      <dl className="card divide-y divide-white/8 rounded-2xl px-4">
        {keys.map(([what, key]) => (
          <div key={what} className="flex justify-between gap-4 py-3">
            <dt>{what}</dt>
            <dd className="text-mist shrink-0">{key}</dd>
          </div>
        ))}
      </dl>
      <p className="text-mist text-[13px]">The media keys on your keyboard work too, even in other apps.</p>
    </>
  );
}

function Folders() {
  const { prefs, run, acceptPrefs, scan } = useStore();
  return (
    <>
      {prefs.folders.map((f) => (
        <div key={f} className="card flex items-center gap-2 rounded-2xl py-2 pr-2 pl-4">
          <span className="min-w-0 flex-1 truncate" title={f}>
            {f}
          </span>
          <IconButton
            icon="close"
            label={`Stop using ${f}`}
            onClick={() => void run(api.removeFolder(f)).then((p) => p && acceptPrefs(p))}
          />
        </div>
      ))}
      {!prefs.folders.length && <p className="text-mist">No folders yet.</p>}
      <div className="flex gap-3 pt-1">
        <Button main onClick={() => void run(api.addFolder()).then((p) => p && acceptPrefs(p))}>
          Add folder
        </Button>
        <Button disabled={scan !== null || !prefs.folders.length} onClick={() => void run(api.rescan())}>
          {scan === null ? "Scan again" : "Scanning…"}
        </Button>
      </div>
      <p className="text-mist text-[13px]">
        Removing a folder only takes it out of Diver. Your files stay where they are.
      </p>
    </>
  );
}

function Backup() {
  const { run, toast, acceptPrefs } = useStore();
  const [asking, setAsking] = useState(false);
  const restore = async () => {
    setAsking(false);
    const prefs = await run(api.restore());
    if (!prefs) return;
    acceptPrefs(prefs);
    toast("Backup restored");
  };
  return (
    <>
      <div className="card rounded-2xl p-4">
        <h3 className="font-semibold">Back up</h3>
        <p className="text-mist mt-1 mb-3 text-[13px]">
          Saves your playlists, liked songs, history and settings in one file. Your music files and the keys
          for YouTube and Jamendo aren't included.
        </p>
        <Button main onClick={() => void run(api.backup()).then((saved) => saved && toast("Backup saved"))}>
          Save a backup
        </Button>
      </div>
      <div className="card rounded-2xl p-4">
        <h3 className="font-semibold">Restore</h3>
        <p className="text-mist mt-1 mb-3 text-[13px]">
          {asking
            ? "This replaces your current playlists, likes, history and settings. A copy of them is kept in Diver's data folder."
            : "Brings back everything from a backup file."}
        </p>
        <div className="flex gap-2">
          {asking && <Button onClick={() => setAsking(false)}>Cancel</Button>}
          <Button main={asking} onClick={() => (asking ? void restore() : setAsking(true))}>
            {asking ? "Choose file and replace" : "Restore a backup"}
          </Button>
        </div>
      </div>
    </>
  );
}

function Discord() {
  const { prefs, setPrefs } = useStore();
  return (
    <div className="card rounded-2xl p-4">
      <label className="block">
        <span className="font-semibold">Application ID</span>
        <span className="text-mist mt-1 mb-3 block text-[13px] leading-relaxed">
          Shows the song you're playing on your Discord profile. Create an application named Diver
          at discord.com/developers and paste its ID here. Leave this empty to keep it off.
        </span>
        <input
          inputMode="numeric"
          value={prefs.discord_app_id}
          maxLength={24}
          onChange={(e) => setPrefs({ discord_app_id: e.target.value.replace(/\D/g, "") })}
          className="focus:border-accent w-full rounded-xl border border-white/10 bg-white/6 px-4 py-2 outline-none"
        />
      </label>
    </div>
  );
}

/** Only shown while the service has no key that works. */
function KeyForm({ service, name, done }: { service: Service; name: string; done: string }) {
  const { run, toast, setKeySaved } = useStore();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    const saved = await run(api.setKey(service, key));
    setBusy(false);
    if (!saved) return;
    setKeySaved(service, true);
    toast(done);
  };
  return (
    <form
      className="flex gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (key.trim() && !busy) void save();
      }}
    >
      <input
        type={service === "youtube" ? "password" : "text"}
        autoComplete="off"
        value={key}
        maxLength={200}
        aria-label={name}
        placeholder={`Paste your ${name}`}
        onChange={(e) => setKey(e.target.value)}
        className="focus:border-accent min-w-0 flex-1 rounded-xl border border-white/10 bg-white/6 px-4 py-2 outline-none"
      />
      <Button main disabled={busy || !key.trim()} onClick={() => void save()}>
        {busy ? "Checking…" : "Save"}
      </Button>
    </form>
  );
}

function YouTube() {
  const { prefs, setPrefs, keys } = useStore();
  return (
    <>
      <Toggle
        label="Play from YouTube"
        hint="Only for songs that aren't in your files, on Audius or on Jamendo"
        on={prefs.youtube}
        onChange={(youtube) => setPrefs({ youtube })}
      />
      <p className="text-mist px-1 text-[13px] leading-relaxed">
        These songs play in a small YouTube player next to the cover. YouTube only lets them play while its player
        shows, so hiding it pauses the song.
      </p>
      {prefs.youtube && keys.youtube === false && (
        <div className="card space-y-3 rounded-2xl p-4">
          <p className="text-mist text-[13px] leading-relaxed">
            This needs a free YouTube key, because Diver asks YouTube which video a song is. The key is kept in
            your system's credential store.
          </p>
          <ol className="text-mist list-decimal space-y-1 pl-5 text-[13px] leading-relaxed">
            <li>Go to console.cloud.google.com and create a project.</li>
            <li>Open APIs & Services, then Library, and turn on YouTube Data API v3.</li>
            <li>Open Credentials, choose Create credentials, then API key, and copy the key.</li>
          </ol>
          <KeyForm service="youtube" name="YouTube key" done="Songs from YouTube are on" />
        </div>
      )}
    </>
  );
}

/** Only shown while Jamendo isn't set up. */
function Jamendo() {
  return (
    <div className="card space-y-3 rounded-2xl p-4">
      <p className="text-mist text-[13px] leading-relaxed">
        Adds songs from Jamendo, where independent artists share their music for free. This is optional: songs
        from Audius play without it. Your Client ID is kept in your system's credential store.
      </p>
      <ol className="text-mist list-decimal space-y-1 pl-5 text-[13px] leading-relaxed">
        <li>Make a free developer account at devportal.jamendo.com.</li>
        <li>Create an application there, for personal use.</li>
        <li>Copy its Client ID.</li>
      </ol>
      <KeyForm service="jamendo" name="Jamendo Client ID" done="Jamendo songs are on" />
    </div>
  );
}

function About() {
  const { prefs, setPrefs, update, setUpdate, run, toast } = useStore();
  const [busy, setBusy] = useState(false);
  const check = async () => {
    setBusy(true);
    const found = await run(api.update());
    setBusy(false);
    if (found === undefined) return;
    setUpdate(found);
    if (!found) toast("You have the newest version");
  };
  return (
    <>
      <div className="card rounded-2xl p-5">
        <h3 className="font-display flex items-center gap-2.5 text-2xl">
          Diver
          <span className="bg-accent rounded-full px-2.5 py-0.5 font-sans text-xs font-semibold text-white">Beta</span>
        </h3>
        <p className="text-mist mt-1">Version 0.1.0-beta.1</p>
        <div className="mt-4 flex items-center gap-3">
          {update ? (
            <>
              <Button main onClick={() => void run(api.openReleases())}>
                Get version {update}
              </Button>
              <span className="text-mist text-[13px]">Opens its page on GitHub.</span>
            </>
          ) : (
            <Button disabled={busy} onClick={() => void check()}>
              {busy ? "Checking…" : "Check now"}
            </Button>
          )}
        </div>
      </div>
      <Toggle
        label="Check for updates"
        hint="Asks GitHub for a newer version each time Diver starts. Nothing about you is sent."
        on={prefs.updates}
        onChange={(updates) => setPrefs({ updates })}
      />
      <p className="text-mist px-1 text-[13px] leading-relaxed">
        Diver is free, open source software under the MIT licence. Online songs stream from Audius and Jamendo, where
        the artists share them, or play in YouTube's player. Song details and charts come from Deezer, and lyrics from
        LRCLIB. What Diver learns about your taste stays on this computer.
      </p>
    </>
  );
}

const PAGES: Record<Page, () => React.ReactNode> = {
  Profile,
  Playback,
  Equalizer,
  Shortcuts,
  Appearance,
  "Music folders": Folders,
  Backup,
  YouTube,
  Jamendo,
  Discord,
  About,
};

export function Settings({ start, onClose }: { start: Page; onClose: () => void }) {
  const { keys } = useStore();
  const [page, setPage] = useState<Page>(start);
  const [search, setSearch] = useState("");
  const shown = (p: Page) => p !== "Jamendo" || keys.jamendo === false;
  const open = shown(page) ? page : "Playback";
  const Current = PAGES[open];
  const text = search.trim().toLowerCase();
  const hits = Object.entries(INDEX).flatMap(([p, names]) =>
    [p, ...names]
      .filter((n) => text && shown(p as Page) && n.toLowerCase().includes(text))
      .map((name) => ({ page: p as Page, name })),
  );
  const item = (on: boolean) =>
    `w-full rounded-xl px-3 py-2 text-left ${on ? "bg-white/12 font-semibold" : "hover:bg-white/7"}`;
  return (
    <Modal title="Settings" onClose={onClose} wide>
      <div className="flex min-h-0 gap-4 px-4 pb-5">
        <nav className="flex h-[440px] w-48 shrink-0 flex-col" aria-label="Settings">
          <label className="focus-within:border-accent mb-3 flex shrink-0 items-center gap-2 rounded-xl border border-white/10 bg-white/6 px-3">
            <Icon name="search" size={15} />
            <input
              type="search"
              value={search}
              aria-label="Search settings"
              placeholder="Search settings"
              onChange={(e) => setSearch(e.target.value)}
              className="placeholder:text-mist w-full min-w-0 bg-transparent py-2 outline-none"
            />
          </label>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {text
              ? hits.map((h) => (
                  <button
                    key={`${h.page}|${h.name}`}
                    type="button"
                    className={item(false)}
                    onClick={() => {
                      setPage(h.page);
                      setSearch("");
                    }}
                  >
                    {h.name}
                    {h.name !== h.page && <span className="text-mist block text-xs">{h.page}</span>}
                  </button>
                ))
              : SECTIONS.map((s) => (
                  <div key={s.group} className="mb-3">
                    <h3 className="text-mist px-3 pb-1 text-xs font-semibold">{s.group}</h3>
                    {s.pages.filter(shown).map((p) => (
                      <button
                        key={p}
                        type="button"
                        aria-current={p === open ? "page" : undefined}
                        onClick={() => setPage(p)}
                        className={item(p === open)}
                      >
                        {p}
                      </button>
                    ))}
                  </div>
                ))}
            {text && !hits.length && <p className="text-mist px-3 py-2">No setting matches that.</p>}
          </div>
        </nav>
        <div key={open} className="page h-[440px] min-w-0 flex-1 space-y-3 overflow-y-auto pr-2 pb-1">
          <Current />
        </div>
      </div>
    </Modal>
  );
}
