import { useCallback, useEffect, useState } from "react";
import { api, human, when, type BackupCandidate, type GameFound, type SnapshotInfo } from "../api";
import { useSelection, useUi } from "../ui";
import { Cloud } from "./Cloud";

export function Backups() {
  const { run, ask, log, busy, focusTick } = useUi();
  const [folder, setFolder] = useState<string | null>(null);
  const [cands, setCands] = useState<BackupCandidate[] | null>(null);
  const [snaps, setSnaps] = useState<SnapshotInfo[]>([]);
  const [games, setGames] = useState<GameFound[] | null>(null);
  const apps = useSelection();
  const gameSel = useSelection();

  const loadSnaps = useCallback(() => api.backupList().then(setSnaps).catch(() => setSnaps([])), []);
  const load = useCallback(async () => {
    const s = await api.getSettings();
    setFolder(s.backup_folder);
    const c = await api.backupCandidates();
    setCands(c);
    apps.setSel((old) => (old.size ? old : new Set(c.filter((x) => x.found).map((x) => x.id))));
    if (s.backup_folder) await loadSnaps();
  }, [loadSnaps]);
  // reload when coming back to the window: a backup may have arrived from another PC or the cloud
  useEffect(() => { load().catch((e) => log(`! ${e}`)); }, [load, focusTick, log]);

  const pick = () => run("Choosing the backup folder", async () => {
    const p = await api.pickFolder();
    if (!p) return;
    await api.setBackupFolder(p);
    log(`+ Backups go to ${p}`);
    await load();
  });

  const backUp = (ids: string[], what: string) => run(`Backing up ${what}`, async () => {
    if (!ids.length) return log("- select at least one");
    await api.backupCreate(ids);
    await loadSnaps();
  });

  const findGames = () => run("Looking for game saves", async () => {
    setGames(null);
    const g = await api.gamesScan();
    setGames(g);
    gameSel.setSel(new Set(g.map((x) => x.id)));
  });

  const test = () => run("Testing your backups", async () => {
    const bad = await api.backupTest();
    await ask({
      title: "Test my backups", cancel: false,
      body: bad.length ? <>
        <p><b className="bad-text">{bad.length} problem(s) found.</b> Make a new backup of the apps listed, and keep the older snapshot until you've checked it.</p>
        <div className="list">{bad.map((b, i) => <div key={i} className="item note">{b}</div>)}</div>
      </> : <p>Every file in your snapshots is there and unchanged.</p>,
    });
  });

  const restore = (snap: SnapshotInfo) => run("Restoring", async () => {
    const pv = await api.restorePreview(snap.path, snap.apps);
    const ids = await ask({
      title: "Restore preview", ok: "Restore",
      body: <>
        <p className="note">Nothing has changed yet. Files Burrow replaces are saved to a safety folder first.</p>
        <div className="list" id="pv">{pv.map((p) => (
          <label key={p.id} className="item"><input type="checkbox" value={p.id} defaultChecked />
            <span><span className="name">{p.name}</span><br />
              <span className="note">{p.changed} replaced · {p.new} added · {p.same} unchanged
                {p.damaged > 0 && <> · <b className="bad-text">{p.damaged} damaged (skipped)</b></>}
                {p.blocked > 0 && <> · <b className="bad-text">{p.blocked} blocked - this backup points somewhere Burrow doesn't restore to</b></>}
              </span>
              {p.running.length > 0 && <><br /><b className="bad-text">{p.name} is open - close it first, or it will be skipped</b></>}
            </span></label>
        ))}</div>
      </>,
      collect: () => [...document.querySelectorAll<HTMLInputElement>("#pv input:checked")].map((c) => c.value),
    });
    if (ids?.length) await api.restore(snap.path, ids);
  });

  return (
    <section>
      <h1>Backups</h1>
      <p className="sub">Back up app settings as dated snapshots, and restore them on this or a new PC.</p>
      <div className="card row">
        <div className="grow"><div className="label">Backup folder</div><div className="mono dim">{folder ?? "not chosen yet"}</div></div>
        <button disabled={busy} onClick={pick}>Choose…</button>
      </div>

      <h2>Back up</h2>
      <div className="list">
        {!cands ? <div className="pad dim">Looking for app settings…</div> : cands.map((c) => (
          <label key={c.id} className={`item${c.found ? "" : " disabled"}`}>
            <input type="checkbox" disabled={!c.found} checked={apps.has(c.id)} onChange={() => apps.toggle(c.id)} />
            <span><span className="name">{c.name}</span>{c.note && <><br /><span className="note">{c.note}</span></>}</span>
            <span className="meta">{c.found ? <span className="chip ok">FOUND</span> : <span className="chip off">NOT ON THIS PC</span>}</span>
          </label>
        ))}
      </div>
      <div className="actions">
        <span className="grow" />
        <button onClick={() => apps.setSel(new Set((cands ?? []).filter((c) => c.found).map((c) => c.id)))}>Select all</button>
        <button className="primary" disabled={busy || !folder} onClick={() => backUp([...apps.sel], `${apps.sel.size} app(s)`)}>Back up selected</button>
      </div>

      <h2>Game saves</h2>
      <div className="list">
        {games === null ? <div className="dim pad">Press "Find game saves" to look for your games' saves - including Steam/Proton games on Linux.</div>
          : !games.length ? <div className="dim pad">No game saves found on this PC.</div> : games.map((g) => (
            <label key={g.id} className="item">
              <input type="checkbox" checked={gameSel.has(g.id)} onChange={() => gameSel.toggle(g.id)} />
              <span><span className="name">{g.name}</span>{g.via && <> <span className="chip">{g.via.toUpperCase()}</span></>}
                <br /><span className="note">{g.paths[0]}{g.paths.length > 1 && ` (+${g.paths.length - 1} more)`}</span></span>
              <span className="meta">{human(g.bytes)}</span>
            </label>
          ))}
      </div>
      <div className="actions">
        <span className="note grow">Save locations come from the <b>Ludusavi manifest</b> (MIT), which is built from PCGamingWiki data.
          Burrow downloads it (about 18 MB) and refreshes it weekly.</span>
        <button disabled={busy} onClick={findGames}>Find game saves</button>
        <button className="primary" disabled={busy || !folder} onClick={() => backUp([...gameSel.sel], `${gameSel.sel.size} game(s)`)}>Back up selected games</button>
      </div>

      <h2>Restore</h2>
      <div className="list">
        {!snaps.length ? <div className="dim pad">No snapshots yet.</div> : snaps.map((s) => (
          <div key={s.path} className="item">
            <span><span className="name">{when(s.created)}</span>
              <br /><span className="note">{s.host} · {s.system} · {s.apps.length} app(s), {s.files} file(s) · {human(s.bytes)}</span></span>
            <span className="meta"><button disabled={busy} onClick={() => restore(s)}>Restore…</button></span>
          </div>
        ))}
      </div>
      <div className="actions">
        <span className="note grow">Checks that every file in your snapshots is still there and unchanged since the backup.</span>
        <button disabled={busy || !snaps.length} onClick={test}>Test my backups</button>
      </div>

      <Cloud onDownloaded={loadSnaps} />

      <h2>Your other PCs</h2>
      <div className="card">
        <p style={{ marginTop: 0 }}><b>Syncthing</b> keeps your backup folder in sync between your own PCs, over your network or the
          internet, without any cloud company in between.</p>
        <ol className="note" style={{ paddingLeft: 18 }}>
          <li>Install Syncthing on each PC (button below, or Apps).</li>
          <li>Open it on both PCs, and on one of them choose <b>Add Remote Device</b> using the other PC's ID.</li>
          <li>Share your backup folder with that device. Burrow on the other PC then sees the same snapshots and profiles.</li>
        </ol>
        <div className="actions"><span className="grow" />
          <button disabled={busy} onClick={() => run("Installing Syncthing", () => api.appsInstall(["syncthing"]))}>Install Syncthing</button>
          <button onClick={() => api.syncthingOpen().catch((e) => log(`! ${e}`))}>Open Syncthing</button></div>
      </div>
    </section>
  );
}
