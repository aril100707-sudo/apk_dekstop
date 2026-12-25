const { app, BrowserWindow, WebContentsView, ipcMain, dialog, shell, clipboard } = require('electron');
const fs = require('fs'), path = require('path'), { spawn } = require('child_process');
const IDS = [], NAMES = {};
const BUILTIN = { chatgpt: 'ChatGPT', gemini: 'Gemini', claude: 'Claude' };
const IDLE_MS = 90000, MAX_MS = 360000, SIDE = 240;
const views = {};
let win, shown = null, S = null, ctl = {}, recover = null, running = false, executing = false;
app.commandLine.appendSwitch('disable-features', 'CalculateNativeWinOcclusion');

const data = (...p) => path.join(app.getPath('userData'), ...p);
const emit = (type, payload) => win && !win.isDestroyed() && win.webContents.send('event', { type, ...payload });
const sleep = (ms) => new Promise(r => setTimeout(r, ms));
const status = (text) => emit('status', { text });
function config() {
  const file = data('selectors.json');
  if (!fs.existsSync(file)) fs.copyFileSync(path.join(__dirname, 'selectors.json'), file);
  return JSON.parse(fs.readFileSync(file, 'utf8'));
}
function save() {
  fs.mkdirSync(data('history'), { recursive: true });
  fs.writeFileSync(data('history', S.id + '.json'), JSON.stringify(S, null, 2));
}
const brief = (t) => { const a = t.split(/^\W*INTI\b[ \t*]*:?/im); return (a.length > 1 && a.at(-1).trim()) || t; };
function post(who, text, role = '') {
  const m = { who, role, text, at: Date.now() };
  if (Object.values(NAMES).includes(who) && brief(text) !== text) m.brief = brief(text);
  S.messages.push(m); save(); emit('message', { m });
}
function setState(state) { S.state = state; save(); emit('state', { state, max: S.max }); }

function addView(id, c) {
  IDS.push(id); NAMES[id] = c.name || BUILTIN[id] || id;
  views[id] = new WebContentsView({ webPreferences: { partition: 'persist:' + id, sandbox: true, backgroundThrottling: false } });
  win.contentView.addChildView(views[id]);
  views[id].webContents.loadURL(c.url).catch(() => {});
}
function layout() {
  const [w, h] = win.getContentSize();
  for (const id of IDS) views[id].setBounds(id === shown
    ? { x: SIDE, y: 0, width: w - SIDE, height: h }
    : { x: -20000, y: 0, width: 1200, height: 900 });
}
const run = (id, fn, arg) => views[id].webContents.executeJavaScript(`(${fn})(${JSON.stringify(arg)})`, true);

// Fungsi berikut dijalankan di dalam halaman web AI
function pageFocus(c) {
  const el = c.input.map(s => document.querySelector(s)).find(Boolean);
  if (!el) return false;
  el.focus();
  if (el.select) el.select(); else getSelection().selectAllChildren(el);
  return true;
}
function pageSend(c) {
  const b = c.send.map(s => document.querySelector(s)).find(Boolean);
  if (!b || b.disabled || b.getAttribute('aria-disabled') === 'true') return false;
  b.click(); return true;
}
function pageRead(c) {
  let list = [];
  for (const s of c.reply) { list = document.querySelectorAll(s); if (list.length) break; }
  const last = list[list.length - 1];
  return {
    count: list.length,
    text: last ? last.innerText.trim() : '',
    code: last ? [...last.querySelectorAll('pre')].map(p => (p.querySelector('code, .cm-content') || p).innerText) : [],
    busy: c.generating.some(s => document.querySelector(s))
  };
}

const interrupted = () => ctl.stop || ctl.skip;
async function ask(id, prompt) {
  const c = config()[id], wc = views[id].webContents;
  let ready = false;
  for (let i = 0; i < 30 && !ready && !interrupted(); i++) {
    ready = await run(id, pageFocus, c);
    if (!ready) await sleep(1000);
  }
  if (interrupted()) return null;
  if (!ready) throw new Error('Kotak input tidak ditemukan. Cek login, CAPTCHA, atau selectors.json.');
  const before = await run(id, pageRead, c);
  wc.focus();
  await wc.insertText(prompt);
  let sent = false;
  for (let i = 0; i < 10 && !sent && !interrupted(); i++) { await sleep(500); sent = await run(id, pageSend, c); }
  win.webContents.focus();
  if (interrupted()) return null;
  if (!sent) throw new Error('Tombol kirim tidak ditemukan.');
  status(`${NAMES[id]} sedang mengetik...`);
  let last = '', stable = 0, changed = Date.now();
  const start = Date.now();
  while (!interrupted()) {
    await sleep(1000);
    const r = await run(id, pageRead, c);
    const fresh = r.text && (r.count > before.count || r.text !== before.text);
    if (r.text !== last) { last = r.text; stable = 0; changed = Date.now(); } else stable++;
    if (fresh && !r.busy && stable >= 4) { status('Menyalin respons...'); return r; }
    if (Date.now() - changed > IDLE_MS || Date.now() - start > MAX_MS) throw new Error('Timeout: tidak ada respons yang selesai.');
  }
  return null;
}

