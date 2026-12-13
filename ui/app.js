// Burrow interface. Talks to the Rust side only through its built-in commands.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

let SYS = null;
let busy = false;

// ---------- log panel
function log(line) {
  const el = $("#log");
  const s = line.trimStart();
  const cls = s.startsWith("===") ? "head" : s.startsWith("+") ? "good" : s.startsWith("!") ? "bad"
    : s.startsWith("-") ? "dim" : "";
  const div = document.createElement("div");
  if (cls) div.className = cls;
  div.textContent = line;
  el.appendChild(div);
  el.scrollTop = el.scrollHeight;
}
listen("log", (e) => log(e.payload));

function setBusy(on) {
  busy = on;
  document.querySelectorAll("main button:not(#prog-cancel)").forEach((b) => (b.disabled = on));
}

async function run(fn) {
  if (busy) return;
  setBusy(true);
  try { return await fn(); }
  catch (e) { log("! " + e); }
  finally { setBusy(false); }
}

// ---------- dialog helper
function ask(title, html, okText = "OK", showCancel = true) {
  return new Promise((resolve) => {
    $("#dlg-title").textContent = title;
    $("#dlg-body").innerHTML = html;
    $("#dlg-ok").textContent = okText;
    $("#dlg-cancel").style.display = showCancel ? "" : "none";
    const dlg = $("#dlg");
    const done = (v) => { dlg.close(); resolve(v); };
    $("#dlg-ok").onclick = () => done(true);
    $("#dlg-cancel").onclick = () => done(false);
    dlg.oncancel = () => resolve(false);
    dlg.showModal();
  });
}

// ---------- navigation + banner
document.querySelectorAll(".nav").forEach((b) => b.addEventListener("click", () => show(b.dataset.page)));
document.querySelectorAll("[data-goto]").forEach((c) => c.addEventListener("click", () => show(c.dataset.goto)));
function show(page) {
  document.querySelectorAll(".nav").forEach((b) => b.classList.toggle("active", b.dataset.page === page));
  document.querySelectorAll(".page").forEach((p) => p.classList.toggle("active", p.id === "page-" + page));
  if (page === "apps" && !appsLoaded) loadApps();
  if (page === "backups") loadBackups();
  if (page === "images") loadImages();
  if (page === "tweaks") loadTweaks();
  if (page === "dualboot") loadDualboot();
}
$("#ai-banner-close").addEventListener("click", () => { $("#ai-banner").remove(); document.body.classList.add("no-banner"); });

// ---------- home
async function loadSystem() {
  SYS = await invoke("system_info");
  const badge = $("#os-badge");
  badge.textContent = SYS.name;
  badge.style.background = SYS.color;
  const mgrs = SYS.managers.length ? SYS.managers.join(", ") : "none found";
  $("#sysinfo").innerHTML = `<div class="kv">
    <div>System</div><div>${esc(SYS.name)}</div>
    <div>Desktop</div><div>${esc(SYS.desktop || "-")}</div>
    <div>Computer name</div><div>${esc(SYS.hostname)}</div>
    <div>Installs apps with</div><div>${esc(mgrs)}${SYS.aur_helper ? ", AUR via " + esc(SYS.aur_helper) : ""}</div></div>`;
  log(`Ready on ${SYS.name}.`);
}

// ---------- apps
let appsLoaded = false, APPS = [];
const METHOD = { winget: "winget", pacman: "pacman", aur: "AUR", apt: "apt", dnf: "dnf", zypper: "zypper", flatpak: "Flatpak" };

async function loadApps() {
  appsLoaded = true;
  $("#apps-list").innerHTML = `<div class="pad dim">Scanning this PC…</div>`;
  APPS = await invoke("apps_scan");
  renderApps();
}

