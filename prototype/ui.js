// ui.js — lens (used by | focus | uses), jump, trail, keys, boot
(function(){
const CV = window.CV, S = CV.S, $ = id => document.getElementById(id);
const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
let D, N, repoIdx = 0, jumpIdx = [], jump = null, seenTimer = null, tour = null;
const REPOS = [['pxui', 'data/pxui']];
const ORDER = ['tree', 'map', 'flow', 'source'];
S.P = { tree: false, map: true, flow: false, source: true }; S.psz = { tree: 250, map: 620, flow: 780, source: 760 }; S.vis = { map: true };
try { const j = JSON.parse(localStorage.getItem('atlas-panels') || 'null'); if (j && j.P && j.sz) { Object.assign(S.P, j.P); Object.assign(S.psz, j.sz); } } catch (e) {}
for (const k of ['frame', 'flyTo']) { const f = CV[k]; CV[k] = function(){ if (S.vis && !S.vis.map) return; return f.apply(this, arguments); }; }
S.col = 'mid'; S.cur = 0; S.dens = 0; S.lists = { in: [], out: [] }; S.flags = new Map();

const hueOf = id => { const f = N[id].k === 's' ? D.fileOf[id] : id; const v = D.V[f]; return v ? v.hue : 220; };
const stripe = id => 'border-left-color:' + CV.rgbCss(CV.districtRgb(hueOf(id)));
function relPath(id){ const o = N[id]; if (o.k === 'f') return o.path; if (o.k === 's') return N[D.fileOf[id]].path; const p = CV.pathOf(id).slice(1).map(CV.label); return p.join('/') || D.repo.name; }
function pkgKey(t, selId){ const selPath = new Set(CV.pathOf(selId)); const p = CV.pathOf(t); let i = 0; while (i < p.length - 1 && selPath.has(p[i])) i++; let hasPkg = false; for (let j = 0; j <= i; j++) { const v = D.V[p[j]]; if (v && v.pkg && N[p[j]].k !== 's') hasPkg = true; } if (!hasPkg) { for (let j = i; j < p.length; j++) { const v = N[p[j]].k !== 's' && D.V[p[j]]; if (v && v.pkg) { i = j; break; } } } while (N[p[i]].k === 's') i--; return p[i]; }
function groupPkg(m, selId){ const g = new Map(); for (const [t, w] of m) { const key = pkgKey(t, selId); let e = g.get(key); if (!e) g.set(key, e = { id: key, w: 0, items: [] }); e.w += w; e.items.push([t, w]); } const a = [...g.values()].sort((x, y) => y.w - x.w); for (const e of a) e.items.sort((x, y) => y[1] - x[1]); return a; }

function computeRel(){
  const id = S.sel; if (id == null) { S.rel = null; return; }
  const r = CV.relations(id), outF = new Map(), inF = new Map(), lift = (m, dst) => { for (const [t, w] of m) { const f = N[t].k === 's' ? D.fileOf[t] : t; dst.set(f, (dst.get(f) || 0) + w); } };
  lift(r.out, outF); lift(r.in, inF); const own = N[id].k === 's' ? D.fileOf[id] : -1; outF.delete(own); inF.delete(own);
  const arcs = []; if (r.symLevel) { for (const [m, dir] of [[r.out, 'out'], [r.in, 'in']]) [...m].sort((a, b) => b[1] - a[1]).slice(0, 8).forEach(([t, w]) => arcs.push({ id: t, w, dir })); }
  else { r.gOut = groupPkg(r.out, id); r.gIn = groupPkg(r.in, id); r.gOut.slice(0, 7).forEach(g => arcs.push({ id: g.id, w: g.w, dir: 'out' })); r.gIn.slice(0, 7).forEach(g => arcs.push({ id: g.id, w: g.w, dir: 'in' })); }
  // what it depends on / what depends on it, out to S.depDepth steps: file -> number of steps
  const maxD = S.depDepth || 1, isSym = N[id].k === 's', start = isSym ? [id] : N[id].k === 'f' ? [id] : CV.filesUnder(id), ownF = new Set(isSym ? [D.fileOf[id]] : start);
  const walk = g => { const dist = new Map(start.map(x => [x, 0])), res = new Map(); let fr = start; for (let d = 1; d <= maxD && fr.length; d++) { const nx = []; for (const x of fr) { const mm = g.get(x); if (!mm) continue; for (const [t] of mm) { if (dist.has(t) || (!isSym && !D.V[t])) continue; dist.set(t, d); nx.push(t); const f = isSym ? D.fileOf[t] : t; if (!ownF.has(f) && !res.has(f) && D.V[f]) res.set(f, d); } } fr = nx; } return res; };
  const dOut = S.depDir === 'in' ? new Map() : walk(isSym ? D.symOut : D.fOut), dIn = S.depDir === 'out' ? new Map() : walk(isSym ? D.symIn : D.fIn);
  S.rel = { out: r.out, in: r.in, gOut: r.gOut, gIn: r.gIn, outF, inF, dOut, dIn, files: new Set([...dOut.keys(), ...dIn.keys()]), symLevel: r.symLevel, arcs: maxD > 1 ? [] : arcs.filter(a => S.depDir !== (a.dir === 'out' ? 'in' : 'out')) };
  renderDep();
}
function renderDep(){ const el = $('dep'); if (!el) return; if (S.sel == null || !S.rel || S.chg) { el.innerHTML = ''; return; } const d = S.depDepth || 1, dir = S.depDir || 'both', r = S.rel, nm = esc(CV.label(S.sel));
  const steps = d === 1 ? 'directly' : 'within ' + d + ' steps';
  const key = d > 1 ? '<span class="steps-key"><i style="opacity:1"></i><i style="opacity:.52"></i>' + (d > 2 ? '<i style="opacity:.30"></i>' : '') + '<span>paler = further</span></span>' : '';
  el.innerHTML = '<div class="say"><span class="target">' + nm + '</span>' + (dir !== 'in' ? '<span>uses</span><span class="sw o"></span><b class="o">' + r.dOut.size + '</b><span>file' + (r.dOut.size === 1 ? '' : 's') + '</span>' : '') + (dir === 'both' ? '<span>·</span>' : '') + (dir !== 'out' ? '<span>used by</span><span class="sw i"></span><b class="i">' + r.dIn.size + '</b><span>file' + (r.dIn.size === 1 ? '' : 's') + '</span>' : '') + '<span>· ' + steps + '</span>' + key + '</div><div class="ctl"><span>show</span>' + [['both', 'both'], ['out', 'what it uses'], ['in', 'what uses it']].map(([k, n]) => '<button data-depdir="' + k + '" class="' + (dir === k ? 'on' : '') + '">' + n + '</button>').join('') + '<span class="gapx">depth</span><input id="depRange" type="range" min="1" max="6" step="1" value="' + d + '"><b>' + d + '</b></div>'; }
function setDep(depth, dirn){ if (depth != null) S.depDepth = Math.max(1, Math.min(6, depth)); if (dirn) S.depDir = dirn; computeRel(); CV.render(); if (S.P.map) CV.flyTo(CV.fitCam(CV.rootBox(), 0.04)); }
function setMode(m){ if (S.mode === m) return; S.mode = m; $('app').classList.toggle('read', m === 'read'); applyPanels(); }
const whole = () => S.sel == null || (S.P.flow && !S.chg);
CV.onResize = () => { if (!D) return; if (!whole()) CV.frame(S.sel, { instant: true }); else CV.flyTo(CV.fitCam(CV.rootBox(), 0.04), true); };

CV.focus = function(id, o){
  o = o || {}; if (id == null || !N[id]) return; if (N[id].k !== 's' && !D.V[id]) return; if (N[id].k === 'd') id = D.V[id].id;
  S.sel = id; S.col = 'mid'; S.cur = 0; computeRel();
  if (!o.noTrail) { S.trail = S.trail.slice(0, S.trailPos + 1); if (S.trail[S.trail.length - 1] !== id) S.trail.push(id); if (S.trail.length > 80) S.trail.shift(); S.trailPos = S.trail.length - 1; }
  const was = S.mode; if (o.mode !== false) setMode('read'); $('coach').style.display = 'none';
  S.srcKeep = !!o.fromSrc; renderLens(); S.srcKeep = false; renderCrumbs(); renderTrail(); renderStatus(); CV.Review && CV.Review.mark();
  if (whole()) CV.flyTo(CV.fitCam(CV.rootBox(), 0.04)); else if (was === S.mode) CV.frame(id); else requestAnimationFrame(() => CV.frame(id, { instant: false }));
  CV.render(); if (S.P.tree) renderTree(); if (S.P.flow && CV.Entry) CV.Entry.render();
};
function deselect(){ S.sel = null; S.rel = null; renderDep(); setMode('map'); applyPanels(); if (S.P.tree) renderTree(); if (S.P.flow && CV.Entry) CV.Entry.render(); renderCrumbs(); renderTrail(); CV.render(); requestAnimationFrame(() => CV.flyTo(CV.fitCam(CV.rootBox(), 0.04))); }

// ---------- lens ----------
function rowSym(t, w, extra){ const o = N[t], f = N[D.fileOf[t]]; return '<button class="row" data-id="' + t + '" style="' + stripe(t) + '"><div class="n"><span style="overflow:hidden;text-overflow:ellipsis">' + esc(o.n) + '</span>' + (extra || '') + '<em>' + (w > 1 ? '×' + Math.round(w) : '') + '</em></div><div class="p">' + esc(f ? f.path : '') + '</div>' + '</button>'; }
function useLine(caller, name){ const fid = D.fileOf[caller], src = D.src.get(fid); if (!src) return null; const o = N[caller]; const re = new RegExp('(^|[^A-Za-z0-9_])' + name.replace(/[^A-Za-z0-9_]/g, '.') + '([^A-Za-z0-9_]|$)'); for (let i = o.a; i < o.b && i < src.length; i++) if (re.test(src[i])) return src[i].trim(); return null; }
function bodyOrder(id, m){ const src = D.src.get(D.fileOf[id]); const a = [...m]; if (!src) return a.sort((x, y) => y[1] - x[1]); const o = N[id], text = src.slice(o.a - 1, o.b).join('\n'); const pos = new Map(); for (const [t] of a) { const nm = N[t].n.split(/[.:]/).pop(); const i = text.search(new RegExp('(^|[^A-Za-z0-9_])' + nm.replace(/[^A-Za-z0-9_]/g, '.') + '([^A-Za-z0-9_]|$)')); pos.set(t, i < 0 ? 1e9 : i); } return a.sort((x, y) => pos.get(x[0]) - pos.get(y[0]) || y[1] - x[1]); }
function renderSide(which){
  const el = $(which === 'in' ? 'usedby' : 'uses'), r = S.rel, list = []; let h = '';
  const title = which === 'in' ? 'Used by' : 'Uses'; el.classList.toggle('active', S.col === which);
  if (!r) { el.innerHTML = ''; return; }
  const m = which === 'in' ? r.in : r.out;
  if (r.symLevel) {
    const focusName = N[S.sel].n.split(/[.:]/).pop(); const rv = CV.Review && S.chg; let nch = 0, nun = 0;
    if (which === 'in') { const gs = groupPkg(m, S.sel); for (const g of gs) { h += '<div class="grp">' + esc(relPath(g.id)) + (g.items.length > 1 ? ' · ' + g.items.length : '') + '</div>'; g.items.slice(0, 40).forEach(([t, w]) => { let extra = ''; if (rv) { const c = CV.Review.symChanged(t); c ? nch++ : nun++; extra = '<span class="tag ' + (c ? 'chg">changed' : 'unchg">not changed') + '</span>'; } const u = list.length < 40 ? useLine(t, focusName) : null; h += rowSym(t, w, extra).replace('</button>', (u ? '<div class="u">' + esc(u.slice(0, 120)) + '</div>' : '') + '</button>'); list.push(t); }); if (g.items.length > 40) h += '<div class="empty">+ ' + (g.items.length - 40) + ' more here</div>'; }
      if (rv && CV.Review.symChanged(S.sel) && m.size) h = '<div class="banner' + (nun ? '' : ' ok') + '">' + m.size + ' caller' + (m.size > 1 ? 's' : '') + ': <b>' + nch + ' changed</b>, <b>' + nun + ' not changed</b> in this change set.</div>' + h; }
    else bodyOrder(S.sel, m).slice(0, 120).forEach(([t, w]) => { h += rowSym(t, w).replace('<div class="p">', '<div class="u">' + esc((N[t].sig || '').slice(0, 110)) + '</div><div class="p">'); list.push(t); });
  } else {
    const gs = which === 'in' ? r.gIn : r.gOut, max = gs.length ? gs[0].w : 1;
    for (const g of gs.slice(0, 60)) { const col = which === 'in' ? 'var(--in)' : 'var(--out)'; h += '<button class="row" data-id="' + g.id + '" style="' + stripe(g.id) + '"><div class="n"><span style="overflow:hidden;text-overflow:ellipsis">' + esc(CV.label(g.id)) + '</span><em>' + g.items.length + (g.items.length > 1 ? ' files' : ' file') + '</em></div><div class="p">' + esc(relPath(g.id)) + '</div><div class="bar" style="color:' + col + ';width:' + Math.max(3, 100 * g.w / max) + '%"></div></button>'; list.push(g.id); }
  }
  S.lists[which] = list;
  el.innerHTML = '<h4>' + title + ' <span>' + (m.size ? m.size + (r.symLevel ? (m.size > 1 ? ' symbols' : ' symbol') : (m.size > 1 ? ' files' : ' file')) : '') + '</span></h4>' + (h || '<div class="empty">' + (which === 'in' ? 'Nothing in this repository refers to it.' : 'It refers to nothing else in this repository.') + '</div>');
  cursor();
}
function cursor(){ for (const w of ['in', 'out']) { const el = $(w === 'in' ? 'usedby' : 'uses'); el.classList.toggle('active', S.col === w); el.querySelectorAll('.row.cur').forEach(e => e.classList.remove('cur')); if (S.col === w) { const rows = el.querySelectorAll('.row'); const e = rows[S.cur]; if (e) { e.classList.add('cur'); e.scrollIntoView({ block: 'nearest' }); S.pings = [{ id: +e.dataset.id, hot: true }]; } } } if (S.col === 'mid' && !jump) S.pings = null; CV.render(); }
function tokHtml(line, lang, isC, links){ let h = ''; for (const t of CV.tokenize(line, lang, isC)) { const k = t[1]; const l = links && (k === 'i' || k === 'f' || k === 't') ? links.get(t[0]) : undefined; if (l != null) h += '<span class="lnk t-' + k + '" data-id="' + l + '">' + esc(t[0]) + '</span>'; else h += k && k !== 'i' ? '<span class="t-' + k + '">' + esc(t[0]) + '</span>' : esc(t[0]); } return h; }
const isCmt = (fid, i) => !!(D.shapes[(N[fid].so || 0) * 2 + i * 2] & 128);
const SKEL = /^\s*(\}?\s*else\b|if\b|for\b|while\b|loop\b|match\b|switch\b|case\b|return\b|try\b|catch\b|except\b|finally\b|defer\b|go\b|select\b|throw\b|raise\b|break\b|continue\b|yield\b|await\b|with\b|elif\b)/;
function codeHtml(fid, a, b, opt){ // opt: {links, dens, diff:{add:Set, del:Map}, expand}
  const src = D.src.get(fid), lang = N[fid].lang; if (!src) return '<div class="empty">' + (N[fid].nosrc ? 'source text for this generated file is not bundled in the prototype' : 'loading source…') + '</div>';
  opt = opt || {}; const diff = opt.diff, rows = []; b = Math.min(b, src.length);
  const keep = new Uint8Array(b - a + 2).fill(1);
  if (diff && !opt.expand) { keep.fill(0); for (let L = a; L <= b + 1; L++) if (diff.add.has(L) || diff.del.has(L)) for (let k = Math.max(a, L - 4); k <= Math.min(b, L + 4); k++) keep[k - a] = 1; keep[0] = 1; if (b - a < 14) keep.fill(1); }
  else if (opt.dens === 2) { keep.fill(0); keep[0] = 1; keep[b - a] = 1; const names = opt.links; for (let L = a; L <= b; L++) { const s = src[L - 1]; if (SKEL.test(s)) { keep[L - a] = 1; continue; } if (names) { const m = s.match(/[A-Za-z_][A-Za-z0-9_]*/g); if (m) for (const w of m) if (names.has(w)) { keep[L - a] = 1; break; } } } }
  let gap = 0, n = 0; const flush = () => { if (gap) { rows.push('<div class="gap" data-exp="1">⋯ ' + gap + (diff ? ' unchanged' : '') + ' line' + (gap > 1 ? 's' : '') + '</div>'); gap = 0; } };
  for (let L = a; L <= b + 1; L++) {
    if (diff && diff.del.has(L)) { flush(); for (const t of diff.del.get(L)) rows.push('<div class="ln del"><i>−</i><span>' + tokHtml(t.replace(/\t/g, '    '), lang, false) + '</span></div>'); }
    if (L > b) break;
    if (!keep[L - a]) { gap++; continue; } flush();
    if (++n > 14000) { rows.push('<div class="gap">⋯ ' + (b - L + 1) + ' more lines (zoom the map to read them in place)</div>'); break; }
    const add = diff && diff.add.has(L);
    rows.push('<div class="ln' + (add ? ' add' : '') + '" data-l="' + L + '"><i>' + L + '</i><span>' + tokHtml(src[L - 1].replace(/\t/g, '    '), lang, isCmt(fid, L - 1), opt.links) + '</span></div>');
  }
  flush(); return '<div class="code">' + rows.join('') + '</div>';
}
const GLYPH = { fn: 'ƒ', method: 'ƒ', struct: '▣', enum: '◫', trait: '◇', impl: '▤', class: '▣', interface: '◇', type: '≡', const: 'π', static: 'π', macro: '!', mod: '▦', var: 'π' };
function outlineRows(ids, base){ let h = ''; const max = Math.max(1, ...ids.map(i => N[i].b - N[i].a + 1)); for (const sid of ids) { const s = N[sid], n = s.b - s.a + 1, inn = (D.symIn.get(sid) || { size: 0 }).size, chg = S.chg && CV.Review.symChanged(sid, true); h += '<button class="orow' + (chg ? ' chg' : '') + '" data-id="' + sid + '" style="padding-left:' + (14 + (s.depth - base) * 16) + 'px"><span class="g">' + (GLYPH[s.sk] || '·') + '</span><span class="nm">' + esc(s.n) + '</span><span class="sg">' + esc((s.sig || '').replace(/^pub(\([a-z]+\))? /, '')) + '</span><span class="m">' + (inn ? '<span title="used by">←' + inn + '</span>' : '') + '<span class="sz" style="width:' + Math.max(2, 46 * n / max) + 'px" title="' + n + ' lines"></span></span></button>'; } return h; }
function densChips(d){ return '<span class="chips dens">' + [[1, 'outline'], [2, 'skeleton'], [3, 'full']].map(([k, n]) => '<button data-dens="' + k + '" class="' + (d === k ? 'on' : '') + '"><kbd>' + k + '</kbd> ' + n + '</button>').join('') + '</span>'; }
// ---------- source: the whole file, the selection highlighted in place ----------
let srcEls = null, byName = null, cmdOn = false;
const curFid = () => S.sel == null ? -1 : N[S.sel].k === 's' ? D.fileOf[S.sel] : S.sel;
function srcHead(id){ const o = N[id], isS = o.k === 's', fid = isS ? D.fileOf[id] : id, f = N[fid];
  const chain = CV.pathOf(id).slice(1); const crumbs = chain.map((i, j) => '<button data-id="' + i + '" class="' + (N[i].k === 's' ? 'sy' : N[i].k === 'f' ? 'fi' : '') + (j === chain.length - 1 ? ' cur' : '') + '">' + esc(CV.label(i)) + '</button>').join('<i>›</i>');
  const inn = isS ? (D.symIn.get(id) || { size: 0 }).size : f.fanIn, n = isS ? o.b - o.a + 1 : f.lines;
  return '<div id="fhead" class="src"><div class="fpath">' + crumbs + '</div>' + (isS ? '<div class="sig">' + esc(o.sig || o.n) + '</div>' + (o.doc ? '<div class="doc">' + esc(o.doc) + '</div>' : '') : '')
    + '<div class="meta"><span>' + esc(isS ? o.sk : 'file') + '</span><span><b>' + CV.fmt(n) + '</b> lines' + (isS ? ' · ' + o.a + '–' + o.b : '') + '</span>' + (isS && o.cx ? '<span>complexity <b>' + o.cx + '</b></span>' : '') + '<span>used by <b>' + inn + '</b> ' + (isS ? 'places' : 'files') + '</span>' + (isS ? '' : '<span><b>' + f.syms.length + '</b> symbols</span>') + '<span class="hint"><kbd>⌘</kbd> click a name to go to it</span></div>' + (isS && (o.sk === 'fn' || o.sk === 'method') ? '<div id="callnav"></div>' : '') + '</div>' + (S.flags.get(id) ? '<div class="banner">⚑ ' + esc(S.flags.get(id)) + '</div>' : ''); }
function renderSource(id){ const el = $('focus'), o = N[id], isS = o.k === 's', fid = isS ? D.fileOf[id] : id, f = N[fid];
  if (S.chg && S.chg.files.get(fid)) return false;
  const src = CV.lines(fid), key = D.repo.name + ':' + fid, head = srcHead(id);
  if (src && el.dataset.src === key && srcEls && $('fhead')) { const b = el.querySelector('.banner'); if (b) b.remove(); $('fhead').outerHTML = head; }
  else { el.dataset.src = src ? key : ''; srcEls = null; el.innerHTML = head + codeHtml(fid, 1, Math.min(f.lines, 14000), {}); if (src) { srcEls = []; el.querySelectorAll('.ln[data-l]').forEach(e => { srcEls[+e.dataset.l] = e; }); el.scrollTop = 0; } }
  el.querySelectorAll('.ln.hl').forEach(e => e.classList.remove('hl'));
  if (isS && srcEls) { for (let L = o.a; L <= o.b; L++) if (srcEls[L]) srcEls[L].classList.add('hl');
    if (!S.srcKeep && srcEls[o.a]) el.scrollTop = Math.max(0, srcEls[o.a].offsetTop - $('fhead').offsetHeight - 14); seenTimer = setTimeout(() => markSeen(fid, o.a, o.b), 1100); }
  else if (!isS && !S.srcKeep) el.scrollTop = 0;
  return true; }
function wordAt(x, y){ let node, off; if (document.caretPositionFromPoint) { const p = document.caretPositionFromPoint(x, y); if (!p) return null; node = p.offsetNode; off = p.offset; } else if (document.caretRangeFromPoint) { const r = document.caretRangeFromPoint(x, y); if (!r) return null; node = r.startContainer; off = r.startOffset; }
  if (!node || node.nodeType !== 3) return null; const t = node.data, w = c => /[A-Za-z0-9_]/.test(c); let a = off, b = off; while (a > 0 && w(t[a - 1])) a--; while (b < t.length && w(t[b])) b++; if (a === b || /[0-9]/.test(t[a])) return null;
  const ln = node.parentElement.closest('.ln[data-l]'); if (!ln || !ln.closest('#focus')) return null; const r = document.createRange(); r.setStart(node, a); r.setEnd(node, b); return { name: t.slice(a, b), line: +ln.dataset.l, range: r }; }
function resolveName(name, fid, line){ if (fid < 0) return null; if (!byName || byName.D !== D) { byName = new Map(); byName.D = D; for (const o of N) if (o.k === 's') { const k = o.n.split(/[.:]/).pop(); (byName.get(k) || byName.set(k, []).get(k)).push(o.id); } }
  const c = byName.get(name); if (!c) return null; const refs = new Set(); for (const s of N[fid].syms) { const so = N[s]; if (so.a <= line && so.b >= line) { const m = D.symOut.get(s); if (m) for (const [t] of m) refs.add(t); } }
  const fo = D.fOut.get(fid), dir = N[fid].p; let best = null, bs = -1e9;
  for (const t of c) { const tf = D.fileOf[t], o = N[t]; if (!N[tf]) continue; const self = tf === fid && o.a === line; const sc = (refs.has(t) ? 1000 : 0) + (tf === fid ? 300 : 0) + (fo && fo.has(tf) ? 200 : 0) + (N[tf].p === dir ? 80 : 0) + Math.min(40, (D.symIn.get(t) || { size: 0 }).size) - (o.test ? 30 : 0) - (o.depth || 0) * 5 - (self ? 5000 : 0); if (sc > bs) { bs = sc; best = t; } }
  return bs > -4000 ? best : null; }
function cmdClear(){ if (!cmdOn) return; cmdOn = false; if (window.CSS && CSS.highlights) CSS.highlights.delete('cmdlink'); $('focus').classList.remove('cmd'); }
document.addEventListener('mousemove', e => { if (!D || !(e.metaKey || e.ctrlKey) || !e.target.closest || !e.target.closest('#focus .code')) return cmdClear(); const w = wordAt(e.clientX, e.clientY), t = w && resolveName(w.name, curFid(), w.line); if (t == null) return cmdClear(); cmdOn = true; $('focus').classList.add('cmd'); if (window.Highlight && CSS.highlights) CSS.highlights.set('cmdlink', new Highlight(w.range)); });
document.addEventListener('keyup', e => { if (e.key === 'Meta' || e.key === 'Control') cmdClear(); });
document.addEventListener('click', e => { if (S.commenting) return; const code = e.target.closest && e.target.closest('#focus .code'); if (!code || !D || S.sel == null) return; const fid = curFid();
  if (e.metaKey || e.ctrlKey) { const w = wordAt(e.clientX, e.clientY), t = w && resolveName(w.name, fid, w.line); e.stopPropagation(); if (t != null) { e.preventDefault(); cmdClear(); CV.focus(t); } return; }
  if (!$('focus').dataset.src || String(getSelection()).length) return; const ln = e.target.closest('.ln[data-l]'); if (!ln) return; const s = CV.symAtLine(fid, +ln.dataset.l), t = s >= 0 ? s : fid; if (t !== S.sel) { e.stopPropagation(); CV.focus(t, { fromSrc: true }); } }, true);
function renderFocus(){
  const el = $('focus'), id = S.sel; if (id == null) { el.innerHTML = ''; return; } const o = N[id]; clearTimeout(seenTimer); let h = '';
  if ((o.k === 's' || o.k === 'f') && renderSource(id)) return; el.dataset.src = ''; srcEls = null;
  const flag = S.flags.get(id) ? '<div class="banner">⚑ ' + esc(S.flags.get(id)) + '</div>' : '';
  if (o.k === 's') {
    const fid = D.fileOf[id], f = N[fid], n = o.b - o.a + 1, kids = (D.ch[id] || []).filter(c => N[c].k === 's');
    const cf = S.chg && S.chg.files.get(fid), changed = cf && CV.Review.symChanged(id, true);
    const dens = S.dens || (kids.length && n > 300 && !changed ? 1 : 3);
    h = '<div id="fhead"><div class="k">' + esc(o.sk) + (o.pub ? ' · public' : '') + (o.test ? ' · test' : '') + '</div><h2>' + esc(o.n) + '</h2>' + (o.sig ? '<div class="sig">' + esc(o.sig) + '</div>' : '') + (o.doc ? '<div class="doc">' + esc(o.doc) + '</div>' : '') + '<div class="meta"><button class="lnk" data-id="' + fid + '">' + esc(f.path) + ':' + o.a + '</button><span><b>' + n + '</b> lines</span>' + (o.cx ? '<span>complexity <b>' + o.cx + '</b></span>' : '') + (changed ? '<span style="color:var(--add)">changed · hold <kbd>`</kbd> for before</span>' : '') + densChips(dens) + '</div></div>' + flag;
    const src = CV.lines(fid);
    if (!src) h += '<div class="empty">loading source…</div>';
    else if (dens === 1) { h += codeHtml(fid, o.a, Math.min(o.b, o.a + Math.max(0, firstBodyLine(src, o) - o.a)), {}); if (kids.length) h += '<div class="sec">' + kids.length + ' members</div>' + outlineRows(allKids(id), o.depth + 1); else h += '<div class="gap">⋯ ' + n + ' lines — press 3 for full text</div>'; }
    else { const links = new Map(); for (const [t] of S.rel.out) { const nm = N[t].n.split(/[.:]/).pop(); if (!links.has(nm)) links.set(nm, t); } h += codeHtml(fid, o.a, o.b, { links, dens, diff: changed ? CV.Review.diffFor(fid) : null, expand: S.expand === id }); seenTimer = setTimeout(() => markSeen(fid, o.a, o.b), 1100); }
  } else if (o.k === 'f') {
    const cf = S.chg && S.chg.files.get(id);
    h = '<div id="fhead"><div class="k">file · ' + esc(o.lang || '') + (o.test ? ' · test' : '') + (o.gen ? ' · generated' : '') + '</div><h2>' + esc(o.n) + '</h2><div class="sig">' + esc(o.path) + '</div><div class="meta"><span><b>' + CV.fmt(o.lines) + '</b> lines</span><span><b>' + o.syms.length + '</b> symbols</span><span>used by <b>' + o.fanIn + '</b> files</span><span><b>' + (o.churn || 0) + '</b> commits' + (o.recent ? ', ' + o.recent + ' in the last 30 days' : '') + '</span>' + (cf ? '<span style="color:var(--add)">+' + cf.add + ' −' + cf.del + ' in this change</span>' : '') + '</div></div>' + flag;
    const top = o.syms.filter(s => N[s].depth <= 1);
    if (top.length && !S.tree && !(cf && S.fileDiff === id)) { h += (cf ? '<div class="sec"><button class="lnk" data-filediff="' + id + '">show the whole-file diff</button></div>' : '') + '<div class="sec">Outline</div>' + outlineRows(top, 0); }
    else { const src = CV.lines(id); h += src ? codeHtml(id, 1, Math.min(o.lines, cf ? o.lines : S.tree ? 5000 : 800), { diff: cf ? CV.Review.diffFor(id) : null }) : '<div class="empty">loading source…</div>'; if (src && !cf) seenTimer = setTimeout(() => markSeen(id, 1, Math.min(o.lines, 800)), 1500); }
  } else {
    const v = D.V[id], langs = {}, surf = new Map(), hot = []; const inside = new Set(CV.filesUnder(id));
    for (const f of inside) { const fo = N[f]; langs[fo.lang] = (langs[fo.lang] || 0) + fo.lines; for (const s of fo.syms) { const so = N[s]; if (so.cx > 14 && !so.test) hot.push(s); const inn = D.symIn.get(s); if (inn) { let w = 0, c = 0; for (const [t, wt] of inn) if (!inside.has(D.fileOf[t])) { w += wt; c++; } if (c) surf.set(s, [w, c]); } } }
    const lg = Object.entries(langs).sort((a, b) => b[1] - a[1]).slice(0, 4).map(([l, n]) => esc(l.replace('other:', '.')) + ' ' + Math.round(100 * n / v.lines) + '%').join(' · ');
    h = '<div id="fhead"><div class="k">' + (v.pkg ? 'package' : id === D.root.id ? 'repository' : 'district') + '</div><h2>' + esc(v.name) + '</h2>' + (v.pkg && v.pkg !== v.name ? '<div class="sig">' + esc(v.pkg) + '</div>' : '') + '<div class="meta"><span><b>' + CV.fmt(v.lines) + '</b> lines</span><span><b>' + v.files + '</b> files</span><span>' + lg + '</span></div></div>' + flag;
    const kids = v.children.slice().sort((a, b) => b.lines - a.lines), mx = kids.length ? kids[0].lines : 1;
    h += '<div class="sec">Contents</div>' + kids.slice(0, 40).map(c => '<button class="orow" data-id="' + c.id + '"><span class="g">' + (c.kind === 'd' ? '▦' : '·') + '</span><span class="nm">' + esc(c.name) + '</span><span class="sg"></span><span class="m">' + CV.fmt(c.lines) + '<span class="sz" style="width:' + Math.max(2, 70 * c.lines / mx) + 'px"></span></span></button>').join('') + (kids.length > 40 ? '<div class="empty">+ ' + (kids.length - 40) + ' smaller</div>' : '');
    const sf = [...surf].sort((a, b) => b[1][1] - a[1][1] || b[1][0] - a[1][0]).slice(0, 14);
    if (sf.length && id !== D.root.id) h += '<div class="sec">Surface — what the rest of the repository actually uses</div>' + sf.map(([s, [w, c]]) => '<button class="orow" data-id="' + s + '"><span class="g">' + (GLYPH[N[s].sk] || '·') + '</span><span class="nm">' + esc(N[s].n) + '</span><span class="sg">' + esc(N[s].sig || '') + '</span><span class="m">←' + c + '</span></button>').join('');
    hot.sort((a, b) => N[b].cx - N[a].cx); if (hot.length) h += '<div class="sec">Densest logic</div>' + hot.slice(0, 8).map(s => '<button class="orow" data-id="' + s + '"><span class="g">ƒ</span><span class="nm">' + esc(N[s].n) + '</span><span class="sg">' + esc(N[D.fileOf[s]].path) + '</span><span class="m">cx ' + N[s].cx + ' · ' + (N[s].b - N[s].a + 1) + ' lines</span></button>').join('');
  }
  el.innerHTML = h; el.scrollTop = 0;
}
function firstBodyLine(src, o){ for (let L = o.a; L <= Math.min(o.b, o.a + 30); L++) if (/[{:]\s*$/.test(src[L - 1])) return L; return o.a; }
function allKids(id){ const out = []; (function w(p){ for (const c of (D.ch[p] || [])) if (N[c].k === 's') { out.push(c); if (N[c].depth - N[id].depth < 2) w(c); } })(id); return out; }
function renderLens(){ if (S.sel == null) return; const need = N[S.sel].k === 's' ? D.fileOf[S.sel] : N[S.sel].k === 'f' ? S.sel : -1; if (need >= 0) CV.lines(need); renderFocus(); renderSide('in'); renderSide('out'); }
CV.renderLens = renderLens;
let srcDeb = null; CV.onSrc = () => { clearTimeout(srcDeb); srcDeb = setTimeout(() => { if (S.sel != null && S.mode === 'read') { const f = $('focus'), had = f.dataset.src, st = f.scrollTop; S.srcKeep = !!had; renderLens(); S.srcKeep = false; if (had || !f.dataset.src) f.scrollTop = st; } if (jump && jump.text) runJump(); }, 60); };
function markSeen(fid, a, b){ let m = S.seen.get(fid); if (!m) S.seen.set(fid, m = { bits: new Uint8Array(N[fid].lines + 2), n: 0 }); for (let L = a; L <= b && L < m.bits.length; L++) if (!m.bits[L]) { m.bits[L] = 1; m.n++; } S.seenLog.push([fid, a, b]); try { localStorage.setItem('atlas-seen-' + D.repo.name + '-' + D.repo.head, JSON.stringify(S.seenLog.slice(-3000))); } catch (e) {} renderStatus(); if (S.lens === 'seen') CV.render(); }

// ---------- chrome ----------
function renderCrumbs(){ if (S.sel == null) { const r = CV.mapRect(), rb = CV.rootBox(); if (rb && r.w / S.cam.z >= rb.w * 0.9) { $('crumbs').innerHTML = ''; return; } } const id = S.sel != null ? S.sel : CV.viewCenterId(); const p = CV.pathOf(id); $('crumbs').innerHTML = p.map(i => '<button data-id="' + i + '">' + esc(CV.label(i)) + '</button>').join('<i>›</i>'); }
function renderTrail(){ if (S.trail.length <= 1 && !S.P.tree && S.mode === 'map' && S.sel != null) { $('trail').innerHTML = ''; return; } const from = Math.max(0, S.trailPos - 7), to = Math.min(S.trail.length - 1, S.trailPos + 2); let h = ''; for (let i = from; i <= to; i++) { const id = S.trail[i]; h += (i > from ? '<i>›</i>' : '') + '<button data-t="' + i + '" class="' + (i === S.trailPos && S.sel === id ? 'cur' : '') + '" style="' + stripe(id) + '">' + (S.flags.has(id) ? '⚑ ' : '') + esc(CV.label(id)) + '</button>'; } $('trail').innerHTML = h; }
function renderStatus(){ if (S.chg && CV.Review) { $('status').innerHTML = CV.Review.statusHtml(); return; } let seen = 0; for (const m of S.seen.values()) seen += m.n; $('status').innerHTML = (S.flags.size ? '<button id="copyFlags" class="lnk">copy ' + S.flags.size + ' flag' + (S.flags.size > 1 ? 's' : '') + '</button>' : '') + '<span>' + CV.fmt(D.repo.totalLines - (D.hidden || 0)) + ' lines · ' + D.root.files + ' files' + (D.hidden ? ' (+' + CV.fmt(D.hidden) + ' generated lines off the map)' : '') + ' · ' + esc(D.repo.head || '') + '</span><span title="share of the repository you have read here">seen ' + (100 * seen / Math.max(1, D.repo.totalLines - (D.hidden || 0))).toFixed(seen ? 2 : 0) + '%</span>'; }
CV.renderStatus = renderStatus; CV.renderTrail = renderTrail;
// ---------- tree view: the same repository as a folder tree with the file's code beside it ----------
const treeOpen = new Set();
function renderTree(){ const el = $('tree'); if (!el || !S.P.tree || !D) return; const selS = S.sel != null && N[S.sel].k === 's' ? S.sel : null; const selF = S.sel == null ? null : N[S.sel].k === 's' ? D.fileOf[S.sel] : S.sel; const onPath = new Set(); if (selF != null) for (let v = D.V[selF]; v; v = v.parent) { onPath.add(v); if (v.kind === 'd') treeOpen.add(v.id); }
  let h = ''; (function w(v, d){ const kids = v.children.slice().sort((a, b) => (a.kind === b.kind ? 0 : a.kind === 'd' ? -1 : 1) || (a.name < b.name ? -1 : 1)); for (const c of kids) { const isD = c.kind === 'd', open = isD && treeOpen.has(c.id), isCur = c.id === selF && selS == null, isF = !isD && c.id === selF; const glyph = isD ? (open ? '<svg viewBox="0 0 8 8"><path d="M1.5 2.5L4 5.5L6.5 2.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="square"/></svg>' : '<svg viewBox="0 0 8 8"><path d="M2.5 1.5L5.5 4L2.5 6.5" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="square"/></svg>') : (isCur ? '<span class="pip"></span>' : ''); h += '<button class="trow' + (isD ? ' dir' : '') + (isCur ? ' cur' : '') + ((onPath.has(c) && isD) || (isF && !isCur) ? ' on' : '') + '" data-tree="' + c.id + '" style="padding-left:' + (12 + d * 14) + 'px"><span class="tw">' + glyph + '</span><span class="nm">' + esc(c.name) + (isD ? '/' : '') + '</span><span class="sz">' + CV.fmt(c.lines) + '</span></button>'; if (open) w(c, d + 1);
      if (isF) { const so = selS != null ? N[selS] : null, tops = N[c.id].syms.filter(s => N[s].depth <= 1).slice(0, 400); let curS = -1; if (so) for (const s of tops) { const x = N[s]; if (x.a <= so.a && x.b >= so.b && (curS < 0 || x.depth >= N[curS].depth)) curS = s; }
        for (const s of tops) { const x = N[s]; h += '<button class="trow sym' + (s === curS ? ' cur' : '') + '" data-id="' + s + '" style="padding-left:' + (12 + (d + 1 + x.depth) * 14) + 'px"><span class="tw">' + (GLYPH[x.sk] || '·') + '</span><span class="nm">' + esc(x.n) + '</span><span class="sz">' + (x.b - x.a + 1) + '</span></button>'; } } } })(D.root, 0);
  const st = el.scrollTop; el.innerHTML = h; el.scrollTop = st; const cur = el.querySelector('.cur'); if (cur) cur.scrollIntoView({ block: 'nearest' }); }
function treeInit(){ if (!treeOpen.size) for (const c of D.root.children) if (c.kind === 'd' && D.root.children.length < 12) treeOpen.add(c.id); }
const HINT = '<div class="empty">Click anything in the map, tree or flow to read its source here.</div>';
const pEls = () => ({ tree: $('pTree'), map: $('left'), flow: $('entry'), source: $('lens') });
function applyPanels(){ const P = S.P, els = pEls(), main = $('main'); if (!ORDER.some(k => P[k])) P.map = true;
  const vis = S.vis = { tree: P.tree, map: P.map, flow: P.flow, source: P.source && (S.mode === 'read' || P.tree || P.flow || !P.map) };
  main.querySelectorAll('.gut').forEach(g => g.remove()); let prev = null;
  for (const k of ORDER) { const el = els[k]; el.style.display = vis[k] ? (k === 'flow' || k === 'source' ? 'grid' : 'flex') : 'none'; el.style.flex = S.psz[k] + ' 1 0'; if (vis[k]) { if (prev) { const g = document.createElement('div'); g.className = 'gut'; g.dataset.a = prev; g.dataset.b = k; main.insertBefore(g, el); } prev = k; } }
  if (vis.source && S.sel == null) { $('focus').innerHTML = HINT; $('focus').dataset.src = ''; srcEls = null; }
  requestAnimationFrame(() => { if (vis.map) { CV.resize(); CV.onResize(); } if (vis.flow && CV.Entry) CV.Entry.render(); }); }
function savePanels(){ try { localStorage.setItem('atlas-panels', JSON.stringify({ P: S.P, sz: S.psz })); } catch (e) {} }
function togglePanel(k){ const P = S.P; P[k] = !P[k]; if (!ORDER.some(x => P[x])) P[k === 'map' ? 'source' : 'map'] = true;
  if (k === 'flow') { if (P.flow) CV.Entry.open(); else CV.Entry.close(); }
  if (P.tree) treeInit();
  if (P.source && S.sel != null && S.mode !== 'read') { S.mode = 'read'; $('app').classList.add('read'); renderLens(); }
  applyPanels(); if (P.tree) renderTree(); renderTop(); savePanels(); }
document.addEventListener('pointerdown', e => { const g = e.target.closest && e.target.closest('.gut'); if (!g) return; e.preventDefault(); const els = pEls();
  for (const k of ORDER) if (S.vis[k]) S.psz[k] = Math.round(els[k].getBoundingClientRect().width); const a = g.dataset.a, b = g.dataset.b, x0 = e.clientX, wa = S.psz[a], wb = S.psz[b]; g.classList.add('drag'); document.body.classList.add('resizing');
  const mv = ev => { const dx = Math.max(Math.min(0, 150 - wa), Math.min(Math.max(0, wb - 150), ev.clientX - x0)); S.psz[a] = wa + dx; S.psz[b] = wb - dx; for (const k of ORDER) els[k].style.flex = S.psz[k] + ' 1 0'; if (S.vis.map) { CV.resize(); CV.render(); } };
  const up = () => { removeEventListener('pointermove', mv); removeEventListener('pointerup', up); g.classList.remove('drag'); document.body.classList.remove('resizing'); savePanels(); if (S.vis.map) CV.onResize(); if (S.vis.flow) CV.Entry.render(); };
  addEventListener('pointermove', mv); addEventListener('pointerup', up); });
function renderTop(){
  $('views').innerHTML = ORDER.map(k => '<button data-panel="' + k + '" class="' + (S.P[k] ? 'on' : '') + '" title="show or hide the ' + k + ' panel">' + k + '</button>').join('');
  $('repo').innerHTML = REPOS.map((r, i) => '<button data-repo="' + i + '" class="' + (i === repoIdx ? 'on' : '') + '">' + r[0] + '</button>').join('');
  $('lenses').innerHTML = CV.LENSES.map((l, i) => '<button data-lens="' + l.id + '" class="' + (S.lens === l.id ? 'on' : '') + '" title="' + esc(l.hint) + '">' + l.name + '</button>').join('');
  $('changes').innerHTML = '<span style="color:var(--dim);font-size:12px;align-self:center;margin-right:4px">Review</span>' + D.changeFiles.map((c, i) => '<button data-chg="' + i + '" class="' + (S.chg && S.chg.idx === i ? 'on' : '') + '">' + (D.changeNames ? D.changeNames[i] : 'change ' + (i + 1)) + '</button>').join('');
  renderLegend();
}
CV.renderTop = renderTop; CV.applyPanels = applyPanels; CV.deselect = deselect; CV.renderTree = renderTree; CV.treeInit = treeInit;
function renderLegend(){ const l = CV.LENSES.find(x => x.id === S.lens), dark = CV.theme() === 'dark'; let h;
  if (S.chg) h = '<b>Change</b> · <span style="color:var(--add)">■</span> changed lines · <span style="color:var(--warn)">┅</span> unchanged code that uses changed code · <span style="color:var(--dim)">■</span> seen';
  else if (S.sel != null) h = '<span style="color:var(--in)">◯ uses the focus</span> · <span style="color:var(--out)">● used by the focus</span> · <b>' + l.name + '</b>';
  else h = '<b>' + l.name + '</b> · ' + esc(l.hint);
  $('legend').innerHTML = h; }
function setLens(id){ S.lens = id; renderTop(); CV.render(); }
CV.onCam = (() => { let t = 0; return () => { if (S.sel != null) return; const now = performance.now(); if (now - t < 120) return; t = now; renderCrumbs(); }; })();
CV.onHover = (h, x, y) => { const tip = $('tip'); if (!h) { tip.style.display = 'none'; return; } const o = N[h.id]; let t;
  if (o.k === 's') t = '<b>' + esc(o.n) + '</b> <span style="color:var(--dim)">' + o.sk + ' · ' + (o.b - o.a + 1) + ' lines' + (o.cx ? ' · cx ' + o.cx : '') + '</span><div class="s">' + esc(o.sig || '') + '</div><div class="s">' + esc(N[D.fileOf[h.id]].path) + ':' + o.a + '</div>';
  else if (o.k === 'f') t = '<b>' + esc(o.n) + '</b> <span style="color:var(--dim)">' + CV.fmt(o.lines) + ' lines · used by ' + o.fanIn + ' files' + (o.recent ? ' · ' + o.recent + ' recent commits' : '') + '</span><div class="s">' + esc(o.path) + '</div>';
  else { const v = D.V[h.id]; t = '<b>' + esc(v.name) + '</b> <span style="color:var(--dim)">' + CV.fmt(v.lines) + ' lines · ' + v.files + ' files</span>'; }
  tip.innerHTML = t; tip.style.display = 'block'; const w = tip.offsetWidth, hh = tip.offsetHeight; tip.style.left = Math.min(innerWidth - w - 8, x + 14) + 'px'; tip.style.top = Math.min(innerHeight - hh - 8, y + 16) + 'px'; };
CV.onPick = (h) => { if (S.commenting) { if (h && CV.Notes) CV.Notes.at({ id: h.id }); return; } if (!h) { deselect(); return; } CV.focus(h.id); };

// ---------- jump ----------
function buildJump(){ jumpIdx = []; const seen = new Set(); for (let i = 0; i < N.length; i++) { const o = N[i]; let name, rank; if (o.k === 'd') { const v = D.V[i]; if (!v || v.id !== i || seen.has(v) || !v.lines) continue; seen.add(v); name = v.name; rank = 6; } else if (o.k === 'f') { if (!D.V[i]) continue; name = o.n; rank = 4 - (o.test ? 2 : 0) - (o.gen ? 3 : 0); } else { name = o.n; const inn = D.symIn.get(i); rank = (o.pub ? 1.5 : 0) + (inn ? Math.log2(1 + inn.size) : 0) - (o.test ? 3 : 0) - o.depth * 0.3; } jumpIdx.push({ id: i, name, l: name.toLowerCase(), rank }); } }
function score(q, it){ const l = it.l, i = l.indexOf(q); if (i === 0) return (l.length === q.length ? 300 : 200) - l.length * 0.2 + it.rank; if (i > 0) { const pc = l[i - 1], b = pc === '_' || pc === '.' || pc === '/' || pc === ':' || pc === ' ' || (it.name[i] >= 'A' && it.name[i] <= 'Z'); return (b ? 150 : 100) - i * 0.5 - l.length * 0.1 + it.rank; } let p = -1, gaps = 0; for (const ch of q) { const n = l.indexOf(ch, p + 1); if (n < 0) return -1; gaps += n - p - 1; p = n; } return 40 - gaps * 0.8 - l.length * 0.1 + it.rank; }
function openJump(pre){ if (jump) return; jump = { cam: { ...S.cam }, res: [], cur: 0, text: false }; $('jump').style.display = 'block'; const inp = $('jin'); inp.value = pre || ''; inp.focus(); $('jhint').innerHTML = '<kbd>↑</kbd><kbd>↓</kbd> choose · <kbd>⏎</kbd> go · <kbd>esc</kbd> stay where you were · start with <kbd>/</kbd> to search text · every match lights up on the map'; if (pre) setTimeout(runJump, 0); else $('jres').innerHTML = ''; }
function closeJump(restore){ if (!jump) return; const j = jump; jump = null; $('jump').style.display = 'none'; S.pings = null; if (restore) CV.flyTo(j.cam); CV.render(); }
async function runJump(){ if (!jump) return; const raw = $('jin').value; const P = [];
  if (raw[0] === '/') { jump.text = true; const q = raw.slice(1); if (q.length < 3) { $('jres').innerHTML = '<div class="empty">type at least 3 characters to search all source text</div>'; return; }
    const missing = []; for (let c = 0; c < D.srcChunks; c++) if (!D.chunkState[c]) missing.push(c); if (missing.length) { $('jres').innerHTML = '<div class="empty">loading all source text…</div>'; for (const o of N) if (o.k === 'f' && o.chunk != null && !D.chunkState[o.chunk]) CV.lines(o.id); await Promise.all(D.chunkState); if (!jump || $('jin').value !== raw) return; }
    const ci = q === q.toLowerCase(), res = []; let total = 0; const perFile = new Map();
    for (const [fid, lines] of D.src) { for (let i = 0; i < lines.length; i++) { const s = ci ? lines[i].toLowerCase() : lines[i]; if (s.indexOf(q) >= 0) { total++; perFile.set(fid, (perFile.get(fid) || 0) + 1); if (res.length < 60) res.push({ fid, line: i + 1, text: lines[i].trim() }); } } }
    jump.res = res.map(r => { const s = CV.symAtLine(r.fid, r.line); return { id: s >= 0 ? s : r.fid, r }; }); jump.cur = 0;
    $('jres').innerHTML = (res.length ? '<div class="grp">' + total + ' lines in ' + perFile.size + ' files</div>' : '<div class="empty">no text matches</div>') + jump.res.map((x, i) => '<button class="row" data-j="' + i + '" style="' + stripe(x.r.fid) + '"><div class="u" style="color:var(--text)">' + esc(x.r.text.slice(0, 140)) + '</div><div class="p">' + esc(N[x.r.fid].path) + ':' + x.r.line + '</div></button>').join('');
    for (const [fid] of perFile) P.push({ id: fid }); S.pings = P; jcur(); return; }
  jump.text = false; const q = raw.trim().toLowerCase(); if (!q) { $('jres').innerHTML = ''; S.pings = null; CV.render(); return; }
  const sc = []; for (const it of jumpIdx) { const s = score(q, it); if (s > 0) sc.push([s, it]); } sc.sort((a, b) => b[0] - a[0]); jump.res = sc.slice(0, 14).map(x => ({ id: x[1].id })); jump.cur = 0;
  $('jres').innerHTML = jump.res.length ? jump.res.map((x, i) => { const o = N[x.id]; const nm = CV.label(x.id), k = nm.toLowerCase().indexOf(q); const hn = k >= 0 ? esc(nm.slice(0, k)) + '<b>' + esc(nm.slice(k, k + q.length)) + '</b>' + esc(nm.slice(k + q.length)) : esc(nm); return '<button class="row" data-j="' + i + '" style="' + stripe(x.id) + '"><div class="n"><span>' + (o.k === 's' ? (GLYPH[o.sk] || '·') : o.k === 'f' ? '·' : '▦') + ' ' + hn + '</span><em>' + (o.k === 's' ? o.sk : o.k === 'f' ? 'file' : 'district') + '</em></div><div class="p">' + esc(o.k === 's' ? N[D.fileOf[x.id]].path + ':' + o.a : relPath(x.id)) + '</div></button>'; }).join('') : '<div class="empty">nothing named like that — try <b>/' + esc(q) + '</b> to search text</div>';
  sc.slice(0, 70).forEach(x => P.push({ id: x[1].id })); S.pings = P; jcur(); }
function jcur(){ const rows = $('jres').querySelectorAll('.row'); rows.forEach((e, i) => e.classList.toggle('cur', i === jump.cur)); if (rows[jump.cur]) rows[jump.cur].scrollIntoView({ block: 'nearest' }); const hot = jump.res[jump.cur]; if (S.pings) { S.pings = S.pings.filter(p => !p.hot); if (hot) S.pings.push({ id: hot.id, hot: true }); } CV.render(); }
function jumpGo(){ const x = jump && jump.res[jump.cur]; closeJump(false); if (x) CV.focus(x.id); }

// ---------- keys ----------
function spatial(dir){ const id = S.sel; if (id == null) { CV.focus(D.root.children.slice().sort((a, b) => b.lines - a.lines)[0].id, { mode: false }); return; } const v = D.V[id]; if (!v || !v.parent) return; const cx = v.x + v.w / 2, cy = v.y + v.h / 2; let best = null, bs = 1e18; const dx = dir === 'ArrowLeft' ? -1 : dir === 'ArrowRight' ? 1 : 0, dy = dir === 'ArrowUp' ? -1 : dir === 'ArrowDown' ? 1 : 0;
  for (const c of v.parent.children) { if (c === v) continue; const ox = c.x + c.w / 2 - cx, oy = c.y + c.h / 2 - cy; const prim = ox * dx + oy * dy; if (prim <= 0) continue; const edge = dx ? Math.max(0, Math.abs(ox) - (c.w + v.w) / 2) : Math.max(0, Math.abs(oy) - (c.h + v.h) / 2); const sec = dx ? Math.max(0, Math.abs(oy) - (c.h + v.h) / 2 + Math.min(c.h, v.h) * 0.5) : Math.max(0, Math.abs(ox) - (c.w + v.w) / 2 + Math.min(c.w, v.w) * 0.5); const sc = edge + sec * 3 + prim * 0.05; if (sc < bs) { bs = sc; best = c; } }
  if (best) CV.focus(best.id, { mode: false }); }
function sibling(d){ const id = S.sel, o = N[id], fid = D.fileOf[id]; const list = N[fid].syms.filter(s => N[s].depth <= o.depth); const i = list.indexOf(id) + d; if (i >= 0 && i < list.length) CV.focus(list[i]); }
function dive(){ const id = S.sel; if (id == null) return; const o = N[id]; if (o.k === 's') { const k = (D.ch[id] || []).find(c => N[c].k === 's'); if (k != null) CV.focus(k); else if (S.mode !== 'read') CV.focus(id); } else if (o.k === 'f') { const s = o.syms.find(s => N[s].depth === 0); if (s != null) CV.focus(s); else CV.focus(id); } else { const v = D.V[id]; const c = v.children.slice().sort((a, b) => b.lines - a.lines)[0]; if (c) CV.focus(c.id, { mode: S.mode === 'read' ? undefined : false }); } }
function up(){ if (S.sel == null) return; const p = CV.pathOf(S.sel); if (p.length >= 2 && p[p.length - 2] !== D.root.id) CV.focus(p[p.length - 2], { mode: S.mode === 'read' ? undefined : false }); else deselect(); }
function back(d){ const i = S.trailPos + d; if (i < 0 || i >= S.trail.length) return; S.trailPos = i; CV.focus(S.trail[i], { noTrail: true }); }
function buildTour(){ const t = []; const mains = []; for (const o of N) if (o.k === 's' && o.n === 'main' && !o.test && !N[D.fileOf[o.id]].test) mains.push(o.id); mains.sort((a, b) => ((D.symOut.get(b) || { size: 0 }).size) - ((D.symOut.get(a) || { size: 0 }).size)); t.push(...mains.slice(0, 2)); const ds = []; (function w(v){ if (v.kind !== 'd') return; if (v !== D.root && (v.pkg || v.depth === 1) && v.lines > D.repo.totalLines * 0.004) ds.push(v); if (!v.pkg) for (const c of v.children) w(c); })(D.root); ds.sort((a, b) => a.y - b.y || a.x - b.x); for (const v of ds) { t.push(v.id); const inside = new Set(CV.filesUnder(v.id)); let best = -1, bw = 0; for (const f of inside) for (const s of N[f].syms) { const inn = D.symIn.get(s); if (!inn) continue; let c = 0; for (const [x] of inn) if (!inside.has(D.fileOf[x])) c++; if (c > bw) { bw = c; best = s; } } if (best >= 0) t.push(best); } return t; }
function tourStep(d){ if (!tour) { tour = { list: buildTour(), pos: -1 }; } tour.pos = Math.max(0, Math.min(tour.list.length - 1, tour.pos + d)); CV.focus(tour.list[tour.pos]); $('status').insertAdjacentHTML('afterbegin', '<span>tour ' + (tour.pos + 1) + ' / ' + tour.list.length + '</span>'); }
function flag(){ if (S.sel == null) return; if (S.flags.has(S.sel)) { S.flags.delete(S.sel); renderLens(); renderTrail(); renderStatus(); CV.Review && CV.Review.renderRoute(); return; } openJump(''); jump.note = S.sel; $('jin').placeholder = 'why is this flagged? (enter to save)'; $('jres').innerHTML = ''; $('jhint').textContent = 'A flag marks this place for follow-up; flags are the output of a review.'; }
function copyFlags(){ const out = [...S.flags].map(([id, note]) => '- ' + (N[id].k === 's' ? N[D.fileOf[id]].path + ':' + N[id].a + ' ' + N[id].n : relPath(id)) + ' — ' + note).join('\n'); if (navigator.clipboard) navigator.clipboard.writeText(out).catch(() => {}); const b = $('copyFlags'); if (b) b.textContent = 'copied'; }
document.addEventListener('keydown', e => {
  if (e.target.closest && e.target.closest('#note')) return;
  if ($('help').style.display === 'flex') { if (e.key === 'Escape' || e.key === '?') { $('help').style.display = 'none'; e.preventDefault(); } return; }
  if (jump) { if (e.key === 'Escape') { const note = jump.note; closeJump(note == null); e.preventDefault(); } else if (e.key === 'Enter') { e.preventDefault(); if (jump.note != null) { const id = jump.note, v = $('jin').value.trim() || 'flagged'; closeJump(false); $('jin').placeholder = 'jump to a symbol, file or district…'; S.flags.set(id, v); renderLens(); renderTrail(); renderStatus(); CV.Review && CV.Review.renderRoute(); } else jumpGo(); } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (jump.res.length) { jump.cur = (jump.cur + (e.key === 'ArrowDown' ? 1 : -1) + jump.res.length) % jump.res.length; jcur(); } } return; }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openJump(''); return; }
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  const k = e.key, sym = S.sel != null && N[S.sel].k === 's';
  if ((k === 'c' || k === 'C') && CV.Notes) { CV.Notes.toggle(); e.preventDefault(); return; }
  if (k === 'Escape' && S.commenting) { CV.Notes.toggle(false); e.preventDefault(); return; }
  if (k.length === 1 && /[A-Za-z_\/]/.test(k)) { openJump(''); return; }
  if (k === '?') { showHelp(); e.preventDefault(); return; }
  if ((k === '[' || k === ']') && S.sel != null) { setDep((S.depDepth || 1) + (k === ']' ? 1 : -1)); e.preventDefault(); return; }
  if (k === '!') { flag(); e.preventDefault(); return; }
  if (k === '`') { $('focus').classList.add('before'); return; }
  if (k === 'Escape') { if (S.col !== 'mid') { S.col = 'mid'; cursor(); } else up(); e.preventDefault(); return; }
  if (k === 'Backspace') { if (CV.Hist) CV.Hist.go(e.shiftKey ? 1 : -1); else back(e.shiftKey ? 1 : -1); e.preventDefault(); return; }
  if (k === ' ') { e.preventDefault(); if (S.sel == null) return; setMode(S.mode === 'read' ? 'map' : 'read'); if (S.mode === 'read') renderLens(); return; }
  if (k === 'Tab') { e.preventDefault(); if (S.chg) CV.Review.step(e.shiftKey ? -1 : 1); else tourStep(e.shiftKey ? -1 : 1); return; }
  if (k >= '1' && k <= '9') { if (sym && S.mode === 'read' && k <= '3') { S.dens = +k; S.expand = null; renderFocus(); } return; }
  if (k === 'Enter') { e.preventDefault(); if (S.col !== 'mid') { const id = S.lists[S.col][S.cur]; if (id != null) CV.focus(id); } else dive(); return; }
  if (k.startsWith('Arrow')) { e.preventDefault(); const side = k === 'ArrowLeft' ? 'in' : k === 'ArrowRight' ? 'out' : null;
    if (S.col !== 'mid') { if (!side) { const n = S.lists[S.col].length; S.cur = Math.max(0, Math.min(n - 1, S.cur + (k === 'ArrowDown' ? 1 : -1))); cursor(); } else if (side === S.col) { const id = S.lists[S.col][S.cur]; if (id != null) CV.focus(id); } else { S.col = 'mid'; cursor(); } return; }
    if (sym && S.mode === 'read') { if (side) { CV.callNav && CV.callNav(side); } else sibling(k === 'ArrowDown' ? 1 : -1); return; }
    spatial(k); } });