function wrap(id, round, final) {
  const me = S.seats[id];
  const prev = S.messages.slice((S.seen ||= {})[id] || 0)
    .filter(m => m.who !== NAMES[id] && m.who !== 'System' && !(m.who === 'User' && m.text === S.topic))
    .map(m => m.who === 'User' ? `[ARAHAN OWNER, wajib diikuti]\n${m.text}` : `[INTI dari ${m.who} (${m.role})]\n${m.brief || m.text}`).join('\n\n');
  const task = final
    ? `${me.instruction}\nIni giliran terakhir. Tulis "Keputusan Akhir" lalu "Rencana Eksekusi" berupa daftar langkah bernomor. Hanya jika perlu aksi di PC Windows, tambahkan SATU blok kode powershell yang aman.`
    : `${me.instruction}\nJawab hanya intinya, tanpa basa-basi dan tanpa mengulang yang sudah disepakati. Awali dengan baris "INTI:" lalu maksimal 5 poin pendek. Sebutkan keputusan, alasan penting, dan hal yang belum beres.`;
  return `[KONTEKS DISKUSI]\nTopik Utama: ${S.topic}\nRonde: ${round}/${S.max}\n\n${prev}\n\n[TUGAS KAMU sebagai ${NAMES[id]} (${me.role})]\n${task}`;
}

async function discuss() {
  running = true; ctl = {};
  const order = IDS.filter(id => S.seats[id]?.on);
  setState('DISCUSSING');
  while (S.next < S.max * order.length && !ctl.stop) {
    if (ctl.pause) { status('Dijeda'); await sleep(500); continue; }
    const forced = S.forced; S.forced = null;
    const id = forced || order[S.next % order.length], round = Math.floor(S.next / order.length) + 1;
    const final = !forced && S.next === S.max * order.length - 1;
    const mark = S.messages.length, prompt = wrap(id, Math.min(round, S.max), final);
    ctl.skip = false;
    status(`Meneruskan ke ${NAMES[id]}...`);
    let reply = null;
    try { reply = await ask(id, prompt); }
    catch (e) {
      post('System', `${NAMES[id]}: ${e.message}`);
      emit('error', { name: NAMES[id], prompt });
      const a = await new Promise(r => { recover = r; });
      recover = null; emit('recovered');
      if (a.action === 'retry') { S.forced = forced; continue; }
      if (a.action === 'manual') reply = { text: a.text, code: [...a.text.matchAll(/```\w*\n([\s\S]*?)```/g)].map(m => m[1]) };
    }
    if (ctl.stop) break;
    if (reply) {
      S.seen[id] = mark;
      post(NAMES[id], reply.text, S.seats[id].role);
      if (final) S.plan = { text: reply.text, script: (reply.code[0] || '').trim() };
    } else post('System', `Giliran ${NAMES[id]} dilewati.`);
    if (!forced) S.next++;
    save();
  }
  running = false; status('');
  if (ctl.stop) { post('System', 'Diskusi dihentikan.'); return setState('IDLE'); }
  if (!S.plan) {
    const m = [...S.messages].reverse().find(x => !['User', 'System'].includes(x.who));
    if (!m) return setState('IDLE');
    S.plan = { text: m.text, script: '' };
  }
  setState('WAITING_APPROVAL'); emit('plan', S.plan);
}

async function execute(script) {
  if (executing || running || !S || S.state !== 'WAITING_APPROVAL') return;
  if (!script.trim() || script.length > 3000) return emit('log', { text: 'Skrip kosong atau lebih dari 3000 karakter.\n' });
  executing = true;
  const ok = await dialog.showMessageBox(win, { type: 'warning', buttons: ['Batal', 'Jalankan'], defaultId: 0, cancelId: 0,
    message: 'Jalankan skrip ini dengan PowerShell di PC kamu?', detail: script });
  if (ok.response !== 1) { executing = false; return; }
  const dir = data('workspace'); fs.mkdirSync(dir, { recursive: true });
  const file = data('last-script.ps1'); fs.writeFileSync(file, '\ufeff' + script);
  let out = '';
  const log = (d) => { out = (out + d).slice(-20000); emit('log', { text: String(d) }); };
  const p = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', file], { cwd: dir, windowsHide: true });
  const timer = setTimeout(() => spawn('taskkill', ['/pid', String(p.pid), '/t', '/f']), 120000);
  p.stdout.on('data', log); p.stderr.on('data', log); p.on('error', e => log(e.message));
  p.on('close', code => { clearTimeout(timer); executing = false; post('System', `Eksekusi selesai (exit ${code}).\n${script}\n---\n${out}`); });
}

