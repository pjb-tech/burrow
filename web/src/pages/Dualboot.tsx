import { useCallback, useEffect, useState } from "react";
import { api, type DualbootStatus } from "../api";
import { useUi } from "../ui";

export function Dualboot() {
  const { sys, run, ask, busy } = useUi();
  const [st, setSt] = useState<DualbootStatus | null | "nofolder">(null);
  const load = useCallback(() => api.dualbootStatus().then(setSt).catch(() => setSt("nofolder")), []);
  useEffect(() => { load(); }, [load]);
  const go = (what: string, label: string) => run(label, async () => {
    if (what === "apply-layout" && !(await ask({ title: "Apply the saved monitor layout?", ok: "Apply",
      body: <p>Your screens may flicker or go dark for a moment while they switch. Screens that aren't in the saved layout are turned off.</p> }))) return;
    try { await api.dualbootDo(what); } finally { await load(); }
  });
  const noKde = sys?.os === "linux" && !/KDE/i.test(sys.desktop || "");
  const s = st && st !== "nofolder" ? st : null;
  return (
    <section>
      <h1>Dual-boot</h1>
      <p className="sub">Use Windows and Linux on the same PC? Save your monitor layout and wallpaper once, then apply them on the other OS.
        They're kept in your backup folder (Burrow/shared), so pick a backup folder both OSes can read - for example a data drive.</p>
      {noKde && <div className="card warn">On Linux, monitor layouts and wallpapers need KDE Plasma. This desktop isn't supported yet, so the
        buttons below won't work here.</div>}
      <h2>Monitor layout</h2>
      <div className="card">
        <div className="dim">{st === "nofolder" ? "Choose a backup folder first (Backups page)."
          : s?.layout ? <><b>{s.layout}</b><br /><span className="note">saved from {s.saved_from}</span></> : "No shared layout saved yet."}</div>
        <p className="note">Resolution, refresh rate, rotation, position, main screen and mirrored screens (like a capture card). Monitors are
          matched by their own name, so it doesn't matter which ports they're plugged into. On Linux this needs KDE Plasma.</p>
        <div className="actions"><span className="grow" />
          <button disabled={busy} onClick={() => go("save-layout", "Saving the monitor layout")}>Save this PC's layout</button>
          <button className="primary" disabled={busy} onClick={() => go("apply-layout", "Applying the monitor layout")}>Apply saved layout</button></div>
      </div>
      <h2>Wallpaper</h2>
      <div className="card">
        <div className="dim">{s?.wallpaper ? <b>{s.wallpaper}</b> : st === "nofolder" ? "" : "No shared wallpaper saved yet."}</div>
        <div className="actions"><span className="grow" />
          <button disabled={busy} onClick={() => go("save-wallpaper", "Saving the wallpaper")}>Save this PC's wallpaper</button>
          <button className="primary" disabled={busy} onClick={() => go("apply-wallpaper", "Applying the wallpaper")}>Apply saved wallpaper</button></div>
      </div>
    </section>
  );
}