document.addEventListener('keyup', e => { if (e.key === '`') $('focus').classList.remove('before'); });
document.addEventListener('input', e => { if (e.target.id === 'depRange') { const el = e.target; setDep(+el.value); const n = $('depRange'); if (n) n.focus(); } });
$('jin').addEventListener('input', () => { if (jump && jump.note == null) runJump(); });
document.addEventListener('click', e => { const t = e.target.closest('[data-depdir],[data-tree],[data-panel],[data-id],[data-t],[data-j],[data-lens],[data-chg],[data-repo],[data-dens],[data-exp],[data-filediff],[data-stop],#helpBtn,#copyFlags,#help'); if (!t) return;
  if (t.id === 'helpBtn') return showHelp(); if (t.id === 'help') { if (e.target === t) t.style.display = 'none'; return; } if (t.id === 'copyFlags') return copyFlags();
  const d = t.dataset; if (d.depdir) return setDep(null, d.depdir); if (d.panel) return togglePanel(d.panel); if (d.tree != null) { const v = D.V[+d.tree]; if (v.kind === 'd') { treeOpen.has(v.id) ? treeOpen.delete(v.id) : treeOpen.add(v.id); renderTree(); } else CV.focus(v.id); return; } if (d.j != null) { jump.cur = +d.j; jumpGo(); } else if (d.stop != null) CV.Review.go(+d.stop); else if (d.id != null) CV.focus(+d.id); else if (d.t != null) { S.trailPos = +d.t; CV.focus(S.trail[+d.t], { noTrail: true }); } else if (d.lens) setLens(d.lens); else if (d.chg != null) CV.Review.toggle(+d.chg); else if (d.repo != null) boot(+d.repo); else if (d.dens) { S.dens = +d.dens; S.expand = null; renderFocus(); } else if (d.exp) { S.expand = S.sel; if (S.dens === 2) S.dens = 3; const st = $('focus').scrollTop; renderFocus(); $('focus').scrollTop = st; } else if (d.filediff) { S.fileDiff = +d.filediff; renderFocus(); } });
