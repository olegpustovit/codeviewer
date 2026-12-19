// review.js — a change set as weather over the same map, walked in story order
(function(){
const CV = window.CV, S = CV.S, $ = id => document.getElementById(id);
const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
let D, N, cache = [];
const LANES = [['contract', 'Contracts', 'types and public signatures — read these first'], ['logic', 'Logic', 'new behaviour, callers before callees, each test after its subject'], ['test', 'Tests', 'tests with no changed subject'], ['config', 'Config & build', ''], ['docs', 'Docs', ''], ['mech', 'Mechanical', 'provably moved, reformatted, imports-only or generated']];
const topOf = s => { while (N[N[s].p].k === 's') s = N[s].p; return s; };
function fileLane(o){ if (o.gen) return 'mech'; const l = o.lang || ''; if (/^other:(md|txt|rst|adoc)$/.test(l)) return 'docs'; if (l.startsWith('other')) return /\.(metal|comp|frag|vert|glsl|wgsl|sql|css|html)$/.test(o.n) ? 'logic' : 'config'; return o.test ? 'test' : 'logic'; }
function build(data, idx){
  const files = new Map(), syms = new Set(), stops = new Map(), lost = [];
  const stopFor = (fid, line) => { let s = CV.symAtLine(fid, Math.min(line, N[fid].lines)); let key = fid; if (s >= 0) { let x = s; for (;;) { syms.add(x); if (N[N[x].p].k !== 's') break; x = N[x].p; } key = x; } let st = stops.get(key); if (!st) stops.set(key, st = { key, id: key, fid, add: 0, del: 0, addL: [], delL: [], done: false }); return st; };
  for (const f of data.files) {
    if (f.id == null || !D.V[f.id]) { lost.push(f); continue; }
    const fid = f.id, cf = { id: fid, path: f.path, status: f.status, add: f.add || 0, del: f.del || 0, ranges: [], dels: [], addSet: new Set(), delMap: new Map(), stops: new Set() }; files.set(fid, cf);
    for (const h of (f.hunks || [])) { let nl = h.ns, run = null; for (const line of h.lines) { const c = line[0];
      if (c === '+') { const st = stopFor(fid, nl); cf.addSet.add(nl); st.add++; st.addL.push(line.slice(1).trim()); cf.stops.add(st); if (run && run.b === nl - 1 && run.stop === st) run.b = nl; else { run = { a: nl, b: nl, stop: st }; cf.ranges.push(run); } nl++; }
      else if (c === '-') { const st = stopFor(fid, nl); st.del++; st.delL.push(line.slice(1).trim()); cf.stops.add(st); let arr = cf.delMap.get(nl); if (!arr) { arr = []; cf.delMap.set(nl, arr); cf.dels.push({ line: nl, stop: st }); } arr.push(line.slice(1)); }
      else if (c === ' ') { nl++; run = null; } } }
    if (!cf.stops.size) { const st = stopFor(fid, 1); st.note = f.status === 'R' ? 'renamed from ' + f.old : f.binary ? 'binary' : 'mode or metadata only'; st.forceMech = true; cf.stops.add(st); }
  }
  // lanes
  const IMPORT = /^(use |pub use |pub mod |mod |import |from |#include|package |export \* |export \{|\}|\{|\)|$)/;
  for (const st of stops.values()) { const o = N[st.key], fo = N[st.fid]; let lane = fileLane(fo);
    const a = st.addL.filter(Boolean).slice().sort(), d = st.delL.filter(Boolean).slice().sort();
    if (st.forceMech) lane = 'mech';
    else if (a.length && a.length === d.length && a.every((x, i) => x === d[i])) { lane = 'mech'; st.note = 'moved or reformatted — same lines before and after'; }
    else if (!a.length && !d.length) { lane = 'mech'; st.note = 'whitespace only'; }
    else if (lane === 'logic' || lane === 'test') { if (o.k === 'f') { if (o.syms.length && [...a, ...d].every(x => IMPORT.test(x))) { lane = 'mech'; st.note = 'imports and module wiring only'; } else st.note = 'top-level code'; }
      else if (o.test || fo.test) lane = 'test';
      else if (/^(struct|enum|trait|interface|type|class)$/.test(o.sk)) lane = 'contract';
      else if (o.pub && files.get(st.fid).addSet.has(o.a) && st.del > 0) { lane = 'contract'; st.note = 'public signature changed'; }
      else if (o.sk === 'impl' || o.sk === 'mod') { const kids = (D.ch[st.key] || []).filter(c => N[c].k === 's' && syms.has(c)); st.note = kids.length ? kids.length + ' member' + (kids.length > 1 ? 's' : '') + ' changed' : ''; } }
    st.lane = lane; st.isNew = o.k === 's' ? st.del === 0 && st.add >= (o.b - o.a + 1) : files.get(st.fid).status === 'A';
    st.fan = o.k === 's' ? (D.symIn.get(st.key) || { size: 0 }).size : 0; }
  // unchanged callers (ripple)
  const ripple = new Set(); let unchangedCallers = 0;
  for (const s of syms) { const inn = D.symIn.get(s); if (!inn) continue; const st = stops.get(topOf(s)); if (st && (st.lane === 'mech' || N[s].test)) continue; if ((D.ch[s] || []).some(c => N[c].k === 's' && syms.has(c))) continue; for (const [c] of inn) if (D.V[D.fileOf[c]] && !syms.has(c) && !CV.contains(s, c)) { unchangedCallers++; if (st) st.unch = (st.unch || 0) + 1; const f = D.fileOf[c]; if (!files.has(f)) ripple.add(f); } }
  // story order for logic: callers before callees (DFS preorder from stops no other changed stop calls)
  const logic = [...stops.values()].filter(s => s.lane === 'logic'), tests = [...stops.values()].filter(s => s.lane === 'test');
  const outOf = st => { const r = new Set(); if (N[st.key].k !== 's') return r; for (const [t] of CV.relations(st.key).out) { const k = stops.get(topOf(t)); if (k && k !== st) r.add(k); } return r; };
  const g = new Map(logic.map(s => [s, [...outOf(s)].filter(x => x.lane === 'logic')])), indeg = new Map(logic.map(s => [s, 0]));
  for (const [, outs] of g) for (const t of outs) indeg.set(t, indeg.get(t) + 1);
  const pos = s => { const v = D.V[s.fid]; return v.y * 1e-3 + v.x * 1e-7; };
  const ordered = [], seen = new Set(), testFor = new Map();
  for (const t of tests) { const subj = [...outOf(t)].find(x => x.lane === 'logic' || x.lane === 'contract'); if (subj) { (testFor.get(subj) || testFor.set(subj, []).get(subj)).push(t); t.paired = true; } }
  const visit = s => { if (seen.has(s)) return; seen.add(s); ordered.push(s); for (const t of (testFor.get(s) || [])) ordered.push(t); for (const t of g.get(s).slice().sort((a, b) => pos(a) - pos(b))) visit(t); };
  logic.filter(s => !indeg.get(s)).sort((a, b) => pos(a) - pos(b) || b.add - a.add).forEach(visit); logic.slice().sort((a, b) => pos(a) - pos(b)).forEach(visit);
  const route = [];
  for (const [lane] of LANES) { let list; if (lane === 'logic') list = ordered; else { list = [...stops.values()].filter(s => s.lane === lane && !s.paired); if (lane === 'contract') { list.sort((a, b) => b.fan - a.fan || pos(a) - pos(b)); const withT = []; for (const s of list) { withT.push(s); for (const t of (testFor.get(s) || [])) withT.push(t); } list = withT; } else list.sort((a, b) => pos(a) - pos(b) || N[a.key].a - N[b.key].a); }
    for (const s of list) { s.shown = lane; route.push(s); } }
  const dist = new Set(); for (const fid of files.keys()) { const p = CV.pathOf(fid); dist.add(p[Math.min(p.length - 2, 2)]); }
  const attn = route.filter(s => s.shown === 'contract' || s.shown === 'logic');
  const chg = { idx, data, files, syms, stops, route, lost, ripple, pos: -1, unchangedCallers, districts: dist.size, attn };
  try { const done = new Set(JSON.parse(localStorage.getItem(ledgerKey(data)) || '[]')); for (const s of route) if (done.has(s.key)) s.done = true; } catch (e) {}
  return chg;
}
const ledgerKey = d => 'atlas-ledger-' + D.repo.name + '-' + d.base + '-' + d.head;
function sync(){ const c = S.chg; if (!c) return; for (const cf of c.files.values()) { for (const r of cf.ranges) r.done = r.stop.done; for (const d of cf.dels) d.done = d.stop.done; cf.done = [...cf.stops].every(s => s.done); } try { localStorage.setItem(ledgerKey(c.data), JSON.stringify(c.route.filter(s => s.done).map(s => s.key))); } catch (e) {} }
function fetchChange(i){ return cache[i] || (cache[i] = fetch(D.base + '/' + D.changeFiles[i]).then(r => r.json())); }
const R = CV.Review = {
  init(){ D = CV.D; N = D.N; cache = []; D.changeNames = D.changeFiles.map((_, i) => 'change ' + (i + 1)); $('route').innerHTML = ''; D.changeFiles.forEach((_, i) => fetchChange(i).then(d => { D.changeNames[i] = d.n === 1 ? 'last commit' : 'last ' + d.n + ' commits'; CV.renderTop(); }).catch(() => {})); },
  async toggle(i){ if (S.chg && S.chg.idx === i) { S.chg = null; $('app').classList.remove('review'); CV.renderTop(); CV.renderStatus(); if (S.sel != null) CV.renderLens(); CV.render(); return; }
    const data = await fetchChange(i); S.chg = build(data, i); sync(); $('app').classList.add('review'); $('coach').style.display = 'none'; CV.renderTop(); R.renderRoute(); CV.renderStatus(); if (S.sel != null) CV.renderLens(); CV.render(); },
  symChanged(id){ return !!S.chg && (S.chg.syms.has(id) || S.chg.stops.has(id)); },
  diffFor(fid){ const cf = S.chg && S.chg.files.get(fid); return cf ? { add: cf.addSet, del: cf.delMap } : null; },
  go(i){ const c = S.chg; if (!c || !c.route[i]) return; c.pos = i; S.dens = 0; S.expand = null; S.fileDiff = N[c.route[i].id].k === 'f' ? c.route[i].id : null; CV.focus(c.route[i].id); },
  step(d){ const c = S.chg; if (!c) return; if (d < 0) { R.go(Math.max(0, c.pos - 1)); return; }
    const cur = c.route[c.pos]; if (cur && S.sel === cur.id) { cur.done = true; sync(); }
    let n = -1; for (let k = 1; k <= c.route.length; k++) { const j = (Math.max(c.pos, -1) + k) % c.route.length; if (!c.route[j].done) { n = j; break; } }
    if (n < 0) { R.renderRoute(); CV.renderStatus(); CV.render(); return; } R.go(n); },
  mark(){ const c = S.chg; if (!c) return; const i = c.route.findIndex(s => s.id === S.sel); if (i >= 0) c.pos = i; R.renderRoute(); },
  statusHtml(){ const c = S.chg, done = c.route.filter(s => s.done).length; let left = 0, tot = 0; for (const s of c.route) { tot += s.add + s.del; if (!s.done) left += s.add + s.del; }
    return (S.flags.size ? '<button id="copyFlags" class="lnk">copy ' + S.flags.size + ' flag' + (S.flags.size > 1 ? 's' : '') + '</button>' : '') + '<span><b style="color:var(--text)">' + done + '</b> of ' + c.route.length + ' stops seen · ' + CV.fmt(left) + ' changed lines left</span><div class="pb"><div style="width:' + (tot ? 100 * (tot - left) / tot : 100) + '%"></div></div><span><kbd>tab</kbd> seen, next</span>'; },
  renderRoute(){ const c = S.chg; if (!c) return; const d = c.data, al = c.attn.reduce((n, s) => n + s.add + s.del, 0);
    let h = '<div id="rhead"><b>' + esc(d.title || 'Change') + '</b> <span style="color:var(--dim)">' + esc(d.base || '') + ' → ' + esc(d.head || '') + (d.commits ? ' · ' + d.commits.length + ' commit' + (d.commits.length > 1 ? 's' : '') : '') + '</span><br><span style="color:var(--add)">+' + CV.fmt(d.stats.add) + '</span> <span style="color:var(--del)">−' + CV.fmt(d.stats.del) + '</span> in ' + d.stats.files + ' files across ' + c.districts + ' district' + (c.districts > 1 ? 's' : '') + '. Needs attention: <b>' + CV.fmt(al) + ' lines in ' + c.attn.length + ' stops</b>; the other ' + (c.route.length - c.attn.length) + ' stops are tests, config, docs or mechanical.' + (c.unchangedCallers ? ' <span class="w">' + c.unchangedCallers + ' callers of changed code were not changed.</span>' : '') + '</div>';
    let lane = null; c.route.forEach((s, i) => { if (s.shown !== lane) { lane = s.shown; const L = LANES.find(l => l[0] === lane), n = c.route.filter(x => x.shown === lane).length; h += '<h5>' + L[1] + ' <span>' + n + (L[2] ? ' · ' + L[2] : '') + '</span></h5>'; }
      const o = N[s.key], fo = N[s.fid], v = D.V[s.fid]; h += '<button class="stop' + (s.done ? ' done' : '') + (S.flags.has(s.id) ? ' flag' : '') + (i === c.pos && S.sel === s.id ? ' cur' : '') + '" data-stop="' + i + '" style="border-left-color:hsl(' + v.hue + ',55%,50%)"><span class="ck">' + (S.flags.has(s.id) ? '⚑' : s.done ? '✓' : '○') + '</span><span class="nm">' + esc(o.k === 's' ? o.n : fo.n) + '</span>' + (s.isNew ? '<span class="tag new">new</span>' : '') + (s.lane === 'test' && s.shown !== 'test' ? '<span class="tag">test</span>' : '') + (s.unch ? '<span class="tag unchg" title="callers of this that the change did not touch">' + s.unch + ' unchanged caller' + (s.unch > 1 ? 's' : '') + '</span>' : '') + '<span class="pp">' + esc(s.note || fo.path) + '</span><span class="d"><span class="a">+' + s.add + '</span> <span class="r">−' + s.del + '</span></span></button>'; });
    if (c.lost.length) h += '<h5>Not on the map <span>' + c.lost.length + ' · deleted, binary or unindexed files</span></h5>' + c.lost.slice(0, 60).map(f => '<div class="stop"><span class="ck">·</span><span class="nm" style="color:var(--dim)">' + esc(f.path) + '</span><span class="pp">' + (f.status === 'D' ? 'deleted' : f.binary ? 'binary' : '') + '</span><span class="d"><span class="a">+' + (f.add || 0) + '</span> <span class="r">−' + (f.del || 0) + '</span></span></div>').join('');
    const el = $('route'), st = el.scrollTop; el.innerHTML = h; el.scrollTop = st; const cur = el.querySelector('.stop.cur'); if (cur) cur.scrollIntoView({ block: 'nearest' }); }
};
})();
