const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...kids) => { const n = Object.assign(document.createElement(tag), props); n.append(...kids); return n; };
const DEF = {
  chatgpt: ['ChatGPT', 'Planner', 'Susun rencana dan ide awal yang konkret.'],
  gemini: ['Gemini', 'Critic / Reviewer', 'Cari celah, risiko, dan validasi logika.'],
  claude: ['Claude', 'Finalizer', 'Rapikan hasil diskusi menjadi rencana yang siap dieksekusi.']
};
const COLORS = { chatgpt: '#35c49a', gemini: '#6ea8ff', claude: '#e59a6f' };
const color = (id) => COLORS[id] || `hsl(${[...id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7)} 65% 70%)`;
const key = (name) => name.toLowerCase().replace(/[^a-z0-9]/g, '');
const avatar = (name) => { const a = el('div', { className: 'av', textContent: name[0].toUpperCase() }); a.style.background = color(key(name)); return a; };
let saved = {};
try { saved = JSON.parse(localStorage.seats || '{}'); } catch {}
const inputs = {};
const seats = () => Object.fromEntries(Object.entries(inputs).map(([id, f]) =>
  [id, { on: f.on.checked, role: f.role.value, instruction: f.instruction.value }]));
const remember = () => { localStorage.seats = JSON.stringify(seats()); };

async function members() {
  for (const { id, name } of await api.call('members')) {
    if (inputs[id]) continue;
    const [, role, instruction] = DEF[id] || [name, 'Anggota', 'Tanggapi pendapat anggota lain dengan sudut pandangmu.'];
    const s = saved[id] || { on: true, role, instruction };
    const f = inputs[id] = {
      on: el('input', { type: 'checkbox', checked: s.on }),
      role: el('input', { className: 'wide', value: s.role }),
      instruction: el('textarea', { className: 'wide', rows: 3, value: s.instruction })
    };
    $('seats').append(el('div', { className: 'member' },
      el('div', { className: 'row' }, avatar(name), el('span', { textContent: name }), f.on),
      el('details', {}, el('summary', { textContent: 'Peran dan login' }), f.role, f.instruction,
        el('button', { className: 'wide', textContent: 'Login / buka di Chrome', onclick: () => api.call('view', id) }))));
  }
}
$('add').onclick = async () => {
  remember();
  $('addErr').textContent = await api.call('add', { name: $('aiName').value.trim(), url: $('aiUrl').value.trim() });
  if (!$('addErr').textContent) { $('aiName').value = $('aiUrl').value = ''; members(); }
};

async function history() {
  const list = await api.call('history');
  $('hist').replaceChildren(...list.map(h => el('button', { className: 'wide', textContent: '# ' + h.topic, onclick: () => api.call('load', h.id) })));
}
let fresh = true, sending = false;
async function send() {
  const text = $('topic').value;
  if (!text.trim() || sending) return;
  sending = true; remember(); api.call('view', null);
  const ok = fresh ? await api.call('start', { topic: text, max: $('max').value, seats: seats() }) : await api.call('say', text);
  if (ok) $('topic').value = '';
  sending = false;
}
$('say').onclick = send;
$('topic').onkeydown = (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(); } };
$('new').onclick = () => { api.call('ctl', 'stop'); api.call('view', null); fresh = true; $('chat').replaceChildren(); $('final').hidden = true; $('topic').focus(); };
$('back').onclick = () => api.call('view', null);
$('sel').onclick = () => api.call('selectors');
$('extend').onclick = () => api.call('extend');
$('exec').onclick = () => { $('log').textContent = ''; api.call('exec', $('script').value); };
$('copyPlan').onclick = () => api.call('copy', $('plan').textContent);
let prompt_ = '';
$('copyPrompt').onclick = () => api.call('copy', prompt_);
document.querySelectorAll('[data-c]').forEach(b => b.onclick = () => api.call('ctl', b.dataset.c));
document.querySelectorAll('[data-r]').forEach(b => b.onclick = () => {
  const text = $('manual').value.trim();
  if (b.dataset.r === 'manual' && !text) return;
  api.call('recover', { action: b.dataset.r, text });
});

api.on((e) => {
  if (e.type === 'reset') { fresh = false; $('chat').replaceChildren(); $('log').textContent = ''; $('final').hidden = $('err').hidden = true; }
  if (e.type === 'message') {
    const { who, role, text, brief } = e.m;
    const body = [brief || text, ...(brief ? [el('details', {}, el('summary', { textContent: 'Balasan lengkap' }), text)] : [])];
    const name = el('b', { textContent: role ? `${who} (${role})` : who });
    name.style.color = color(key(who));
    $('chat').append(who === 'System' ? el('div', { className: 'sys', textContent: text })
      : who === 'User' ? el('div', { className: 'msg me' }, el('div', { className: 'bubble' }, ...body))
      : el('div', { className: 'msg' }, avatar(who), el('div', { className: 'bubble' }, name, ...body)));
    $('chat').scrollTop = $('chat').scrollHeight;
  }
  if (e.type === 'status') $('status').textContent = e.text;
  if (e.type === 'state') {
    fresh = e.state === 'IDLE';
    if (e.state !== 'WAITING_APPROVAL') $('final').hidden = true;
    if (e.state !== 'DISCUSSING') history();
  }
  if (e.type === 'plan') { $('plan').textContent = e.text; $('script').value = e.script; $('final').hidden = false; }
  if (e.type === 'error') { prompt_ = e.prompt; $('errText').textContent = `${e.name} gagal merespons. Pilih Retry, Skip Turn, atau tempel manual.`; $('manual').value = ''; $('err').hidden = false; }
  if (e.type === 'recovered') $('err').hidden = true;
  if (e.type === 'log') $('log').textContent += e.text;
});
members();
history();