const api = {
  members: () => IDS.map(id => ({ id, name: NAMES[id] })),
  add({ name, url }) {
    const id = String(name).toLowerCase().replace(/[^a-z0-9]/g, '');
    if (!/^[\w .-]{2,20}$/.test(name) || !id || ['user', 'system', 'constructor'].includes(id) || IDS.includes(id)) return 'Nama harus unik, 2 sampai 20 huruf/angka.';
    if (!/^https:\/\/\S+$/.test(url) || !URL.canParse(url)) return 'Alamat harus diawali https://';
    const cfg = config();
    cfg[id] = { name, url,
      input: ['textarea', "div[contenteditable='true']"],
      send: ["button[aria-label*='Send']", "button[data-testid*='send']", "button[type='submit']"],
      generating: ["button[aria-label*='Stop']"],
      reply: ["[data-message-author-role='assistant']", '.markdown', '.prose', "[class*='markdown']"] };
    fs.writeFileSync(data('selectors.json'), JSON.stringify(cfg, null, 2));
    addView(id, cfg[id]); layout();
    return '';
  },
  async start({ topic, max, seats }) {
    if (running || executing || !topic.trim() || !IDS.some(id => seats[id]?.on)) return false;
    running = true;
    S = { id: String(Date.now()), topic: topic.trim(), max: Math.min(Math.max(+max || 2, 1), 10), seats, next: 0, messages: [], plan: null, state: 'IDLE' };
    emit('reset'); post('User', S.topic);
    status('Menyiapkan chat baru...');
    const cfg = config();
    await Promise.allSettled(IDS.filter(id => seats[id]?.on).map(id => views[id].webContents.loadURL(cfg[id].url)));
    discuss().catch(e => { running = false; status(e.message); });
    return true;
  },
  say(text) {
    if (!S || executing || !text.trim()) return false;
    post('User', text.trim());
    const tag = IDS.find(id => text.toLowerCase().includes('@' + id));
    if (tag && S.seats[tag]?.on) S.forced = tag;
    if (!running && S.state === 'WAITING_APPROVAL') { S.max++; S.plan = null; discuss().catch(e => { running = false; status(e.message); }); }
    return true;
  },
  ctl(cmd) {
    ctl.pause = cmd === 'pause' ? true : cmd === 'resume' ? false : ctl.pause;
    if (cmd === 'stop' || cmd === 'skip') { ctl[cmd] = true; recover?.({ action: cmd }); }
  },
  recover: (a) => recover?.(a),
  extend() { if (!running && !executing && S?.state === 'WAITING_APPROVAL') { S.max++; S.plan = null; discuss(); } },
  view(id) { shown = IDS.includes(id) ? id : null; layout(); },
  exec: execute,
  copy: (t) => clipboard.writeText(t),
  selectors: () => { config(); shell.openPath(data('selectors.json')); },
  history() {
    try { return fs.readdirSync(data('history')).sort().reverse().slice(0, 30).map(f => {
      const j = JSON.parse(fs.readFileSync(data('history', f), 'utf8'));
      return { id: j.id, topic: j.topic };
    }); } catch { return []; }
  },
  load(id) {
    if (running || executing || !/^\d+$/.test(id)) return;
    S = JSON.parse(fs.readFileSync(data('history', id + '.json'), 'utf8'));
    emit('reset'); S.messages.forEach(m => emit('message', { m }));
    emit('state', { state: S.state, max: S.max });
    if (S.state === 'WAITING_APPROVAL') emit('plan', S.plan);
  }
};

if (!app.requestSingleInstanceLock()) app.quit();
else app.whenReady().then(() => {
  app.userAgentFallback = `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${process.versions.chrome.split('.')[0]}.0.0.0 Safari/537.36`;
  win = new BrowserWindow({ width: 1280, height: 820, minWidth: 900, minHeight: 600, backgroundColor: '#171a21', autoHideMenuBar: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js'), sandbox: true } });
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
  const cfg = config();
  for (const [id, c] of Object.entries(cfg)) addView(id, c);
  layout(); win.on('resize', layout);
  ipcMain.handle('api', (e, name, arg) => {
    if (e.sender === win.webContents && Object.hasOwn(api, name)) return api[name](arg);
  });
  app.on('second-instance', () => win.focus());
});
app.on('window-all-closed', () => app.quit());
