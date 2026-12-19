// extras.js — call sites in the source for the flow, notes (comment mode), project panel
(function(){
const CV = window.CV, S = CV.S, $ = id => document.getElementById(id);
const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const HL = window.CSS && CSS.highlights && window.Highlight ? CSS.highlights : null;
const fidOf = id => CV.D.N[id].k === 's' ? CV.D.fileOf[id] : id;
let mx = 0, my = 0; document.addEventListener('mousemove', e => { mx = e.clientX; my = e.clientY; }, true);
const lineEls = () => { const m = []; $('focus').querySelectorAll('.ln[data-l]').forEach(e => { m[+e.dataset.l] = e; }); return m; };

// ---------- call sites: where the selected function calls what the flow shows ----------
let calls = new Map(), callNames = new Map(), hotId = null;
function markCalls(){ calls = new Map(); callNames = new Map(); hot(null); if (HL) HL.delete('calls');
  const D = CV.D; renderNav(); if (!D || S.sel == null || !$('focus').dataset.src) return; const N = D.N, o = N[S.sel]; if (o.k !== 's' || !(o.sk === 'fn' || o.sk === 'method')) return;
  for (const t of CV.Entry.callees(S.sel)) { const nm = N[t].n.split(/[.:]/).pop(); if (!callNames.has(nm)) callNames.set(nm, t); }
  if (!callNames.size) return; const els = lineEls(), all = [];
  for (let L = o.a; L <= o.b; L++) { const el = els[L]; if (!el || !el.lastElementChild) continue; const w = document.createTreeWalker(el.lastElementChild, NodeFilter.SHOW_TEXT); let n;
    while ((n = w.nextNode())) { const pc = n.parentElement.className || ''; if (/t-c|t-s/.test(pc)) continue; const re = /[A-Za-z_][A-Za-z0-9_]*/g; let m;
      while ((m = re.exec(n.data))) { const id = callNames.get(m[0]); if (id == null) continue; if (L === o.a && m[0] === o.n.split(/[.:]/).pop()) continue; const r = document.createRange(); r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length); all.push(r); let c = calls.get(id); if (!c) calls.set(id, c = { ranges: [], lines: [] }); c.ranges.push(r); if (!c.lines.includes(el)) c.lines.push(el); } } }
  if (HL && all.length) HL.set('calls', new Highlight(...all)); if (pendingHot != null) { const p = pendingHot; pendingHot = null; hot(p); } }
function hot(id){ if (hotId === id) return; hotId = id; document.querySelectorAll('.ln.callhot').forEach(e => e.classList.remove('callhot')); if (HL) HL.delete('callhot'); const c = id != null && calls.get(id); if (!c) return;
  if (HL) HL.set('callhot', new Highlight(...c.ranges)); c.lines.forEach(e => e.classList.add('callhot'));
  const f = $('focus'), fr = f.getBoundingClientRect(), hd = $('fhead') ? $('fhead').offsetHeight : 0; if (!c.lines.some(e => { const r = e.getBoundingClientRect(); return r.top > fr.top + hd && r.bottom < fr.bottom; })) f.scrollTop = Math.max(0, c.lines[0].offsetTop - hd - 80); }
document.addEventListener('mouseover', e => { if (!S.entryOn || !e.target.closest || !e.target.closest('#entry')) return; const t = e.target.closest('#entry [data-entry]'); hot(t ? +t.dataset.entry : null); });
function wordAt(x, y){ let node, off; if (document.caretPositionFromPoint) { const p = document.caretPositionFromPoint(x, y); if (!p) return null; node = p.offsetNode; off = p.offset; } else if (document.caretRangeFromPoint) { const r = document.caretRangeFromPoint(x, y); if (!r) return null; node = r.startContainer; off = r.startOffset; } if (!node || node.nodeType !== 3) return null; const t = node.data, w = c => /[A-Za-z0-9_]/.test(c); let a = off, b = off; while (a > 0 && w(t[a - 1])) a--; while (b < t.length && w(t[b])) b++; return a === b ? null : t.slice(a, b); }
let hovEl = null;
document.addEventListener('mousemove', e => { if (!S.entryOn || !callNames.size) { if (hovEl) { hovEl.classList.remove('hov'); hovEl = null; } return; } let id = null; if (e.target.closest && e.target.closest('#focus .ln.hl')) { const w = wordAt(e.clientX, e.clientY); if (w && callNames.has(w)) id = callNames.get(w); }
  const el = id == null ? null : document.querySelector('#echart svg text.fn[data-entry="' + id + '"]'); if (el === hovEl) return; if (hovEl) hovEl.classList.remove('hov'); hovEl = el; if (el) el.classList.add('hov'); });

// ---------- call navigation: step to who calls this, or to what it calls ----------
let pendingHot = null, nav = null;
const short = n => n.split(/[.:]/).pop();
function navInfo(){ const D = CV.D; if (!D || S.sel == null) return null; const N = D.N, id = S.sel, o = N[id]; if (o.k !== 's' || !(o.sk === 'fn' || o.sk === 'method')) return null; const l = CV.Entry.links(id);
  const prev = S.trailPos > 0 ? S.trail[S.trailPos - 1] : null, inn = [...new Set(l.inn)].sort((a, b) => ((b === l.parent) - (a === l.parent)) || ((b === prev) - (a === prev)) || ((N[a].test ? 1 : 0) - (N[b].test ? 1 : 0)));
  const src = D.src.get(D.fileOf[id]), pos = new Map(); if (src) for (const t of l.out) { const re = new RegExp('(^|[^A-Za-z0-9_])' + short(N[t].n).replace(/[^A-Za-z0-9_]/g, '.') + '([^A-Za-z0-9_]|$)'); let p = 1e9; for (let L = o.a; L <= o.b && L <= src.length; L++) if (re.test(src[L - 1])) { p = L; break; } pos.set(t, p); }
  const out = [...new Set(l.out)].sort((a, b) => ((b === l.next) - (a === l.next)) || ((pos.get(a) || 0) - (pos.get(b) || 0))); return { id, inn, out }; }
function renderNav(){ const el = $('callnav'); nav = navInfo(); closePop(); if (!el) return; if (!nav) { el.innerHTML = ''; return; } const N = CV.D.N, b = (k, a) => a.length ? '<button data-callnav="' + k + '" title="' + (k === 'in' ? '← key' : '→ key') + '">' + (k === 'in' ? '← called by <b>' : 'calls <b>') + esc(short(N[a[0]].n)) + '</b>' + (a.length > 1 ? ' +' + (a.length - 1) : '') + (k === 'out' ? ' →' : '') + '</button>' : '<span class="none">' + (k === 'in' ? 'nothing calls this' : 'calls nothing else') + '</span>';
  el.innerHTML = b('in', nav.inn) + b('out', nav.out); }
function closePop(){ const p = $('navpop'); if (p) p.style.display = 'none'; }
function goCall(side, target){ const from = S.sel; closePop(); if (side === 'in') pendingHot = from; CV.focus(target); }
function callNav(side, menu){ if (!nav || nav.id !== S.sel) nav = navInfo(); if (!nav) return; const a = side === 'in' ? nav.inn : nav.out; if (!a.length) return; if (!menu || a.length === 1) return goCall(side, a[0]);
  const N = CV.D.N, p = $('navpop'); p.innerHTML = '<h6>' + (side === 'in' ? a.length + ' callers' : a.length + ' calls, in order') + '</h6>' + a.slice(0, 200).map(t => '<button data-navgo="' + t + '" data-side="' + side + '">' + esc(N[t].n) + '<span>' + esc(N[CV.D.fileOf[t]].path) + '</span></button>').join(''); p.style.display = 'flex'; p.style.left = Math.max(8, Math.min(innerWidth - 540, mx - 20)) + 'px'; p.style.top = Math.min(innerHeight - 340, my + 14) + 'px'; }
CV.callNav = side => callNav(side, false);

// ---------- history: back and forward over selection, panels and flow start ----------
const hist = []; let hpos = -1, restoring = false;
const snap = () => ({ sel: S.sel, P: Object.assign({}, S.P), root: S.entry ? S.entry.root : null, depth: S.entry ? S.entry.depth : 3 });
const same = (a, b) => a && b && a.sel === b.sel && a.root === b.root && a.depth === b.depth && ['tree', 'map', 'flow', 'source'].every(k => a.P[k] === b.P[k]);
function renderHist(){ const el = $('hist'); if (el) el.innerHTML = '<button data-hist="-1" title="back (alt ←, ⌘[, backspace)"' + (hpos > 0 ? '' : ' disabled') + '>←</button><button data-hist="1" title="forward (alt →, ⌘], shift backspace)"' + (hpos < hist.length - 1 ? '' : ' disabled') + '>→</button>'; }
function record(){ if (restoring || !CV.D) return; const s = snap(); if (same(s, hist[hpos])) return; hist.length = hpos + 1; hist.push(s); if (hist.length > 200) hist.shift(); hpos = hist.length - 1; renderHist(); }
function histGo(d){ const i = hpos + d; if (i < 0 || i >= hist.length || !CV.D) return; hpos = i; const s = hist[i]; restoring = true; let ch = false; for (const k in s.P) if (S.P[k] !== s.P[k]) { S.P[k] = s.P[k]; ch = true; }
  if (S.P.flow) { S.entry = S.entry || { root: null, depth: 3, open: null }; if (s.root != null) { S.entry.root = s.root; S.entry.depth = s.depth; } S.entry.lastPick = s.sel; S.entry.more = null; if (!S.entryOn) CV.Entry.open(); } else if (S.entryOn) CV.Entry.close();
  if (s.sel == null || !CV.D.N[s.sel]) { if (S.sel != null) CV.deselect(); else if (S.P.flow) CV.Entry.render(); } else CV.focus(s.sel, { noTrail: true });
  if (ch) { if (S.P.tree) CV.treeInit(); CV.applyPanels(); CV.renderTop(); if (S.P.tree) CV.renderTree(); }
  renderHist(); setTimeout(() => { restoring = false; }, 200); }
CV.Hist = { go: histGo };
let recT = 0; const later = () => { clearTimeout(recT); recT = setTimeout(record, 160); };
document.addEventListener('click', later); document.addEventListener('keyup', later); document.addEventListener('pointerup', later); document.addEventListener('input', later);
document.addEventListener('keydown', e => { if (e.target.closest && e.target.closest('#note,#jump')) return; const b = (e.altKey && e.key === 'ArrowLeft') || (e.metaKey && e.key === '['), f = (e.altKey && e.key === 'ArrowRight') || (e.metaKey && e.key === ']'); if (b || f) { e.preventDefault(); e.stopPropagation(); histGo(b ? -1 : 1); } }, true);
document.addEventListener('mouseup', e => { if (e.button === 3 || e.button === 4) { e.preventDefault(); histGo(e.button === 3 ? -1 : 1); } });

// ---------- notes: press c, click anything, say what is unclear ----------
let notes = [];
const nkey = () => 'atlas-notes-' + CV.D.repo.name;
function loadNotes(){ try { notes = JSON.parse(localStorage.getItem(nkey()) || '[]').filter(n => CV.D.N[n.id]); } catch (e) { notes = []; } }
function saveNotes(){ try { localStorage.setItem(nkey(), JSON.stringify(notes)); } catch (e) {} }
function where(n){ const N = CV.D.N, o = N[n.id]; if (o.k === 's') return N[CV.D.fileOf[n.id]].path + ':' + (n.line || o.a) + '  ' + o.n; if (o.k === 'f') { let s = o.path + (n.line ? ':' + n.line : ''); if (n.line) { const y = CV.symAtLine(n.id, n.line); if (y >= 0) s += '  ' + N[y].n; } return s; } const p = CV.pathOf(n.id).slice(1).map(CV.label).join('/'); return (p || CV.D.repo.name) + '/'; }
const asText = () => notes.map(n => '- ' + where(n).replace('  ', ' (') + (where(n).includes('  ') ? ')' : '') + ' — ' + n.text.replace(/\n/g, ' ')).join('\n');
function renderTools(){ const el = $('tools'); if (!el || !CV.D) return; el.innerHTML = '<button data-tool="comment" class="' + (S.commenting ? 'on' : '') + '" title="comment mode: click anything and write a note (c)">comment' + (notes.length ? ' <b>' + notes.length + '</b>' : '') + '</button><button data-tool="project" title="index health, language servers, connections, notes">project</button>'; }
function decorate(){ const f = $('focus'); f.querySelectorAll('.nrow').forEach(e => e.remove()); if (!CV.D || S.sel == null) return; const fid = CV.D.N[S.sel].k === 'd' ? -1 : fidOf(S.sel); let els = null;
  notes.forEach((n, i) => { const nf = CV.D.N[n.id].k === 'd' ? -2 : fidOf(n.id); const top = n.id === S.sel && !n.line; if (nf !== fid && !top) return; const line = n.line || (CV.D.N[n.id].k === 's' ? CV.D.N[n.id].a : 0); const d = document.createElement('div'); d.className = 'nrow'; d.dataset.note = i; d.textContent = n.text;
    if (line && f.dataset.src) { els = els || lineEls(); if (els[line]) { els[line].after(d); return; } } if (top || !line) { d.classList.add('top'); const h = $('fhead'); if (h) h.after(d); } }); }
function toggle(on){ S.commenting = on == null ? !S.commenting : !!on; document.body.classList.toggle('commenting', S.commenting); $('cbar').innerHTML = 'Comment mode — click a line, a function, a file or a place on the map and write what is unclear · <kbd>esc</kbd> to leave'; if (!S.commenting) closeNote(); renderTools(); }
let cur = null;
function at(t){ const N = CV.D.N; if (t.idx != null) cur = { idx: t.idx }; else { let idx = notes.findIndex(n => n.id === t.id && (n.line || 0) === (t.line || 0)); cur = idx >= 0 ? { idx } : { id: t.id, line: t.line || 0 }; }
  const n = cur.idx != null ? notes[cur.idx] : cur, el = $('note'); el.innerHTML = '<div class="at">' + esc(where(n)) + '</div><textarea placeholder="What is unclear here? What needs explaining?"></textarea><div class="h"><kbd>⏎</kbd> save · <kbd>esc</kbd> cancel' + (cur.idx != null ? ' · clear the text to delete' : '') + '</div>';
  el.style.display = 'block'; el.style.left = Math.max(8, Math.min(innerWidth - 340, mx + 12)) + 'px'; el.style.top = Math.max(8, Math.min(innerHeight - 150, my + 12)) + 'px'; const ta = el.querySelector('textarea'); ta.value = cur.idx != null ? n.text : ''; setTimeout(() => ta.focus(), 0); }
function closeNote(){ const ta = $('note').querySelector('textarea'); if (ta) ta.blur(); $('note').innerHTML = ''; $('note').style.display = 'none'; cur = null; }
function commit(){ if (!cur) return; const ta0 = $('note').querySelector('textarea'); if (!ta0) return; const v = ta0.value.trim(); if (cur.idx != null) { if (v) notes[cur.idx].text = v; else notes.splice(cur.idx, 1); } else if (v) notes.push({ id: cur.id, line: cur.line, text: v, t: Date.now() }); saveNotes(); closeNote(); decorate(); renderTools(); }
$('note').addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); commit(); } else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); closeNote(); } });
document.addEventListener('click', e => { const t = e.target; if (!t.closest || !CV.D) return; if (t.closest('#note')) return;
  const hb = t.closest('[data-hist]'); if (hb) { e.stopPropagation(); return histGo(+hb.dataset.hist); }
  const cn = t.closest('[data-callnav]'); if (cn) { e.stopPropagation(); return callNav(cn.dataset.callnav, true); }
  const ng = t.closest('[data-navgo]'); if (ng) { e.stopPropagation(); return goCall(ng.dataset.side, +ng.dataset.navgo); }
  if ($('navpop').style.display === 'flex') closePop();
  const tool = t.closest('[data-tool]'); if (tool) { e.stopPropagation(); return tool.dataset.tool === 'comment' ? toggle() : project(); }
  const nr = t.closest('.nrow[data-note]'); if (nr) { e.stopPropagation(); e.preventDefault(); return at({ idx: +nr.dataset.note }); }
  const go = t.closest('[data-notego]'); if (go) { e.stopPropagation(); const n = notes[+go.dataset.notego]; $('help').style.display = 'none'; if (n) { CV.focus(n.id); if (n.line) setTimeout(() => { const el = lineEls()[n.line]; if (el) $('focus').scrollTop = Math.max(0, el.offsetTop - 160); }, 400); } return; }
  if (!S.commenting) { if ($('note').style.display === 'block') closeNote(); return; }
  if (t.closest('#top') || t.closest('#help')) return; if (t.id === 'map') return;
  const ln = t.closest('#focus .ln[data-l]'); let tg = null;
  if (ln && S.sel != null && CV.D.N[S.sel].k !== 'd') tg = { id: fidOf(S.sel), line: +ln.dataset.l };
  else { const el = t.closest('[data-entry],[data-tree],[data-id]'); if (el) { const id = +(el.dataset.entry || el.dataset.tree || el.dataset.id); if (CV.D.N[id]) tg = { id }; } }
  e.stopPropagation(); e.preventDefault(); if (tg) at(tg); else closeNote(); }, true);

