// core.js — data loading, graph, stable layout
(function(){
const CV = window.CV = { LH:16, COL:660, COLCH:88, PADX:18, HEAD:44, TW:44 };

CV.load = async function(base, onProgress){
  const D = CV.D = { base };
  onProgress && onProgress('index');
  const idx = await (await fetch(base + '/index.json')).json();
  onProgress && onProgress('shapes');
  const sf = (idx.shapes && idx.shapes.file) || 'shapes.bin', sr = await fetch(base + '/' + sf);
  if (/\.txt$/.test(sf)) { const b = atob((await sr.text()).trim()); const u = new Uint8Array(b.length); for (let i = 0; i < b.length; i++) u[i] = b.charCodeAt(i); D.shapes = u; } else D.shapes = new Uint8Array(await sr.arrayBuffer());
  D.repo = idx.repo; D.N = idx.nodes; D.edges = idx.edges; D.changeFiles = idx.changes || []; D.srcChunks = idx.srcChunks;
  const N = D.N, n = N.length;
  D.ch = new Array(n);
  for (let i = 0; i < n; i++) { N[i].id = i; }
  for (let i = 1; i < n; i++) { const p = N[i].p; (D.ch[p] || (D.ch[p] = [])).push(i); }
  // file of each symbol, depth, flattened symbol lists
  D.fileOf = new Int32Array(n).fill(-1);
  for (let i = 0; i < n; i++) {
    const o = N[i];
    if (o.k === 'f') { D.fileOf[i] = i; o.syms = []; if (!o.lines || o.lines < 1) o.lines = 1; }
    else if (o.k === 's') { const f = D.fileOf[o.p]; D.fileOf[i] = f; o.depth = N[o.p].k === 's' ? N[o.p].depth + 1 : 0; if (f >= 0) N[f].syms.push(i); }
  }
  for (const o of N) if (o.k === 'f') o.syms.sort((a, b) => N[a].a - N[b].a || N[b].b - N[a].b);
  // graph
  D.symOut = new Map(); D.symIn = new Map(); D.fOut = new Map(); D.fIn = new Map();
  const add = (m, a, b, w) => { let x = m.get(a); if (!x) m.set(a, x = new Map()); x.set(b, (x.get(b) || 0) + w); };
  const fedge = (a, b, w) => { if (a === b || a < 0 || b < 0) return; add(D.fOut, a, b, w); add(D.fIn, b, a, w); };
  for (const e of D.edges) {
    const [a, b, w, k] = e;
    if (!N[a] || !N[b]) continue;
    if (k === 'r') { add(D.symOut, a, b, w); add(D.symIn, b, a, w); fedge(D.fileOf[a], D.fileOf[b], w); }
    else if (k === 'i') {
      if (N[b].k === 'd') { const fs = (D.ch[b] || []).filter(c => N[c].k === 'f' && !N[c].test); for (const f of fs) fedge(a, f, w / fs.length); }
      else fedge(D.fileOf[a] >= 0 ? D.fileOf[a] : a, D.fileOf[b] >= 0 ? D.fileOf[b] : b, w);
    }
  }
  for (const o of N) if (o.k === 'f') { o.fanIn = (D.fIn.get(o.id) || new Map()).size; o.fanOut = (D.fOut.get(o.id) || new Map()).size; let m = 0; for (const s of o.syms) if (N[s].cx > m) m = N[s].cx; o.cx = m; }
  D.src = new Map(); D.chunkState = [];
  CV.buildView();
  return D;
};

CV.lines = function(fid){ // returns array of lines or null (and starts loading)
  const D = CV.D; const got = D.src.get(fid); if (got) return got;
  const c = D.N[fid].chunk; if (c == null || D.N[fid].nosrc) return null;
  if (!D.chunkState[c]) {
    D.chunkState[c] = fetch(D.base + '/src-' + c + '.json').then(r => r.json()).then(j => {
      for (const k in j) { const t = j[k]; const a = t.split('\n'); if (a.length > 1 && a[a.length - 1] === '') a.pop(); D.src.set(+k, a); }
      CV.onData && CV.onData();
    }).catch(e => { console.error(e); D.chunkState[c] = null; });
  }
  return null;
};
CV.linesAsync = async function(fid){ const a = CV.lines(fid); if (a) return a; await CV.D.chunkState[CV.D.N[fid].chunk]; return CV.D.src.get(fid) || []; };

// ---------- layout ----------
function skyline(order, gap, W){
  let sky = [{ x: 0, w: Infinity, y: 0 }]; const pos = []; let maxX = 0, maxY = 0;
  for (const it of order) { const w = it.w + gap, h = it.h + gap; let best = null;
    for (let i = 0; i < sky.length; i++) { const x = sky[i].x; if (x > 0 && x + w > W + gap) break; let y = 0, cover = 0; for (let j = i; j < sky.length && cover < w; j++) { if (sky[j].y > y) y = sky[j].y; cover += sky[j].w; } if (!best || y < best.y - 1e-6) best = { x, y }; }
    pos.push([best.x, best.y]); const nx = best.x, ne = nx + w, ny = best.y + h, out = [];
    for (const s of sky) { const se = s.x + s.w; if (se <= nx || s.x >= ne) { out.push(s); continue; } if (s.x < nx) out.push({ x: s.x, w: nx - s.x, y: s.y }); if (se > ne) out.push({ x: ne, w: se - ne, y: s.y }); }
    out.push({ x: nx, w, y: ny }); out.sort((p, q) => p.x - q.x); sky = out; if (ne - gap > maxX) maxX = ne - gap; if (ny - gap > maxY) maxY = ny - gap; }
  return { pos, w: maxX, h: maxY };
}
const bySize = (a, b) => b.h - a.h || b.w - a.w || (a.name < b.name ? -1 : 1);
// strata: sibling districts are banded so that what uses the others sits on top and what everything rests on sits at the bottom
function strata(v){
  const D = CV.D, dirs = v.children.filter(c => c.kind === 'd'); if (dirs.length < 3) return null;
  const of = new Map(); v.children.forEach((c, i) => { for (const f of c.fl) of.set(f, i); });
  const inn = new Float64Array(v.children.length), out = new Float64Array(v.children.length); let any = 0;
  v.children.forEach((c, i) => { for (const f of c.fl) { const m = D.fOut.get(f); if (m) for (const [t, w] of m) { const j = of.get(t); if (j != null && j !== i) { out[i] += w; inn[j] += w; any++; } } } });
  if (!any) return null;
  const bands = [[], [], [], []];
  v.children.forEach((c, i) => { const tot = inn[i] + out[i]; c.strat = tot ? (inn[i] - out[i]) / (tot + 1) : 2; bands[c.kind !== 'd' || !tot ? 3 : c.strat < -0.25 ? 0 : c.strat > 0.25 ? 2 : 1].push(c); });
  const res = bands.filter(b => b.length); if (res.length < 2) return null; res.forEach(b => b.sort(bySize)); return [[].concat(...res)];
}
function pack(items, gap, aspect, bands, aw){
  if (items.length === 1) { items[0].x = 0; items[0].y = 0; return { w: items[0].w, h: items[0].h }; }
  bands = bands || [items.slice().sort(bySize)];
  let area = 0, maxW = 0; for (const it of items) { area += (it.w + gap) * (it.h + gap); if (it.w > maxW) maxW = it.w; }
  let best = null; const bgap = bands.length > 1 ? gap * 1.6 : 0;
  for (const f of [0.6, 0.72, 0.85, 0.95, 1.05, 1.18, 1.32, 1.5, 1.75, 2.1, 2.6, 3.2, 4]) {
    const W = Math.max(maxW, Math.sqrt(area * aspect) * f); let y = 0, w = 0; const parts = [];
    for (const b of bands) { const r = skyline(b, gap, W); parts.push([b, r, y]); y += r.h + bgap; if (r.w > w) w = r.w; }
    const h = y - bgap, score = (w * h) / area * (1 + aw * Math.abs(Math.log((w / h) / aspect)));
    if (!best || score < best.score) best = { parts, w, h, score };
  }
  for (const [b, r, y] of best.parts) b.forEach((it, i) => { it.x = r.pos[i][0]; it.y = r.pos[i][1] + y; });
  return { w: best.w, h: best.h };
}

CV.buildView = function(){
  const D = CV.D, N = D.N, { LH, COL, PADX, HEAD } = CV;
  D.V = new Array(N.length);
  function build(id, parent, depth){
    const o = N[id];
    if (o.k === 'f') {
      if (o.gen && o.lines > 3000) { D.hidden = (D.hidden || 0) + o.lines; return null; }
      const n = o.lines, k = Math.max(1, Math.round(Math.sqrt(n * LH / (COL * 1.25)))), R = Math.ceil(n / k);
      const v = { id, kind: 'f', name: o.n, o, parent, depth, k, R, w: k * COL + PADX, h: HEAD + R * LH + 14, lines: n, files: 1, ids: [id], fl: [id] };
      D.V[id] = v; return v;
    }
    if (o.k !== 'd') return null;
    let name = id === 0 ? D.repo.name : o.n, cur = id; const ids = [id]; let pkg = o.pkg;
    for (;;) { const kids = (D.ch[cur] || []).filter(c => N[c].k !== 's'); if (kids.length === 1 && N[kids[0]].k === 'd' && id !== 0) { cur = kids[0]; name += '/' + N[cur].n; ids.push(cur); pkg = pkg || N[cur].pkg; } else break; }
    const v = { id: cur, kind: 'd', name, o: N[cur], parent, depth, children: [], lines: 0, files: 0, ids, pkg, fl: [] };
    for (const c of (D.ch[cur] || [])) { const cv = build(c, v, depth + 1); if (cv && cv.lines > 0) { v.children.push(cv); v.lines += cv.lines; v.files += cv.files; for (const f of cv.fl) v.fl.push(f); } }
    for (const i of ids) D.V[i] = v;
    if (!v.children.length) return v;
    let a = 0; for (const c of v.children) a += c.w * c.h;
    const gap = Math.max(24, 0.02 * Math.sqrt(a));
    const sz = pack(v.children, gap, depth === 0 ? 1.6 : 1.3, strata(v), depth === 0 ? 1.4 : 0.45);
    const pad = Math.max(20, 0.012 * sz.w), head = Math.max(60, 0.05 * Math.max(sz.w, sz.h * 0.7));
    v.pad = pad; v.head = head; v.w = sz.w + 2 * pad; v.h = sz.h + pad + head + pad * 0.4;
    for (const c of v.children) { c.x += pad; c.y += head + pad * 0.4; }
    return v;
  }
  const root = D.root = build(0, null, 0);
  // absolute coords + hue ranges
  (function place(v, x, y, h0, h1){
    v.x = x; v.y = y; v.hue = (h0 + h1) / 2;
    if (v.kind !== 'd') return;
    let t = h0; const span = h1 - h0;
    const kids = v.children.slice().sort((a, b) => a.name < b.name ? -1 : 1);
    for (const c of kids) { const s = span * c.lines / v.lines; const m = v.depth === 0 ? 0 : s * 0.12; c._h = [t + m, t + s - m]; t += s; }
    for (const c of v.children) place(c, x + c.x, y + c.y, c._h[0], c._h[1]);
  })(root, 0, 0, 200, 560);
  D.maxLast = 0; D.minFirst = 1e12; D.maxRecent = 1; D.maxFan = 1; D.maxCx = 1; D.maxChurn = 1;
  for (const o of N) if (o.k === 'f') { if (o.last > D.maxLast) D.maxLast = o.last; if (o.first && o.first < D.minFirst) D.minFirst = o.first; if (o.recent > D.maxRecent) D.maxRecent = o.recent; if (o.fanIn > D.maxFan) D.maxFan = o.fanIn; if (o.cx > D.maxCx) D.maxCx = o.cx; if (o.churn > D.maxChurn) D.maxChurn = o.churn; }
};

// geometry helpers for lines / symbols inside a file view node
CV.linePos = function(v, line){ const i = Math.max(0, Math.min(v.lines - 1, line - 1)); const c = Math.floor(i / v.R), r = i % v.R; return { x: v.x + CV.PADX + c * CV.COL, y: v.y + CV.HEAD + r * CV.LH, c, r }; };
CV.segments = function(v, a, b){ // rects covering lines a..b
  const out = []; let i = Math.max(0, a - 1); const end = Math.min(v.lines, b);
  while (i < end) { const c = Math.floor(i / v.R), r = i % v.R, cnt = Math.min(end - i, v.R - r); out.push({ x: v.x + CV.PADX + c * CV.COL, y: v.y + CV.HEAD + r * CV.LH, w: CV.COL - 22, h: cnt * CV.LH }); i += cnt; }
  return out;
};
CV.symAtLine = function(fid, line){ const N = CV.D.N; let best = -1; for (const s of N[fid].syms) { const o = N[s]; if (o.a > line) break; if (o.b >= line && (best < 0 || o.depth >= N[best].depth)) best = s; } return best; };
CV.boxOf = function(id){ // world rect for any node id
  const D = CV.D, o = D.N[id]; if (!o) return null;
  if (o.k === 's') { const v = D.V[D.fileOf[id]]; if (!v) return null; const s = CV.segments(v, o.a, o.b); if (!s.length) return null; let x0 = 1e18, y0 = 1e18, x1 = -1e18, y1 = -1e18; for (const r of s) { x0 = Math.min(x0, r.x); y0 = Math.min(y0, r.y); x1 = Math.max(x1, r.x + r.w); y1 = Math.max(y1, r.y + r.h); } return { x: x0, y: y0, w: x1 - x0, h: y1 - y0, first: s[0] }; }
  const v = D.V[id]; return v ? { x: v.x, y: v.y, w: v.w, h: v.h } : null;
};
CV.pathOf = function(id){ // breadcrumb chain of node ids (view-level), root first
  const D = CV.D, out = []; let o = D.N[id];
  while (o && o.k === 's') { out.push(o.id); o = D.N[o.p]; }
  let v = o ? D.V[o.id] : null; while (v) { out.push(v.id); v = v.parent; }
  return out.reverse();
};
CV.label = function(id){ const D = CV.D, o = D.N[id]; if (o.k === 's') return o.n; const v = D.V[id]; return v ? v.name : o.n; };
CV.contains = function(anc, id){ // is node id inside view node/sym anc?
  const D = CV.D; let o = D.N[id];
  while (o && o.k === 's') { if (o.id === anc) return true; o = D.N[o.p]; }
  let v = o ? D.V[o.id] : null; const av = D.N[anc].k === 's' ? null : D.V[anc];
  while (v) { if (v === av) return true; v = v.parent; } return false;
};
CV.filesUnder = function(id){ const D = CV.D, o = D.N[id]; if (o.k === 's') return [D.fileOf[id]]; const out = []; (function w(v){ if (v.kind === 'f') out.push(v.id); else for (const c of v.children) w(c); })(D.V[id]); return out; };

// relations for a selection: aggregated in/out at file level (or symbol level for symbols)
CV.relations = function(id){
  const D = CV.D, o = D.N[id]; const res = { out: new Map(), in: new Map(), symLevel: o.k === 's' };
  if (o.k === 's') {
    const collect = (m, dst) => { const w = (s) => { const x = m.get(s); if (x) for (const [t, wt] of x) if (D.V[D.fileOf[t]] && !CV.contains(id, t)) dst.set(t, (dst.get(t) || 0) + wt); for (const c of (D.ch[s] || [])) if (D.N[c].k === 's') w(c); }; w(id); };
    collect(D.symOut, res.out); collect(D.symIn, res.in); return res;
  }
  const fs = CV.filesUnder(id), inside = new Set(fs);
  for (const f of fs) {
    const a = D.fOut.get(f); if (a) for (const [t, w] of a) if (!inside.has(t) && D.V[t]) res.out.set(t, (res.out.get(t) || 0) + w);
    const b = D.fIn.get(f); if (b) for (const [t, w] of b) if (!inside.has(t) && D.V[t]) res.in.set(t, (res.in.get(t) || 0) + w);
  }
  return res;
};
// group a Map<nodeId,weight> by ancestor at the granularity relative to selection: siblings of the selection's ancestors
CV.groupBy = function(m, selId, level){
  const D = CV.D, selPath = new Set(CV.pathOf(selId)); const g = new Map();
  for (const [t, w] of m) {
    const p = CV.pathOf(t); let i = 0; while (i < p.length - 1 && selPath.has(p[i])) i++;
    let key = p[Math.min(p.length - 1, i + (level || 0))];
    if (D.N[t].k === 's' && level === 'sym') key = t;
    const e = g.get(key) || { id: key, w: 0, n: 0 }; e.w += w; e.n++; g.set(key, e);
  }
  return [...g.values()].sort((a, b) => b.w - a.w);
};
CV.fmt = n => n >= 1e6 ? (n / 1e6).toFixed(1) + 'M' : n >= 1e4 ? Math.round(n / 1e3) + 'k' : n >= 1e3 ? (n / 1e3).toFixed(1) + 'k' : '' + Math.round(n);
})();