function renderApps(selected = null) {
  const q = $("#app-search").value.trim().toLowerCase();
  const prev = selected ?? new Set([...document.querySelectorAll("#apps-list input:checked")].map((c) => c.value));
  const groups = {};
  APPS.filter((a) => !q || a.name.toLowerCase().includes(q) || a.category.toLowerCase().includes(q))
    .forEach((a) => (groups[a.category] ??= []).push(a));
  let html = "";
  for (const [g, list] of Object.entries(groups)) {
    html += `<div class="group">${esc(g)}</div>`;
    for (const a of list) {
      const can = !!a.method;
      const status = a.installed ? `<span class="chip ok">INSTALLED</span>`
        : can ? `<span class="chip">${esc(METHOD[a.method])}</span>` : `<span class="chip off">NOT AVAILABLE HERE</span>`;
      html += `<label class="item${can ? "" : " disabled"}">
        <input type="checkbox" value="${esc(a.id)}" ${prev.has(a.id) ? "checked" : ""} ${can ? "" : "disabled"}>
        <span><span class="name">${esc(a.name)}</span>${a.note ? `<br><span class="note">${esc(a.note)}</span>` : ""}</span>
        <span class="meta">${status}</span></label>`;
    }
  }
  $("#apps-list").innerHTML = html || `<div class="pad dim">No apps match.</div>`;
  const inst = APPS.filter((a) => a.installed).length;
  $("#apps-count").textContent = `${inst} of ${APPS.length} catalog apps are installed on this PC`;
}
$("#app-search").addEventListener("input", () => renderApps());
$("#apps-select-missing").addEventListener("click", () =>
  renderApps(new Set(APPS.filter((a) => !a.installed && a.method).map((a) => a.id))));

$("#apps-profile-save").addEventListener("click", () => run(async () => {
  const ids = APPS.filter((a) => a.installed).map((a) => a.id);
  if (!ids.length) return log("- none of the catalog apps are installed here yet");
  const path = await invoke("profile_save", { ids });
  log(`+ Saved a profile with ${ids.length} app(s): ${path}`);
}));

$("#apps-profile-load").addEventListener("click", () => run(async () => {
  const profiles = await invoke("profile_list");
  if (!profiles.length) return ask("No profiles yet", "<p>Save this PC's apps as a profile first, or choose the backup folder that holds your profiles.</p>", "OK", false);
  const rows = profiles.map((p, i) => `<label class="item"><input type="radio" name="prof" value="${i}" ${i ? "" : "checked"}>
    <span><span class="name">${esc(p.profile.host)}</span><br><span class="note">${esc(p.profile.made_on)} · ${esc(p.profile.created)} · ${p.profile.apps.length} apps</span></span></label>`).join("");
  if (!(await ask("Load a profile", `<div class="list">${rows}</div><p class="note">The apps from the profile get selected below; nothing is installed until you press Install selected.</p>`, "Select its apps"))) return;
  const i = +document.querySelector("input[name=prof]:checked").value;
  const ids = new Set(profiles[i].profile.apps);
  renderApps(new Set(APPS.filter((a) => ids.has(a.id) && !a.installed && a.method).map((a) => a.id)));
  log(`Selected the apps from ${profiles[i].profile.host}'s profile that aren't installed here yet.`);
}));

$("#apps-install").addEventListener("click", () => run(async () => {
  const ids = [...document.querySelectorAll("#apps-list input:checked")].map((c) => c.value);
  if (!ids.length) return log("- select at least one app");
  const names = ids.map((id) => APPS.find((a) => a.id === id)).map((a) => `<li>${esc(a.name)} <span class="note">(${esc(METHOD[a.method])})</span></li>`).join("");
  const how = SYS.os === "windows" ? "Windows may ask for permission for some installers."
    : "Your system asks for your password once for distro packages; Flatpaks need no password; AUR packages open a terminal.";
  if (!(await ask(`Install ${ids.length} app(s)?`, `<ul>${names}</ul><p class="note">${how}</p>`, "Install"))) return;
  await invoke("apps_install", { ids });
  appsLoaded = false;
  await loadApps();
}));

// ---------- backups
async function loadBackups() {
  const s = await invoke("get_settings");
  $("#dest").textContent = s.backup_folder || "not chosen yet";
  const cands = await invoke("backup_candidates");
  $("#bk-list").innerHTML = cands.map((c) => `<label class="item${c.found ? "" : " disabled"}">
      <input type="checkbox" value="${esc(c.id)}" ${c.found ? "checked" : "disabled"}>
      <span><span class="name">${esc(c.name)}</span>${c.note ? `<br><span class="note">${esc(c.note)}</span>` : ""}</span>
      <span class="meta">${c.found ? `<span class="chip ok">FOUND</span>` : `<span class="chip off">NOT ON THIS PC</span>`}</span></label>`).join("");
  if (s.backup_folder) loadSnapshots();
  loadCloud();
}

