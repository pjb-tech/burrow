// Shared pieces of the window: the log, the status line and progress bar, "one job at a time", and dialogs.
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { api, listen, type SystemInfo } from "./api";

type AskOpts<T> = { title: string; body: ReactNode; ok?: string; cancel?: boolean; collect?: () => T };
type Ctx = {
  sys: SystemInfo | null;
  busy: boolean;
  log: (line: string) => void;
  /** Run one job at a time; `label` shows in the status line while it runs. Errors go to the log. */
  run: <T>(label: string, fn: () => Promise<T>) => Promise<T | undefined>;
  /** A dialog. Resolves to collect()'s result (or true) on OK, null on Cancel. */
  ask: <T = true>(o: AskOpts<T>) => Promise<T | null>;
  /** Bumped when the window comes back to the front, so pages reload what may have changed meanwhile. */
  focusTick: number;
  panel: { status: string; prog: Prog | null; lines: Line[] };
};
type Prog = { done: number; total: number; label: string };
const C = createContext<Ctx>(null!);
export const useUi = () => useContext(C);

type Line = { text: string; cls: string };
const cls = (s: string) => {
  const t = s.trimStart();
  return t.startsWith("===") ? "head" : t.startsWith("+") ? "good" : t.startsWith("!") ? "bad" : t.startsWith("-") ? "dim" : "";
};

export function UiProvider({ children }: { children: ReactNode }) {
  const [sys, setSys] = useState<SystemInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [lines, setLines] = useState<Line[]>([]);
  const [prog, setProg] = useState<Prog | null>(null);
  const [dlg, setDlg] = useState<(AskOpts<unknown> & { resolve: (v: unknown) => void }) | null>(null);
  const [focusTick, setFocusTick] = useState(0);
  const busyRef = useRef(false);

  const log = useCallback((text: string) => setLines((l) => [...l.slice(-999), { text, cls: cls(text) }]), []);

  useEffect(() => {
    api.systemInfo().then((s) => { setSys(s); log(`Ready on ${s.name}.`); }).catch((e) => log(`! ${e}`));
    const offLog = listen<string>("log", log);
    const offProg = listen<[number, number, string]>("progress", ([done, total, label]) =>
      setProg(label === "hide" ? null : { done, total, label: label === "done" ? "Done" : label }));
    const onFocus = () => setFocusTick((t) => t + 1);
    window.addEventListener("focus", onFocus);
    return () => { offLog(); offProg(); window.removeEventListener("focus", onFocus); };
  }, [log]);

  const run = useCallback(async <T,>(label: string, fn: () => Promise<T>) => {
    if (busyRef.current) return undefined;
    busyRef.current = true;
    setBusy(true);
    setStatus(label);
    try { return await fn(); }
    catch (e) { log(`! ${e}`); return undefined; }
    finally { busyRef.current = false; setBusy(false); setStatus(""); setProg(null); }
  }, [log]);

  const ask = useCallback(<T,>(o: AskOpts<T>) =>
    new Promise<T | null>((resolve) => setDlg({ ...o, resolve: resolve as (v: unknown) => void } as never)), []);

  return (
    <C.Provider value={{ sys, busy, log, run, ask, focusTick, panel: { status, prog, lines } }}>
      {children}
      {dlg && <Dialog d={dlg} close={() => setDlg(null)} />}
    </C.Provider>
  );
}

/** The status line, progress bar with Stop, and the log, under every page. */
export function Bottom() {
  const { status, prog, lines } = useUi().panel;
  const box = useRef<HTMLDivElement>(null);
  const [tall, setTall] = useState(false);
  useEffect(() => { box.current?.scrollTo(0, box.current.scrollHeight); }, [lines]);
  return (
    <div id="bottom">
      {(status || prog) && (
        <div id="progress">
          <div className="prow">
            <span className="status">{prog?.label || status}</span><span className="grow" />
            <button className="link" onClick={() => api.cancel()}>Stop</button>
          </div>
          {prog && <div className="pbar"><div style={{ width: `${prog.total ? Math.min(100, (prog.done / prog.total) * 100) : 0}%` }} /></div>}
        </div>
      )}
      <div id="log" ref={box} className={`mono${tall ? " tall" : ""}`} aria-live="polite">
        <button className="link log-size" onClick={() => setTall(!tall)}>{tall ? "Smaller" : "Bigger"}</button>
        {lines.map((l, i) => <div key={i} className={l.cls}>{l.text}</div>)}
      </div>
    </div>
  );
}

function Dialog({ d, close }: { d: AskOpts<unknown> & { resolve: (v: unknown) => void }; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { ref.current?.showModal(); }, []);
  const done = (ok: boolean) => {
    const v = ok ? (d.collect ? d.collect() : true) : null;
    ref.current?.close();
    close();
    d.resolve(v);
  };
  return (
    <dialog ref={ref} onCancel={(e) => { e.preventDefault(); done(false); }}>
      <h2>{d.title}</h2>
      <div>{d.body}</div>
      <div className="actions">
        <span className="grow" />
        {d.cancel !== false && <button onClick={() => done(false)}>Cancel</button>}
        <button className="primary" onClick={() => done(true)}>{d.ok ?? "OK"}</button>
      </div>
    </dialog>
  );
}

/** Read a field inside a dialog (dialogs use plain inputs with ids). */
export const field = (id: string) => (document.getElementById(id) as HTMLInputElement | null)?.value ?? "";
export const checked = (id: string) => !!(document.getElementById(id) as HTMLInputElement | null)?.checked;

/** A list of checkboxes with "Select all". */
export function useSelection(initial: string[] = []) {
  const [sel, setSel] = useState<Set<string>>(new Set(initial));
  const toggle = (id: string) => setSel((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });
  return { sel, setSel, toggle, has: (id: string) => sel.has(id) };
}
