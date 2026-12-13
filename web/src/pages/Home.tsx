import { useUi } from "../ui";
import type { Page } from "../App";

export function Home({ go }: { go: (p: Page) => void }) {
  const { sys } = useUi();
  const steps: [Page, string, string][] = [
    ["backups", "Choose a backup folder", "An external drive, a second disk or a network folder. Your backups and app profiles go there."],
    ["apps", "Save your apps", "Burrow finds the apps installed on this PC and saves them as a profile you can reinstall later."],
    ["backups", "Back up their settings", "Dated snapshots of your app settings, checked with SHA-256, with a preview before every restore."],
  ];
  return (
    <section>
      <h1>Welcome to Burrow</h1>
      <p className="sub">Back up your settings and reinstall your apps, on Windows and Linux.</p>
      <div className="cards3">
        {steps.map(([p, h, t], i) => (
          <button key={i} className="card step" onClick={() => go(p)}>
            <div className="num">{i + 1}</div><h3>{h}</h3><p>{t}</p>
          </button>
        ))}
      </div>
      <h2>This PC</h2>
      <div className="card">
        {sys ? (
          <div className="kv">
            <div>System</div><div>{sys.name}</div>
            <div>Desktop</div><div>{sys.desktop || "-"}</div>
            <div>Computer name</div><div>{sys.hostname}</div>
            <div>Installs apps with</div>
            <div>{sys.managers.length ? sys.managers.join(", ") : "none found"}{sys.aur_helper ? `, AUR via ${sys.aur_helper}` : ""}</div>
          </div>
        ) : "Detecting…"}
      </div>
      <h2>Your data stays yours</h2>
      <div className="card">
        <p style={{ marginTop: 0 }}><b>Burrow doesn't collect, send or keep any information about you.</b> There's no account, no tracking
          and no Burrow server. Your backups stay in the folder you choose, and in online services only if you add them yourself.</p>
        <p className="note" style={{ marginBottom: 0 }}>Burrow only goes online to check GitHub for updates, download the game-save list,
          OS images you ask for, and tools you install (like rclone). Nothing about you or your files goes with those requests.</p>
      </div>
    </section>
  );
}