function showHelp(){ $('helpCard').innerHTML = '<h3>Atlas — one map that never rearranges</h3><p>The repository is a territory. Area is code volume, position is permanent, each district keeps one hue. You are always standing somewhere on it; the lens shows what uses that place and what it uses. A change set is weather over the same map.</p><table>' + [
  ['any letter', 'Jump: fuzzy-find any symbol, file or district. Every match lights up on the map. Start with <kbd>/</kbd> to search text.'],
  ['scroll · pinch · drag', 'Zoom and pan the map — all the way down to readable code. Double-click frames a thing.'],
  ['click', 'Stand on it: the lens opens with <span style="color:var(--in)">Used by</span> · Focus · <span style="color:var(--out)">Uses</span>.'],
  ['<kbd>←</kbd> <kbd>→</kbd>', 'On a symbol: step into Used by / Uses; again to walk there. On a file or district: move across the map.'],
  ['<kbd>↑</kbd> <kbd>↓</kbd>', 'Previous / next symbol in the file (or neighbour on the map).'],
  ['<kbd>⏎</kbd> · <kbd>esc</kbd>', 'Go in · go up one level.'],
  ['<kbd>⌫</kbd>', 'Back along your trail (<kbd>⇧⌫</kbd> forward).'],
  ['<kbd>space</kbd>', 'Full map ⇄ map + lens.'],
  ['<kbd>1</kbd> <kbd>2</kbd> <kbd>3</kbd>', 'Reading density on a symbol: outline · skeleton (control flow + calls) · full. On the map: <kbd>1</kbd>–<kbd>7</kbd> switch the tint.'],
  ['<kbd>tab</kbd>', 'Next stop. In a review: mark this stop seen and walk on, in story order. Otherwise: the automatic tour of landmarks. <kbd>⇧tab</kbd> goes back.'],
  ['<kbd>`</kbd> (hold)', 'In a review: show the code before the change.'],
  ['<kbd>!</kbd>', 'Flag this place with a note. Flags are what a review produces.']
 ].map(r => '<tr><td>' + r[0] + '</td><td>' + r[1] + '</td></tr>').join('') + '</table><p style="margin-top:12px">Prototype notes: references are resolved heuristically from tree-sitter syntax (no language server), so Used by / Uses can miss or mis-attribute some edges. The map layout is computed once per snapshot here; the real tool persists it so nothing moves unless you ask.</p>'; $('help').style.display = 'flex'; }

