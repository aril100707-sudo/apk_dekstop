const { spawn } = require('child_process');
const fs = require('fs'), path = require('path');

module.exports = (profile) => {
  let proc = null, ready = null, seq = 0;
  const pending = new Map(), tabs = {};
  const exe = () => {
    const file = [process.env.ProgramFiles, process.env['ProgramFiles(x86)'], process.env.LOCALAPPDATA]
      .filter(Boolean).map(d => path.join(d, 'Google', 'Chrome', 'Application', 'chrome.exe')).find(f => fs.existsSync(f));
    if (!file) throw new Error('Google Chrome tidak ditemukan.');
    return file;
  };
  const base = [`--user-data-dir=${profile}`, '--no-first-run', '--no-default-browser-check', '--disable-background-mode'];
  const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
    if (!proc) return reject(new Error('Chrome tertutup.'));
    const id = ++seq;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error('Chrome tidak merespons.')); }, 20000);
    pending.set(id, { resolve, reject, timer });
    proc.stdio[3].write(JSON.stringify({ id, method, params, sessionId }) + '\0');
  });
  function reset(dead) {
    if (dead !== proc) return;
    proc = ready = null;
    for (const p of pending.values()) { clearTimeout(p.timer); p.reject(new Error('Chrome tertutup.')); }
    pending.clear();
    for (const k of Object.keys(tabs)) delete tabs[k];
  }
  function onMessage(m) {
    if (m.method === 'Target.detachedFromTarget') {
      for (const k of Object.keys(tabs)) if (tabs[k] === m.params.sessionId) delete tabs[k];
    }
    const p = pending.get(m.id);
    if (!p) return;
    pending.delete(m.id); clearTimeout(p.timer);
    m.error ? p.reject(new Error(m.error.message)) : p.resolve(m.result);
  }
  function connect() {
    return ready ||= (async () => {
      const child = proc = spawn(exe(), [...base, '--remote-debugging-pipe', '--disable-background-timer-throttling',
        '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', 'about:blank'],
        { stdio: ['ignore', 'ignore', 'ignore', 'pipe', 'pipe'] });
      let buffer = '';
      child.stdio[4].setEncoding('utf8').on('data', (chunk) => {
        const parts = (buffer + chunk).split('\0');
        buffer = parts.pop();
        parts.forEach(t => onMessage(JSON.parse(t)));
      });
      child.stdio[3].on('error', () => reset(child));
      child.on('error', () => reset(child));
      child.on('exit', () => reset(child));
      try { await send('Browser.getVersion'); }
      catch { reset(child); child.kill(); throw new Error('Tutup dulu semua jendela Chrome login, lalu coba lagi.'); }
    })().catch(e => { ready = null; throw e; });
  }
  async function page(id, url) {
    await connect();
    if (!tabs[id]) {
      const { targetId } = await send('Target.createTarget', { url });
      tabs[id] = (await send('Target.attachToTarget', { targetId, flatten: true })).sessionId;
    }
    const session = tabs[id];
    return {
      async executeJavaScript(expression) {
        const r = await send('Runtime.evaluate', { expression, returnByValue: true, userGesture: true }, session);
        if (r.exceptionDetails) throw new Error('Skrip halaman gagal. Cek selectors.json.');
        return r.result.value;
      },
      insertText: (text) => send('Input.insertText', { text }, session),
      loadURL: (to) => send('Page.navigate', { url: to }, session),
      focus: () => send('Page.bringToFront', {}, session)
    };
  }
  return {
    connect, page,
    login(url) {
      if (proc) return false;
      spawn(exe(), [...base, url], { detached: true, stdio: 'ignore' }).unref();
      return true;
    },
    close: () => proc ? send('Browser.close').catch(() => {}) : Promise.resolve()
  };
};
