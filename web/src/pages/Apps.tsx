import { useEffect, useMemo, useState } from "react";
import { api, type CatalogEntry } from "../api";
import { useSelection, useUi } from "../ui";

const METHOD: Record<string, string> = { winget: "winget", pacman: "pacman", aur: "AUR", apt: "apt", dnf: "dnf", zypper: "zypper", flatpak: "Flatpak" };

export function Apps() {
  const { sys, run, ask, log, busy } = useUi();
  const [apps, setApps] = useState<CatalogEntry[] | null>(null);
  const [q, setQ] = useState("");
  const { sel, setSel, toggle } = useSelection();

  const load = () => api.appsScan().then(setApps).catch((e) => log(`! ${e}`));
  useEffect(() => { load(); }, []);

  const shown = useMemo(() => {
    const t = q.trim().toLowerCase();
    return (apps ?? []).filter((a) => !t || a.name.toLowerCase().includes(t) || a.category.toLowerCase().includes(t));
  }, [apps, q]);
  const groups = useMemo(() => {
    const g: Record<string, CatalogEntry[]> = {};
    shown.forEach((a) => (g[a.category] ??= []).push(a));
    return Object.entries(g);
  }, [shown]);
  const can = (a: CatalogEntry) => !!a.method;
  const all = apps ?? [];

  const saveProfile = () => run("Saving a profile", async () => {
    const ids = all.filter((a) => a.installed).map((a) => a.id);
    if (!ids.length) return log("- none of the catalog apps are installed here yet");
    log(`+ Saved a profile with ${ids.length} app(s): ${await api.profileSave(ids)}`);
  });

  const loadProfile = () => run("Loading a profile", async () => {
    const profiles = await api.profileList();
    if (!profiles.length) {
      await ask({ title: "No profiles yet", body: <p>Save this PC's apps as a profile first, or choose the backup folder that holds your profiles.</p>, cancel: false });
      return;
    }
    const i = await ask({
      title: "Load a profile", ok: "Select its apps",
      body: <>
        <div className="list">{profiles.map((p, n) => (
          <label key={p.path} className="item"><input type="radio" name="prof" value={n} defaultChecked={!n} />
            <span><span className="name">{p.profile.host}</span><br />
              <span className="note">{p.profile.made_on} · {p.profile.created} · {p.profile.apps.length} apps</span></span></label>
        ))}</div>
        <p className="note">The apps from the profile get selected below; nothing is installed until you press Install selected.</p>
      </>,
      collect: () => +((document.querySelector("input[name=prof]:checked") as HTMLInputElement | null)?.value ?? 0),
    });
    if (i === null) return;
    const want = new Set(profiles[i].profile.apps);
    setSel(new Set(all.filter((a) => want.has(a.id) && !a.installed && can(a)).map((a) => a.id)));
    log(`Selected the apps from ${profiles[i].profile.host}'s profile that aren't installed here yet.`);
  });

  const install = () => run("Installing apps", async () => {
    const ids = [...sel];
    if (!ids.length) return log("- select at least one app");
    const how = sys?.os === "windows" ? "Windows may ask for permission for some installers."
      : "Your system asks for your password once for distro packages; Flatpaks need no password; AUR packages open a terminal.";
    const ok = await ask({
      title: `Install ${ids.length} app(s)?`, ok: "Install",
      body: <><ul>{ids.map((id) => all.find((a) => a.id === id)!).map((a) => (
        <li key={a.id}>{a.name} <span className="note">({METHOD[a.method!]})</span></li>))}</ul><p className="note">{how}</p></>,
    });
    if (!ok) return;
    await api.appsInstall(ids);
    setSel(new Set());
    await load();
  });

  return (
    <section>
      <h1>Apps</h1>
      <p className="sub">Save the apps on this PC as a profile, or install apps - from a profile or from the list.</p>
      <div className="toolbar">
        <input type="search" placeholder="Search apps…" aria-label="Search apps" value={q} onChange={(e) => setQ(e.target.value)} />
        <span className="grow" />
        <button disabled={busy} onClick={loadProfile}>Load a profile…</button>
        <button disabled={busy} onClick={saveProfile}>Save this PC's apps as a profile</button>
      </div>
      <div className="list">
        {!apps ? <div className="pad dim">Scanning this PC…</div> : !groups.length ? <div className="pad dim">No apps match.</div> :
          groups.map(([g, list]) => (
            <div key={g}>
              <div className="group">{g}</div>
              {list.map((a) => (
                <label key={a.id} className={`item${can(a) ? "" : " disabled"}`}>
                  <input type="checkbox" checked={sel.has(a.id)} disabled={!can(a)} onChange={() => toggle(a.id)} />
                  <span><span className="name">{a.name}</span>{a.note && <><br /><span className="note">{a.note}</span></>}</span>
                  <span className="meta">{a.installed ? <span className="chip ok">INSTALLED</span>
                    : can(a) ? <span className="chip">{METHOD[a.method!]}</span> : <span className="chip off">NOT AVAILABLE HERE</span>}</span>
                </label>
              ))}
            </div>
          ))}
      </div>
      <div className="actions">
        <span className="dim">{apps && `${all.filter((a) => a.installed).length} of ${all.length} catalog apps are installed on this PC`}</span>
        <span className="grow" />
        <button onClick={() => setSel(new Set(shown.filter(can).map((a) => a.id)))}>{q ? "Select all found" : "Select all"}</button>
        <button onClick={() => setSel(new Set(all.filter((a) => !a.installed && can(a)).map((a) => a.id)))}>Select everything not installed</button>
        <button className="primary" disabled={busy} onClick={install}>Install selected{sel.size ? ` (${sel.size})` : ""}</button>
      </div>
    </section>
  );
}