// ---------- boot ----------
async function boot(i){
  repoIdx = i; $('loading').style.display = 'flex'; $('loading').textContent = 'surveying ' + REPOS[i][0] + '…';
  try { await CV.load(REPOS[i][1]); } catch (e) { $('loading').textContent = 'could not load ' + REPOS[i][0] + ': ' + e.message; return; }
  D = CV.D; N = D.N; S.sel = null; S.rel = null; S.trail = []; S.trailPos = -1; S.chg = null; S.pings = null; S.seen = new Map(); S.seenLog = []; S.flags = new Map(); S.dens = 0; tour = null; setMode('map'); $('app').classList.remove('review'); treeOpen.clear(); S.entry = null; S.flow = null; $('focus').dataset.src = ''; srcEls = null;
  try { const log = JSON.parse(localStorage.getItem('atlas-seen-' + D.repo.name + '-' + D.repo.head) || '[]'); for (const [f, a, b] of log) if (N[f] && N[f].k === 'f') { let m = S.seen.get(f); if (!m) S.seen.set(f, m = { bits: new Uint8Array(N[f].lines + 2), n: 0 }); for (let L = a; L <= b && L < m.bits.length; L++) if (!m.bits[L]) { m.bits[L] = 1; m.n++; } } S.seenLog = log; } catch (e) {}
  buildJump(); CV.Review && CV.Review.init(); renderTop(); renderCrumbs(); renderTrail(); renderStatus();
  $('coach').style.display = ''; $('coach').innerHTML = '<b>scroll</b> to zoom into the code · <b>click</b> anything to stand on it · <b>just type</b> to jump · <kbd>tab</kbd> takes the tour · <kbd>?</kbd> keys';
  CV.resize(); CV.flyTo(CV.fitCam(CV.rootBox(), 0.04), true); renderCrumbs(); $('loading').style.display = 'none';
  applyPanels(); if (S.P.tree) { treeInit(); renderTree(); } if (S.P.flow) CV.Entry.open();
}
window.addEventListener('DOMContentLoaded', () => { CV.initMap($('map')); new MutationObserver(() => { renderTop(); CV.render(); }).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] }); const q = new URLSearchParams(location.search).get('repo'); boot(Math.max(0, REPOS.findIndex(r => r[0] === q))); });
CV.boot = boot;
})();
