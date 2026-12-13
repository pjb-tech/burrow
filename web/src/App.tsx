import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { api } from "./api";
import { Bottom, useUi } from "./ui";
import { Home } from "./pages/Home";
import { Apps } from "./pages/Apps";
import { Backups } from "./pages/Backups";
import { Tweaks } from "./pages/Tweaks";
import { Dualboot } from "./pages/Dualboot";
import { Images } from "./pages/Images";

export type Page = "home" | "apps" | "backups" | "tweaks" | "dualboot" | "images";
const PAGES: { id: Page; name: string; ico: string; words: string }[] = [
  { id: "home", name: "Home", ico: "⌂", words: "start this pc system" },
  { id: "apps", name: "Apps", ico: "⬇", words: "install profile reinstall programs" },
  { id: "backups", name: "Backups", ico: "⟲", words: "restore snapshot settings games saves online cloud google proton syncthing test" },
  { id: "tweaks", name: "Quick tweaks", ico: "☰", words: "settings windows kde registry" },
  { id: "dualboot", name: "Dual-boot", ico: "⇄", words: "monitor layout wallpaper screens" },
  { id: "images", name: "OS images", ico: "◉", words: "iso download usb install linux windows" },
];

type Theme = "system" | "dark" | "light";

export function App() {
  const { sys } = useUi();
  // "#backups" opens that page (used for screenshots)
  const [page, setPage] = useState<Page>(() => PAGES.find((p) => `#${p.id}` === location.hash)?.id ?? "home");
  // once closed, the AI notice stays closed (remembered on this PC only)
  const [banner, setBanner] = useState(() => localStorage.getItem("hideAiBanner") !== "1");
  const [theme, setTheme] = useState<Theme>(() => (localStorage.getItem("theme") as Theme) || "system");
  const [find, setFind] = useState(false);

  useEffect(() => {
    localStorage.setItem("theme", theme);
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); setFind(true); }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  return (
    <>
      {banner && (
        <div id="ai-banner" role="note">
          <strong>Fully AI-coded app.</strong> Every line of Burrow was written by an AI assistant. Keep your own copies of
          anything you can't afford to lose.
          <button aria-label="Hide this notice" onClick={() => { localStorage.setItem("hideAiBanner", "1"); setBanner(false); }}>×</button>
        </div>
      )}
      <div id="shell">
        <nav id="side">
          <div className="brand"><img src="./icon.png" alt="" /><span>Burrow</span></div>
          <div className="badge" style={{ background: sys?.color }}>{sys?.name ?? "…"}</div>
          <button className="findbtn" onClick={() => setFind(true)}>Find… <kbd>Ctrl K</kbd></button>
          {PAGES.map((p) => (
            <button key={p.id} className={`nav${page === p.id ? " active" : ""}`} aria-current={page === p.id ? "page" : undefined}
              onClick={() => setPage(p.id)}><span className="ico" aria-hidden>{p.ico}</span>{p.name}</button>
          ))}
          <div className="side-bottom">
            <Update />
            <label className="note theme">Look{" "}
              <select value={theme} onChange={(e) => setTheme(e.target.value as Theme)}>
                <option value="system">Match my desktop</option><option value="dark">Dark</option><option value="light">Light</option>
              </select>
            </label>
            <button className="link" onClick={() => api.openLicenses()}>Licenses</button>
          </div>
        </nav>
        <main>
          <div className="page">
            {page === "home" && <Home go={setPage} />}
            {page === "apps" && <Apps />}
            {page === "backups" && <Backups />}
            {page === "tweaks" && <Tweaks />}
            {page === "dualboot" && <Dualboot />}
            {page === "images" && <Images />}
          </div>
          <Bottom />
        </main>
      </div>
      {find && <Find close={() => setFind(false)} go={(p) => { setPage(p); setFind(false); }} />}
    </>
  );
}

function Find({ close, go }: { close: () => void; go: (p: Page) => void }) {
  const [q, setQ] = useState("");
  const [i, setI] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  const hits = useMemo(() => {
    const t = q.trim().toLowerCase();
    return PAGES.filter((p) => !t || `${p.name} ${p.words}`.toLowerCase().includes(t));
  }, [q]);
  return (
    <div className="find-back" onClick={close}>
      <div className="find" role="dialog" aria-label="Find a page" onClick={(e) => e.stopPropagation()}>
        <input ref={input} value={q} placeholder="Find a page or thing to do…" aria-label="Find"
          onChange={(e) => { setQ(e.target.value); setI(0); }}
          onKeyDown={(e) => {
            if (e.key === "Escape") close();
            if (e.key === "ArrowDown") setI((x) => Math.min(x + 1, hits.length - 1));
            if (e.key === "ArrowUp") setI((x) => Math.max(x - 1, 0));
            if (e.key === "Enter" && hits[i]) go(hits[i].id);
          }} />
        {hits.map((p, n) => (
          <button key={p.id} className={`find-hit${n === i ? " on" : ""}`} onClick={() => go(p.id)}>
            <span className="ico" aria-hidden>{p.ico}</span>{p.name}
          </button>
        ))}
        {!hits.length && <div className="dim pad">Nothing matches.</div>}
      </div>
    </div>
  );
}

function Update() {
  const { run } = useUi();
  const [msg, setMsg] = useState<ReactNode>(null);
  const [version, setVersion] = useState("");
  useEffect(() => { getVersion().then(setVersion).catch(() => setVersion("(preview)")); }, []);

  const install = () => run("Downloading the update", async () => {
    setMsg("Downloading…");
    try {
      const r = await api.updateInstall();
      setMsg(<>Burrow {r.version} is downloaded and verified.{" "}
        <button className="link" onClick={() => api.updateRestart().catch((e) => setMsg(String(e)))}>
          {r.next === "installer" ? "Run the installer" : "Restart Burrow"}</button></>);
    } catch (e) { setMsg(String(e)); }
  });

  const check = async () => {
    setMsg("Checking…");
    try {
      const u = await api.checkUpdate();
      if (!u.newer) return setMsg(`You have the newest version (${u.current}).`);
      const how = u.install && { appimage: "replaces this AppImage", portable: "replaces this EXE", installer: "runs the new installer" }[u.install];
      setMsg(<>Burrow {u.latest} is out.<br />
        {how && <><button className="link" title={`Downloads it from GitHub, checks its signature and SHA-256, then ${how}`} onClick={install}>Update now</button> · </>}
        <button className="link" onClick={() => api.openReleasePage(u.url)}>Release page</button></>);
    } catch (e) { setMsg(String(e)); }
  };

  return (
    <>
      <div className="dim">Burrow {version}</div>
      <button className="link" onClick={check}>Check for updates</button>
      {msg && <div className="note">{msg}</div>}
    </>
  );
}