// ---------- project: what the index knows, and what is (not) connected ----------
function project(){ const D = CV.D, N = D.N, L = new Map(); let syms = 0, linked = 0, nosrc = 0, gen = 0;
  for (const o of N) { if (o.k === 'f') { const k = (o.lang || 'other').replace('other:', '.'); let e = L.get(k); if (!e) L.set(k, e = { files: 0, lines: 0, syms: 0 }); e.files++; e.lines += o.lines; e.syms += o.syms.length; if (o.nosrc) nosrc++; if (o.gen) gen++; } else if (o.k === 's') { syms++; if (D.symIn.has(o.id) || D.symOut.has(o.id)) linked++; } }
  let refs = 0; for (const m of D.symOut.values()) refs += m.size; const st = CV.Entry && CV.Entry.stats(), files = [...L.values()].reduce((a, e) => a + e.files, 0);
  const langs = [...L].sort((a, b) => b[1].lines - a[1].lines), main = langs.filter(([k, e]) => e.syms > 0), rest = langs.length - main.length;
  const row = (c, a, b) => '<tr><td><span class="st ' + c + '"></span>' + a + '</td><td class="q">' + b + '</td></tr>';
  let h = '<div class="pj"><h3>' + esc(D.repo.name) + '</h3><p>Snapshot at <b>' + esc(D.repo.head || '?') + '</b> · ' + CV.fmt(D.repo.totalLines) + ' lines · ' + files + ' files · ' + CV.fmt(syms) + ' symbols. This prototype reads a prebuilt index; nothing here is live.</p>';
  h += '<h4>Index checks</h4><table>' + row(nosrc ? 'warn' : 'ok', 'Source text', nosrc ? (files - nosrc) + ' of ' + files + ' files bundled; ' + nosrc + ' large generated files left out' : 'bundled for all ' + files + ' files')
    + row(syms ? 'ok' : 'warn', 'Symbols', CV.fmt(syms) + ' found; ' + Math.round(100 * linked / Math.max(1, syms)) + '% have at least one reference in or out')
    + row(refs ? 'ok' : 'warn', 'References', CV.fmt(refs) + ' symbol-to-symbol links, inferred by name (not by a language server)')
    + (st ? row(st.gate ? 'ok' : 'warn', 'Call graph', CV.fmt(st.edges) + ' calls' + (st.gate ? '; ' + CV.fmt(st.dropped) + ' dropped because the caller does not import the target' : '; import check not usable for this repository') + '; ' + st.hubs + ' shared helpers counted but not followed') : '')
    + row(D.changeFiles && D.changeFiles.length ? 'ok' : 'off', 'Change sets', (D.changeFiles ? D.changeFiles.length : 0) + ' loaded for review') + '</table>';
  h += '<h4>Languages</h4><table>' + main.map(([k, e]) => '<tr><td><span class="st ok"></span>' + esc(k) + '</td><td class="q">' + e.files + ' files · ' + CV.fmt(e.lines) + ' lines · ' + CV.fmt(e.syms) + ' symbols outlined</td><td class="q"><span class="st off"></span>language server not connected</td></tr>').join('') + (rest ? '<tr><td class="q" colspan="3">+ ' + rest + ' other file types without an outline</td></tr>' : '') + '</table>';
  h += '<h4>Connections</h4><table>' + row('off', 'Language servers', 'not connected — the static prototype cannot start them') + row('off', 'MCP', 'not connected') + row('off', 'Live agents', 'none — agent activity will appear here and on the map in the native app') + '</table>';
  h += '<h4>Notes (' + notes.length + ')</h4>' + (notes.length ? notes.map((n, i) => '<button class="nt" data-notego="' + i + '">' + esc(n.text) + '<span>' + esc(where(n)) + '</span></button>').join('') + '<pre title="select and copy to hand these to an agent">' + esc(asText()) + '</pre>' : '<p>None yet. Press <kbd>c</kbd>, then click a line, a function, a file or a place on the map and write what is unclear.</p>');
  $('helpCard').innerHTML = h + '</div>'; $('help').style.display = 'flex'; }

// ---------- wiring ----------
let deb = 0; const refresh = () => { clearTimeout(deb); deb = setTimeout(() => { if (!CV.D) return; decorate(); markCalls(); }, 30); };
new MutationObserver(ms => { if (ms.every(m => [...m.addedNodes, ...m.removedNodes].every(n => n.classList && n.classList.contains('nrow')))) return; refresh(); }).observe($('focus'), { childList: true });
CV.onFlow = refresh;
let lastD = null; setInterval(() => { if (CV.D && CV.D !== lastD && CV.D.repo && CV.D.root) { lastD = CV.D; loadNotes(); renderTools(); refresh(); hist.length = 0; hpos = -1; record(); renderHist(); } }, 300);
CV.Notes = { toggle, at, list: () => notes }; CV.project = project;
})();
