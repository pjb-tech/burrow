import { useCallback, useEffect, useState } from "react";
import { api, type Account, type CloudStatus } from "../api";
import { checked, field, useUi } from "../ui";

export function Cloud({ onDownloaded }: { onDownloaded: () => void }) {
  const { run, ask, log, busy } = useUi();
  const [st, setSt] = useState<CloudStatus | null>(null);
  const [acct, setAcct] = useState<Record<string, Account | string>>({});

  const load = useCallback(async () => {
    const s = await api.cloudStatus();
    setSt(s);
    setAcct({});
    // live check: really connected, and to which account
    s.destinations.forEach((d) => api.cloudCheck(d.remote)
      .then((a) => setAcct((m) => ({ ...m, [d.remote]: a })))
      .catch((e) => setAcct((m) => ({ ...m, [d.remote]: String(e) }))));
  }, []);
  useEffect(() => { load().catch((e) => log(`! ${e}`)); }, [load, log]);

  // Burrow's own Google app when this build has it; otherwise (or when asked) your own client ID. null = cancelled.
  const googleCreds = async (own: boolean): Promise<{ id: string | null; secret: string | null } | null> => {
    if (st?.google_builtin && !own) return { id: null, secret: null };
    const c = await ask({
      title: "Your own Google client ID", ok: "Sign in",
      body: <>
        <p className="note">{st?.google_builtin ? "" : "This Burrow build has no built-in Google sign-in. "}Make a free Google client ID once:</p>
        <ol className="note">
          <li>Open <b>console.cloud.google.com</b>, create a project and enable the <b>Google Drive API</b>.</li>
          <li>Under <b>Google Auth Platform</b>, set up the consent screen (External) and add yourself as a test user.</li>
          <li>Under <b>Clients</b>, create a client of type <b>Desktop app</b>, then copy its ID and secret here.</li>
        </ol>
        <input id="gid" className="pw wide" placeholder="Client ID (….apps.googleusercontent.com)" aria-label="Client ID" />
        <input id="gsecret" className="pw wide" type="password" placeholder="Client secret" aria-label="Client secret" />
      </>,
      collect: () => ({ id: field("gid").trim(), secret: field("gsecret").trim() }),
    });
    return c?.id ? c : null;
  };

  const add = () => run("Adding an online backup", async () => {
    if (!st) return;
    const pick = await ask({
      title: "Add online backup", ok: "Continue",
      body: <AddForm st={st} />,
      collect: () => ({
        prov: st.providers[+((document.querySelector("input[name=prov]:checked") as HTMLInputElement | null)?.value ?? 0)],
        enc: checked("enc"), pw1: field("pw1"), pw2: field("pw2"), own: checked("gown-box"),
      }),
    });
    if (!pick) return;
    const { prov } = pick;
    if (prov.id !== "proton" && !st.rclone) return log("- install rclone first (button above)");
    let pass: string | null = null;
    if (prov.id !== "proton" && pick.enc) {
      if (pick.pw1.length < 8) return log("! the passphrase needs at least 8 characters");
      if (pick.pw1 !== pick.pw2) return log("! the two passphrases don't match");
      pass = pick.pw1;
    }
    let creds: { id: string | null; secret: string | null } | null = { id: null, secret: null };
    if (prov.id === "gdrive") {
      creds = await googleCreds(pick.own);
      if (!creds) return;
    }
    await api.cloudAdd(prov.id, pass, creds.id, creds.secret);
    await load();
  });

  const gswitch = () => run("Switching the Google sign-in", async () => {
    const ok = await ask({
      title: "Switch Google sign-in?", ok: "Continue",
      body: <p>Your Google Drive folders made with the old sign-in are renamed "(old sign-in …)" and kept. The new sign-in can only
        see files it makes, so the next upload sends everything again with the same passphrase.</p>,
    });
    if (!ok) return;
    const c = await googleCreds(false);
    if (!c) return;
    await api.cloudGoogleSwitch(c.id, c.secret);
    await load();
  });

  const remove = (remote: string, provider: string) => run(`Removing ${provider}`, async () => {
    const signin = remote === "burrow-proton" ? "You stay signed in to Proton's CLI on this PC, since other apps may use it." : "Burrow also forgets its sign-in.";
    const ok = await ask({ title: `Remove ${provider}?`, ok: "Remove",
      body: <p>Burrow forgets this online backup. {signin} <b>Nothing is deleted from {provider}</b>.</p> });
    if (!ok) return;
    await api.cloudRemove(remote);
    await load();
  });

  return (
    <>
      <h2>Online backups</h2>
      <div className="list">
        {st && !st.rclone && (
          <div className="item"><span><span className="name">rclone isn't installed</span><br />
            <span className="note">Needed for every service except Proton Drive (which uses Proton's own tool).</span></span>
            <span className="meta"><button disabled={busy} onClick={() => run("Installing rclone", async () => { await api.appsInstall(["rclone"]); await load(); })}>Install rclone</button></span></div>
        )}
        {!st ? <div className="dim pad">Checking…</div> : !st.destinations.length ? <div className="dim pad">No online backups yet.</div> :
          st.destinations.map((d) => {
            const a = acct[d.remote];
            return (
              <div key={d.remote} className="item">
                <span>
                  <span className="name">{d.provider}</span>{" "}
                  {d.encrypted ? <span className="chip ok">ENCRYPTED</span> : <span className="chip warn">NOT ENCRYPTED</span>}
                  <br /><span className="note">{!a ? "Checking the connection…" : typeof a === "string" ? a
                    : a.connected ? <><span className="ok-text">✓ Connected</span>{a.account ? <> as <b>{a.account}</b></> : " (the service doesn't say which account)"}</>
                    : <><span className="bad-text">✗ Not connected</span>: {a.detail}</>}</span>
                  <br /><label className="note check"><input type="checkbox" defaultChecked={d.auto}
                    onChange={(e) => api.cloudSetAuto(d.remote, e.target.checked)} /> upload new backups automatically</label>
                  {d.remote.startsWith("burrow-gdrive") && st.google === "shared" && <>
                    <br /><span className="note bad-text">Uses Google's old shared sign-in, which is being retired.</span>{" "}
                    <button disabled={busy} onClick={gswitch}>Switch to the new Google sign-in</button></>}
                </span>
                <span className="meta">
                  <button disabled={busy} onClick={() => run(`Uploading to ${d.provider}`, () => api.cloudTransfer(d.remote, true))}>Upload now</button>{" "}
                  <button disabled={busy} onClick={() => run(`Downloading from ${d.provider}`, async () => { await api.cloudTransfer(d.remote, false); onDownloaded(); })}>Download</button>{" "}
                  <button disabled={busy} onClick={() => remove(d.remote, d.provider)}>Remove</button>
                </span>
              </div>
            );
          })}
      </div>
      <div className="actions">
        <span className="note grow">Proton Drive uses Proton's official CLI; the others use rclone. Sign-in happens in your browser or in the
          tool's own prompts - Burrow never sees your passwords. Uploads only ever copy: deleting something here never deletes it from the cloud.</span>
        <button className="primary" disabled={busy || !st} onClick={add}>Add online backup…</button>
      </div>
    </>
  );
}

function AddForm({ st }: { st: CloudStatus }) {
  const [i, setI] = useState(0);
  const [enc, setEnc] = useState(true);
  const p = st.providers[i];
  return (
    <>
      <div className="list" style={{ maxHeight: 300, overflow: "auto" }}>
        {st.providers.map((x, n) => (
          <label key={x.id} className="item"><input type="radio" name="prov" value={n} checked={n === i} onChange={() => setI(n)} />
            <span><span className="name">{x.name}</span><br /><span className="note">{x.hint}</span></span></label>
        ))}
      </div>
      {p.id === "proton" ? <p className="note" style={{ marginTop: 16 }}>Proton encrypts everything end to end, so no extra passphrase is needed.</p> : <>
        <h3 style={{ marginTop: 16 }}>Encryption</h3>
        <label className="note check"><input type="checkbox" id="enc" checked={enc} onChange={(e) => setEnc(e.target.checked)} /> Encrypt backups before they leave this PC (recommended)</label>
        {enc && <>
          <p className="note">Choose a passphrase (8+ characters). <b>Write it down</b> - without it, the online copy can't be opened, by you or anyone
            else. Use the same passphrase on your other PCs.</p>
          <input type="password" id="pw1" placeholder="Passphrase" aria-label="Passphrase" className="pw wide" />
          <input type="password" id="pw2" placeholder="Passphrase again" aria-label="Passphrase again" className="pw wide" />
        </>}
      </>}
      {p.id === "gdrive" && st.google_builtin && (
        <label className="note check" style={{ marginTop: 8 }}><input type="checkbox" id="gown-box" /> Use my own Google client ID</label>
      )}
    </>
  );
}