$("#dest-pick").addEventListener("click", () => run(async () => {
  const p = await invoke("pick_folder");
  if (!p) return;
  await invoke("set_backup_folder", { path: p });
  log(`+ Backups go to ${p}`);
  await loadBackups();
}));

$("#bk-run").addEventListener("click", () => run(async () => {
  const ids = [...document.querySelectorAll("#bk-list input:checked")].map((c) => c.value);
  if (!ids.length) return log("- select at least one app");
  await invoke("backup_create", { ids });
  await loadSnapshots();
}));

$("#backup-test").addEventListener("click", () => run(async () => {
  const bad = await invoke("backup_test");
  await ask("Test my backups", bad.length
    ? `<p><b style="color:var(--bad)">${bad.length} problem(s) found.</b> Make a new backup of the apps listed, and keep the older snapshot until you've checked it.</p><div class="list">${bad.map((b) => `<div class="item note">${esc(b)}</div>`).join("")}</div>`
    : "<p>Every file in your snapshots is there and unchanged.</p>", "OK", false);
}));

async function loadSnapshots() {
  let snaps = [];
  try { snaps = await invoke("backup_list"); } catch (e) { return; }
  $("#snap-list").innerHTML = snaps.length ? snaps.map((s, i) => `<div class="item" data-i="${i}">
      <span><span class="name">${esc(s.created.replace("_", "  ").replace(/-(\d\d)-(\d\d)$/, ":$1:$2"))}</span>
      <br><span class="note">${esc(s.host)} · ${esc(s.system)} · ${s.apps.length} app(s), ${s.files} file(s)</span></span>
      <span class="meta"><button data-restore="${i}">Restore…</button></span></div>`).join("")
    : `<div class="dim pad">No snapshots yet.</div>`;
  document.querySelectorAll("[data-restore]").forEach((b) => b.addEventListener("click", (e) => {
    e.stopPropagation();
    restoreFlow(snaps[+b.dataset.restore]);
  }));
}

