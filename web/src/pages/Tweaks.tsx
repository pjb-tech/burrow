import { useCallback, useEffect, useState } from "react";
import { api, type TweakInfo } from "../api";
import { useUi } from "../ui";

const PILL = { on: <span className="chip ok">ON</span>, partly: <span className="chip warn">PARTLY</span>, off: <span className="chip off">OFF</span> };

export function Tweaks() {
  const { run, log, busy } = useUi();
  const [list, setList] = useState<TweakInfo[] | null>(null);
  const load = useCallback(() => api.tweaksList().then(setList).catch((e) => log(`! ${e}`)), [log]);
  useEffect(() => { load(); }, [load]);
  const set = (t: TweakInfo, undo: boolean) => run(`${undo ? "Undoing" : "Applying"} ${t.name}`, async () => {
    try { await api.tweakSet(t.id, undo); } finally { await load(); }
  });
  return (
    <section>
      <h1>Quick tweaks</h1>
      <p className="sub">One-click changes. Your old settings are saved first, so Undo puts back exactly what was there.</p>
      <div className="list">
        {!list ? <div className="pad dim">Checking…</div> : !list.length
          ? <div className="pad dim">No quick tweaks for this system yet (they're for Windows and KDE Plasma).</div>
          : list.map((t) => (
            <div key={t.id} className="item static">
              <span style={{ paddingTop: 2 }}>{PILL[t.state]}</span>
              <span className="grow"><span className="name">{t.name}</span>{t.admin && <> <span className="chip">ADMIN</span></>}
                <br /><span className="note">{t.desc}</span>{t.when && <><br /><span className="note warn-text">{t.when}</span></>}
                <details><summary className="note">what it changes</summary>
                  <div className="mono note">{t.changes.map((c, i) => <div key={i}>{c}</div>)}</div></details></span>
              <span className="meta">
                {t.can_undo && <><button disabled={busy} onClick={() => set(t, true)}>Undo</button> </>}
                <button className={t.state === "on" ? "" : "primary"} disabled={busy || t.state === "on"} onClick={() => set(t, false)}>
                  {t.state === "on" ? "Applied" : "Apply"}</button>
              </span>
            </div>
          ))}
      </div>
    </section>
  );
}
