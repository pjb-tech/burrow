import { useEffect, useState } from "react";
import { api, type OsImage } from "../api";
import { useUi } from "../ui";

export function Images() {
  const { run, ask, busy } = useUi();
  const [folder, setFolder] = useState("");
  const [imgs, setImgs] = useState<OsImage[]>([]);
  const [ver, setVer] = useState<Record<string, string>>({});

  useEffect(() => {
    let live = true;
    (async () => {
      setFolder(await api.downloadsFolder());
      const list = await api.imagesList();
      setImgs(list);
      for (const i of list.filter((i) => !i.page)) { // one site at a time - gentle on the projects' servers
        if (!live) return;
        const v = await api.imageLookup(i.id).then((r) => `newest: ${r.label}`).catch(() => "couldn't check right now - Download still finds the newest");
        setVer((m) => ({ ...m, [i.id]: v }));
      }
    })();
    return () => { live = false; };
  }, []);

  const get = (img: OsImage) => img.page ? api.imageOpenPage(img.id) : run(`Downloading ${img.name}`, async () => {
    const r = await api.imageDownload(img.id, folder);
    const c = r.ok ? "ok" : "bad";
    const open = await ask({
      title: r.ok ? "✓ Checksum verified" : "✗ Checksums don't match", ok: r.ok && r.path ? "Open folder" : "Close", cancel: r.ok && !!r.path,
      body: <>
        <p>{r.ok ? `${r.label} is genuine: the SHA-256 of the downloaded file matches the one the project publishes.`
          : "The downloaded file isn't what the project published, so it was deleted. Try again later - a mirror may be out of date."}</p>
        <p className="label">Official SHA-256</p><p className="note">{r.source}</p><div className={`hash ${c}`}>{r.expected}</div>
        <p className="label">SHA-256 of your download (worked out by Burrow)</p><p className="note">{r.path || "(deleted)"}</p>
        <div className={`hash ${c}`}>{r.actual}</div>
      </>,
    });
    if (open && r.ok && r.path) await api.openFolder(r.path);
  });

  return (
    <section>
      <h1>OS images</h1>
      <p className="sub">The newest install image, straight from each project, checked against the SHA-256 checksum the project publishes.
        Write it to a USB stick with Fedora Media Writer, Rufus, balenaEtcher or Ventoy.</p>
      <div className="card row">
        <div className="grow"><div className="label">Saves to</div><div className="mono dim">{folder || "…"}</div></div>
        <button onClick={async () => { const p = await api.pickFolder(); if (p) setFolder(p); }}>Change…</button>
      </div>
      <div className="list" style={{ marginTop: 12 }}>
        {imgs.map((i) => (
          <div key={i.id} className="item">
            <span><span className="name">{i.name}</span><br /><span className="note">{i.desc}</span>
              {!i.page && <><br /><span className="note accent-text">{ver[i.id] ?? "newest: checking…"}</span></>}</span>
            <span className="meta"><button className={i.page ? "" : "primary"} disabled={busy && !i.page} onClick={() => get(i)}>
              {i.page ? "Open page" : "Download"}</button></span>
          </div>
        ))}
      </div>
    </section>
  );
}