async function restoreFlow(snap) {
  await run(async () => {
    const pv = await invoke("restore_preview", { path: snap.path, ids: snap.apps });
    const rows = pv.map((p) => `<label class="item"><input type="checkbox" value="${esc(p.id)}" checked>
      <span><span class="name">${esc(p.name)}</span><br><span class="note">${p.changed} replaced · ${p.new} added · ${p.same} unchanged${p.damaged ? ` · <b style="color:var(--bad)">${p.damaged} damaged (skipped)</b>` : ""}${p.blocked ? ` · <b style="color:var(--bad)">${p.blocked} blocked - this backup points somewhere Burrow doesn't restore to</b>` : ""}${p.running.length ? `<br><b style="color:var(--bad)">${esc(p.name)} is open - close it first, or it will be skipped</b>` : ""}</span></span></label>`).join("");
    const ok = await ask("Restore preview", `<p class="note">Nothing has changed yet. Files Burrow replaces are saved to a safety folder first.</p><div class="list" id="pv">${rows}</div>`, "Restore");
    if (!ok) return;
    const ids = [...document.querySelectorAll("#pv input:checked")].map((c) => c.value);
    if (ids.length) await invoke("restore", { path: snap.path, ids });
  });
}

// ---------- game saves
$("#games-find").addEventListener("click", () => run(async () => {
  $("#game-list").innerHTML = `<div class="pad dim">Looking for game saves…</div>`;
  const games = await invoke("games_scan");
  $("#game-list").innerHTML = games.length ? games.map((g) => `<label class="item">
      <input type="checkbox" value="${esc(g.id)}" checked>
      <span><span class="name">${esc(g.name)}</span>${g.via ? ` <span class="chip">${esc(g.via.toUpperCase())}</span>` : ""}
      <br><span class="note">${esc(g.paths[0])}${g.paths.length > 1 ? ` (+${g.paths.length - 1} more)` : ""}</span></span>
      <span class="meta">${esc(human(g.bytes))}</span></label>`).join("")
    : `<div class="dim pad">No game saves found on this PC.</div>`;
}));

$("#games-backup").addEventListener("click", () => run(async () => {
  const ids = [...document.querySelectorAll("#game-list input:checked")].map((c) => c.value);
  if (!ids.length) return log("- find game saves first, then tick the games to back up");
  await invoke("backup_create", { ids });
  await loadSnapshots();
}));

function human(n) {
  return n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB`
    : `${(n / 1073741824).toFixed(2)} GB`;
}

// ---------- dual-boot
async function loadDualboot() {
  $("#db-note").hidden = !(SYS && SYS.os === "linux" && !/KDE/i.test(SYS.desktop || ""));
  try {
    const st = await invoke("dualboot_status");
    $("#db-layout").innerHTML = st.layout ? `<b>${esc(st.layout)}</b><br><span class="note">saved from ${esc(st.saved_from)}</span>` : "No shared layout saved yet.";
    $("#db-wall").innerHTML = st.wallpaper ? `<b>${esc(st.wallpaper)}</b>` : "No shared wallpaper saved yet.";
  } catch (e) {
    $("#db-layout").textContent = "Choose a backup folder first (Backups page).";
    $("#db-wall").textContent = "";
  }
}
document.querySelectorAll("[data-db]").forEach((b) => b.addEventListener("click", () => run(async () => {
  const what = b.dataset.db;
  if (what === "apply-layout" && !(await ask("Apply the saved monitor layout?",
      "<p>Your screens may flicker or go dark for a moment while they switch. Screens that aren't in the saved layout are turned off.</p>", "Apply"))) return;
  try { await invoke("dualboot_do", { what }); } finally { await loadDualboot(); }
})));

// ---------- update check
$("#licenses").addEventListener("click", () => invoke("open_licenses").catch((e) => ($("#update-result").textContent = String(e))));

async function runUpdate(out) {
  out.textContent = "Downloading…";
  setBusy(true);
  try {
    const r = await invoke("update_install");
    const label = r.next === "installer" ? "Run the installer" : "Restart Burrow";
    out.innerHTML = `Burrow ${esc(r.version)} is downloaded and verified. <button class="link" id="update-restart">${label}</button>`;
    $("#update-restart").onclick = () => invoke("update_restart").catch((e) => (out.textContent = String(e)));
  } catch (e) {
    out.textContent = String(e);
  } finally {
    setBusy(false);
  }
}

$("#update-check").addEventListener("click", async () => {
  const out = $("#update-result");
  out.textContent = "Checking…";
  try {
    const u = await invoke("check_update");
    if (u.newer) {
      const how = { appimage: "replaces this AppImage", portable: "replaces this EXE", installer: "runs the new installer" }[u.install];
      out.innerHTML = `Burrow ${esc(u.latest)} is out.<br>` +
        (how ? `<button class="link" id="update-go" title="Downloads it from GitHub, checks its SHA-256, then ${how}">Update now</button> · ` : "") +
        `<button class="link" id="update-open">Release page</button>`;
      $("#update-open").onclick = () => invoke("open_release_page", { url: u.url });
      if (how) $("#update-go").onclick = () => runUpdate(out);
    } else {
      out.textContent = `You have the newest version (${u.current}).`;
    }
  } catch (e) {
    out.textContent = String(e);
  }
});

// ---------- quick tweaks
async function loadTweaks() {
  const list = await invoke("tweaks_list");
  const pill = { on: `<span class="chip ok">ON</span>`, partly: `<span class="chip warn">PARTLY</span>`, off: `<span class="chip off">OFF</span>` };
  $("#tweak-list").innerHTML = list.length ? list.map((t) => `<div class="item" style="cursor:default;align-items:flex-start">
      <span style="padding-top:2px">${pill[t.state]}</span>
      <span class="grow"><span class="name">${esc(t.name)}</span>${t.admin ? ` <span class="chip">ADMIN</span>` : ""}
        <br><span class="note">${esc(t.desc)}</span>${t.when ? `<br><span class="note" style="color:var(--warn)">${esc(t.when)}</span>` : ""}
        <details><summary class="note" style="color:var(--accent2);cursor:pointer">what it changes</summary>
        <div class="mono note">${t.changes.map(esc).join("<br>")}</div></details></span>
      <span class="meta">${t.can_undo ? `<button data-undo="${esc(t.id)}">Undo</button> ` : ""}
        <button data-apply="${esc(t.id)}" class="${t.state === "on" ? "" : "primary"}" ${t.state === "on" ? "disabled" : ""}>${t.state === "on" ? "Applied" : "Apply"}</button></span></div>`).join("")
    : `<div class="pad dim">No quick tweaks for this system yet (they're for Windows and KDE Plasma).</div>`;
  document.querySelectorAll("[data-apply],[data-undo]").forEach((b) => b.addEventListener("click", () => run(async () => {
    const undo = !!b.dataset.undo, id = b.dataset.undo || b.dataset.apply;
    try { await invoke("tweak_set", { id, undo }); } finally { await loadTweaks(); }
  })));
}

// ---------- OS images
let IMGS = null, imgFolder = "";
listen("progress", (e) => {
  const [done, total, label] = e.payload;
  if (label === "hide") { $("#progress").hidden = true; return; }
  $("#progress").hidden = false;
  $("#prog-label").textContent = label === "done" ? "Done" : label;
  $("#prog-fill").style.width = `${total ? Math.min(100, (done / total) * 100) : 0}%`;
});
$("#prog-cancel").addEventListener("click", () => invoke("image_cancel"));

async function loadImages() {
  if (!imgFolder) imgFolder = await invoke("downloads_folder");
  $("#img-dest").textContent = imgFolder;
  if (IMGS) return;
  IMGS = await invoke("images_list");
  $("#img-list").innerHTML = IMGS.map((i) => `<div class="item">
      <span><span class="name">${esc(i.name)}</span><br><span class="note">${esc(i.desc)}</span>
      ${i.page ? "" : `<br><span class="note" id="ver-${i.id}" style="color:var(--accent)">newest: checking…</span>`}</span>
      <span class="meta"><button data-img="${esc(i.id)}" class="${i.page ? "" : "primary"}">${i.page ? "Open page" : "Download"}</button></span></div>`).join("");
  document.querySelectorAll("[data-img]").forEach((b) => b.addEventListener("click", () => getImage(IMGS.find((i) => i.id === b.dataset.img))));
  for (const i of IMGS.filter((i) => !i.page)) {   // one site at a time - gentle on the projects' servers
    try { $("#ver-" + i.id).textContent = "newest: " + (await invoke("image_lookup", { id: i.id })).label; }
    catch { $("#ver-" + i.id).textContent = "couldn't check right now - Download still finds the newest"; }
  }
}

$("#img-dest-pick").addEventListener("click", async () => {
  const p = await invoke("pick_folder");
  if (p) { imgFolder = p; $("#img-dest").textContent = p; }
});

async function getImage(img) {
  if (img.page) return invoke("image_open_page", { id: img.id });
  await run(async () => {
    const r = await invoke("image_download", { id: img.id, folder: imgFolder });
    const cls = r.ok ? "ok" : "bad";
    await ask(r.ok ? "✓ Checksum verified" : "✗ Checksums don't match",
      `<p>${r.ok ? `${esc(r.label)} is genuine: the SHA-256 of the downloaded file matches the one the project publishes.`
        : "The downloaded file isn't what the project published, so it was deleted. Try again later - a mirror may be out of date."}</p>
       <p class="label">Official SHA-256</p><p class="note">${esc(r.source)}</p><div class="hash ${cls}">${esc(r.expected)}</div>
       <p class="label">SHA-256 of your download (worked out by Burrow)</p><p class="note">${esc(r.path || "(deleted)")}</p>
       <div class="hash ${cls}">${esc(r.actual)}</div>`, r.ok && r.path ? "Open folder" : "Close", r.ok && !!r.path)
      .then((open) => { if (open && r.ok && r.path) invoke("open_folder", { path: r.path }); });
  });
}

// ---------- online backups
let CLOUD = null;
async function loadCloud() {
  CLOUD = await invoke("cloud_status");
  const el = $("#cloud-list");
  const noRclone = CLOUD.rclone ? "" : `<div class="item"><span><span class="name">rclone isn't installed</span><br>
      <span class="note">Needed for every service except Proton Drive (which uses Proton's own tool).</span></span>
      <span class="meta"><button id="rclone-install">Install rclone</button></span></div>`;
  el.innerHTML = noRclone + (CLOUD.destinations.length ? CLOUD.destinations.map((d, i) => `<div class="item">
      <span><span class="name">${esc(d.provider)}</span> ${d.encrypted ? `<span class="chip ok">ENCRYPTED</span>` : `<span class="chip warn">NOT ENCRYPTED</span>`}
      <br><span class="note" id="acct-${i}">Checking the connection…</span>
      <br><label class="note check"><input type="checkbox" data-auto="${i}" ${d.auto ? "checked" : ""}>
      upload new backups automatically</label>
      ${d.remote.startsWith("burrow-gdrive") && CLOUD.google === "shared" ? `<br><span class="note bad-text">Uses Google's old shared sign-in, which is being retired.</span> <button data-gswitch>Switch to the new Google sign-in</button>` : ""}</span>
      <span class="meta"><button data-up="${i}">Upload now</button> <button data-down="${i}">Download</button>
      <button data-rm="${i}">Remove</button></span></div>`).join("")
    : `<div class="dim pad">No online backups yet.</div>`);
  if (!CLOUD.rclone) $("#rclone-install").onclick = () => run(async () => { await invoke("apps_install", { ids: ["rclone"] }); await loadCloud(); });
  const D = CLOUD.destinations;
  // live check: really connected, and to which account
  D.forEach((d, i) => invoke("cloud_check", { remote: d.remote }).then((a) => {
    const el2 = $("#acct-" + i);
    if (!el2) return;
    el2.innerHTML = a.connected
      ? `<span class="ok-text">✓ Connected</span>${a.account ? ` as <b>${esc(a.account)}</b>` : " (the service doesn't say which account)"}`
      : `<span class="bad-text">✗ Not connected</span>: ${esc(a.detail)}`;
  }).catch((e) => { const el2 = $("#acct-" + i); if (el2) el2.textContent = String(e); }));
  el.querySelectorAll("[data-up]").forEach((b) => b.onclick = () => run(() => invoke("cloud_transfer", { remote: D[+b.dataset.up].remote, up: true })));
  el.querySelectorAll("[data-down]").forEach((b) => b.onclick = () => run(async () => {
    await invoke("cloud_transfer", { remote: D[+b.dataset.down].remote, up: false }); await loadSnapshots(); }));
  el.querySelectorAll("[data-gswitch]").forEach((b) => b.onclick = () => run(async () => {
    if (!(await ask("Switch Google sign-in?", "<p>Your Google Drive folders made with the old sign-in are renamed \"(old sign-in …)\" and kept. The new sign-in can only see files it makes, so the next upload sends everything again with the same passphrase.</p>", "Continue"))) return;
    const creds = await googleCreds(false);
    if (!creds) return;
    await invoke("cloud_google_switch", { clientId: creds.client_id ?? null, clientSecret: creds.client_secret ?? null });
    await loadCloud();
  }));
  el.querySelectorAll("[data-auto]").forEach((c) => c.onchange = () => invoke("cloud_set_auto", { remote: D[+c.dataset.auto].remote, auto: c.checked }));
  el.querySelectorAll("[data-rm]").forEach((b) => b.onclick = () => run(async () => {
    const d = D[+b.dataset.rm];
    const signin = d.remote === "burrow-proton"
      ? "You stay signed in to Proton's CLI on this PC, since other apps may use it."
      : "Burrow also forgets its sign-in.";
    if (!(await ask(`Remove ${d.provider}?`, `<p>Burrow forgets this online backup. ${signin} <b>Nothing is deleted from ${esc(d.provider)}</b>.</p>`, "Remove"))) return;
    await invoke("cloud_remove", { remote: d.remote }); await loadCloud(); }));
}

// Google Drive: Burrow's own Google app when this build has it, otherwise (or when asked) your own client ID.
// Returns {client_id, client_secret}, {} for the built-in one, or null when cancelled.
async function googleCreds(askOwn) {
  if (CLOUD.google_builtin && !askOwn) return {};
  const ok = await ask("Your own Google client ID", `<p class="note">${CLOUD.google_builtin ? "" : "This Burrow build has no built-in Google sign-in. "}Make a free Google client ID once:</p>
    <ol class="note"><li>Open <b>console.cloud.google.com</b>, create a project and enable the <b>Google Drive API</b>.</li>
    <li>Under <b>Google Auth Platform</b>, set up the consent screen (External) and add yourself as a test user.</li>
    <li>Under <b>Clients</b>, create a client of type <b>Desktop app</b>, then copy its ID and secret here.</li></ol>
    <input id="gid" placeholder="Client ID (….apps.googleusercontent.com)" style="width:100%;margin-bottom:6px">
    <input id="gsecret" type="password" placeholder="Client secret" style="width:100%">`, "Sign in");
  const creds = { client_id: $("#gid").value.trim(), client_secret: $("#gsecret").value.trim() };
  $("#gsecret").value = "";
  return ok && creds.client_id ? creds : null;
}

$("#cloud-add").addEventListener("click", () => run(async () => {
  const opts = CLOUD.providers.map((p, i) => `<label class="item"><input type="radio" name="prov" value="${i}" ${i ? "" : "checked"}>
    <span><span class="name">${esc(p.name)}</span><br><span class="note">${esc(p.hint)}</span></span></label>`).join("");
  const html = `<div class="list" style="max-height:300px;overflow:auto">${opts}</div>
    <div id="encsection"><h3 style="margin-top:16px">Encryption</h3>
    <label class="note"><input type="checkbox" id="enc" checked style="appearance:auto"> Encrypt backups before they leave this PC (recommended)</label>
    <div id="encbox"><p class="note">Choose a passphrase (8+ characters). <b>Write it down</b> - without it, the online copy can't be opened, by you or anyone else. Use the same passphrase on your other PCs.</p>
    <input type="password" id="pw1" placeholder="Passphrase" style="width:100%;margin-bottom:6px" class="pw">
    <input type="password" id="pw2" placeholder="Passphrase again" style="width:100%" class="pw"></div></div>
    <p id="proton-enc" class="note" style="margin-top:16px" hidden>Proton encrypts everything end to end, so no extra passphrase is needed.</p>
    <label id="gown" class="note" style="margin-top:8px" hidden><input type="checkbox" id="gown-box" style="appearance:auto"> Use my own Google client ID</label>`;
  const shown = ask("Add online backup", html, "Continue");
  // Proton Drive is already end-to-end encrypted: no passphrase section for it
  const sync = () => {
    const proton = CLOUD.providers[+document.querySelector("input[name=prov]:checked").value].id === "proton";
    $("#encsection").hidden = proton; $("#proton-enc").hidden = !proton;
    $("#gown").hidden = !CLOUD.google_builtin || CLOUD.providers[+document.querySelector("input[name=prov]:checked").value].id !== "gdrive";
  };
  document.querySelectorAll("input[name=prov]").forEach((r) => (r.onchange = sync));
  sync();
  if (!(await shown)) return;
  const prov = CLOUD.providers[+document.querySelector("input[name=prov]:checked").value];
  if (prov.id !== "proton" && !CLOUD.rclone) return log("- install rclone first (button above)");
  let passphrase = null;
  if (prov.id !== "proton" && $("#enc").checked) {
    const a = $("#pw1").value, b = $("#pw2").value;
    if (a.length < 8) return log("! the passphrase needs at least 8 characters");
    if (a !== b) return log("! the two passphrases don't match");
    passphrase = a;
  }
  $("#pw1").value = $("#pw2").value = "";
  let creds = {};
  if (prov.id === "gdrive") {
    creds = await googleCreds($("#gown-box").checked);
    if (!creds) return;
  }
  await invoke("cloud_add", { provider: prov.id, passphrase, clientId: creds.client_id ?? null, clientSecret: creds.client_secret ?? null });
  await loadCloud();
}));

// ---------- Syncthing
$("#st-install").addEventListener("click", () => run(() => invoke("apps_install", { ids: ["syncthing"] })));
$("#st-open").addEventListener("click", () => run(() => invoke("syncthing_open")));

loadSystem().catch((e) => log("! " + e));
