// entry.js — entry points and how execution spreads from one of them, hop by hop, district by district
(function(){
const CV = window.CV, S = CV.S, $ = id => document.getElementById(id);
const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
let D, N, G = null;
const callable = o => o && o.k === 's' && (o.sk === 'fn' || o.sk === 'method');
const short = n => n.split(/[.:]/).pop();
function unitOf(fid){ let v = D.V[fid]; if (!v) return null; v = v.parent; let best = v; for (let x = v; x && x.parent; x = x.parent) { if (x.pkg) { best = x; break; } if (x.depth <= 2) best = x; } return best && best.parent ? best : v; }
function prepare(){
  D = CV.D; N = D.N; if (G && G.D === D) return G;
  const dirOf = new Map(); const anc = fid => { let a = dirOf.get(fid); if (!a) { a = new Set(); for (let p = N[fid].p; p != null && p >= 0 && N[p]; p = N[p].p) { a.add(p); if (!N[p].p && N[p].p !== 0) break; if (p === 0) break; } dirOf.set(fid, a); } return a; };
  const imports = (fa, fb) => { if (fa === fb || N[fa].p === N[fb].p) return true; const m = D.iOut && D.iOut.get(fa); if (!m) return false; if (m.has(fb)) return true; for (const d of anc(fb)) if (m.has(d)) return true; return false; };
  let pass = 0, tot = 0; const raw = [];
  for (const [a, m] of D.symOut) { if (!callable(N[a])) continue; const fa = D.fileOf[a]; for (const [b] of m) { if (!callable(N[b]) || a === b) continue; const fb = D.fileOf[b]; const ok = imports(fa, fb); if (fa !== fb && N[fa].p !== N[fb].p) { tot++; if (ok) pass++; } raw.push([a, b, ok]); } }
  const gate = tot > 0 && pass / tot > 0.45, out = new Map(), inn = new Map(); let dropped = 0;
  for (const [a, b, ok] of raw) { if (gate && !ok) { dropped++; continue; } (out.get(a) || out.set(a, []).get(a)).push(b); (inn.get(b) || inn.set(b, []).get(b)).push(a); }
  const fan = [...inn.values()].map(x => x.length).sort((x, y) => x - y), hubAt = Math.max(24, fan[Math.floor(fan.length * 0.995)] || 24), hubs = new Set(); for (const [b, x] of inn) if (x.length >= hubAt) hubs.add(b);
  G = { D, out, inn, hubs, hubAt, gate, dropped, entries: null }; return G;
}
function reach(id, cap){ const seen = new Set([id]), q = [id], units = new Set(); for (let i = 0; i < q.length && seen.size < cap; i++) { const o = G.out.get(q[i]); if (!o) continue; for (const t of o) { if (seen.has(t) || G.hubs.has(t)) continue; seen.add(t); q.push(t); const u = unitOf(D.fileOf[t]); if (u) units.add(u.id); } } return [seen.size - 1, units.size]; }
const HTTP = /http\.ResponseWriter|\*http\.Request|ServeHTTP|NextRequest|\(req(uest)?\s*[,:)]|gin\.Context|echo\.Context|fiber\.Ctx|HttpRequest|HttpResponse|axum::|actix_web|Request<|@(app|router)\.(get|post|put|delete)/, CLI = /cobra\.Command|clap::|argparse|ArgMatches|commander|yargs|flag\.FlagSet/;
function findEntries(){
  if (G.entries) return G.entries; const groups = { prog: [], http: [], cli: [], other: [] };
  for (const o of N) { if (!callable(o) || o.test) continue; const f = N[D.fileOf[o.id]]; if (!f || f.test || f.gen || !D.V[f.id]) continue; if (!G.out.has(o.id)) continue; const nm = short(o.n), callers = (G.inn.get(o.id) || []).length;
    let g = null; if (nm === 'main') g = 'prog'; else if (o.sig && HTTP.test(o.sig) && callers <= 2) g = 'http'; else if (o.sig && CLI.test(o.sig) && callers <= 2) g = 'cli'; else if (!callers && (o.pub || o.depth === 0)) g = 'other'; if (!g) continue; groups[g].push(o.id); }
  const rank = ids => ids.map(id => { const [n, u] = reach(id, 1500); return { id, n, u, score: u * Math.log(2 + n) }; }).filter(e => e.n > 0).sort((a, b) => b.score - a.score);
  if (groups.other.length > 500) groups.other = groups.other.sort((a, b) => (G.out.get(b) || []).length - (G.out.get(a) || []).length).slice(0, 500);
  G.entries = [['Programs', rank(groups.prog)], ['HTTP handlers', rank(groups.http)], ['Commands', rank(groups.cli)], ['Nothing calls these', rank(groups.other)]].filter(g => g[1].length); return G.entries;
}
function findStart(pick, groups){ const rank = new Map(); groups.forEach(([name, es], gi) => es.forEach((e, i) => rank.set(e.id, [gi, i, name])));
  const dist = new Map([[pick, 0]]), q = [pick]; let best = null, top = null;
  for (let i = 0; i < q.length && q.length < 6000; i++) { const x = q[i], d = dist.get(x); if (x !== pick) { const r = rank.get(x); if (r && (!best || d < best.d || (d === best.d && (r[0] < best.r[0] || (r[0] === best.r[0] && r[1] < best.r[1]))))) best = { root: x, d, r }; }
    const inn = (x === pick || !G.hubs.has(x)) && !G.hubs.has(pick) ? G.inn.get(x) : null; if (!inn || !inn.length) { if (x !== pick && (!top || d > top.d)) top = { root: x, d }; continue; } if (d >= 8) continue; for (const c of inn) if (!dist.has(c)) { dist.set(c, d + 1); q.push(c); } }
  if (best) return { root: best.root, d: best.d, group: best.r[1] >= 6 ? best.r[2] : undefined }; if (top) return top; return { root: pick, d: 0 }; }
let lastChain = [];
function levels(root, K){ const dist = new Map([[root, 0]]), cols = [[root]], hub = [0]; let fr = [root];
  for (let d = 1; d <= K && fr.length; d++) { const nx = []; let h = new Set(); for (const a of fr) { const o = G.out.get(a); if (!o) continue; for (const t of o) { if (G.hubs.has(t)) { h.add(t); continue; } if (dist.has(t)) continue; dist.set(t, d); nx.push(t); } } cols.push(nx); hub.push(h.size); fr = nx; }
  return { dist, cols, hub }; }

function render(){
  const el = $('entry'); if (!S.entry || !S.entryOn || !CV.D) return; prepare(); const groups = findEntries(); const st = S.entry;
  if (st.root == null || !N[st.root] || !callable(N[st.root])) st.root = groups.length ? groups[0][1][0].id : null;

  const pick0 = S.sel != null && N[S.sel] && callable(N[S.sel]) ? S.sel : null;
  if (pick0 != null && pick0 !== st.lastPick && st.root != null && !levels(st.root, st.depth || 3).dist.has(pick0)) { const f = findStart(pick0, groups); st.root = f.root; st.depth = Math.max(3, Math.min(8, f.d)); st.more = null; if (f.group) st.open = f.group; }
  st.lastPick = pick0;
  let list = '';
  for (const [name, es] of groups) {
    const open = st.open === name, show = open ? es.slice(0, 60) : es.slice(0, 6);
    list += '<h6>' + name + '<span>' + es.length + '</span></h6>'
      + show.map(e => '<button class="erow' + (e.id === st.root ? ' cur' : '') + '" data-entry="' + e.id + '"><span class="nm">' + esc(N[e.id].n) + '</span><span class="sz">' + CV.fmt(e.n) + '</span><span class="pp">' + esc(N[D.fileOf[e.id]].path) + '</span></button>').join('')
      + (es.length > 6 && !open ? '<button class="erow more" data-egroup="' + esc(name) + '">+ ' + (es.length - 6) + ' more</button>' : '');
  }
  if (st.root == null) { el.innerHTML = '<div id="elist">' + list + '</div><div id="echart"><div class="esub">No entry points found in this repository.</div></div>'; return; }

  const K = st.depth || 3, L = levels(st.root, K), o = N[st.root];
  const pick = S.sel != null && N[S.sel] && N[S.sel].k === 's' ? S.sel : null, inFlow = pick != null && L.dist.has(pick), chain = [];
  if (inFlow) { let c = pick; chain.unshift(c); while (L.dist.get(c) > 0) { const d = L.dist.get(c), p = (G.inn.get(c) || []).find(x => L.dist.get(x) === d - 1); if (p == null) break; chain.unshift(p); c = p; } }
  const onPath = new Set(chain); lastChain = chain;
  const rows = new Map();
  L.cols.forEach((c, d) => { for (const s of c) { const u = unitOf(D.fileOf[s]); if (!u) continue; let r = rows.get(u.id); if (!r) rows.set(u.id, r = { u, first: d, n: 0, cells: [] }); r.n++; (r.cells[d] || (r.cells[d] = [])).push(s); } });
  let rl = [...rows.values()].sort((a, b) => a.first - b.first || b.n - a.n);
  const total = L.dist.size - 1, units = rl.length;

  const narrow = (el.clientWidth || 1100) < 760; el.classList.toggle('narrow', narrow);
  const W = Math.max(narrow ? 420 : 540, (el.clientWidth || 1100) - (narrow ? 0 : 224) - 52);
  const H = Math.max(360, (el.clientHeight || 720) * (narrow ? 0.74 : 1) - 150);
  const labW = 148, nC = L.cols.length, cw = (W - labW) / nC;
  const gapX = Math.max(38, Math.min(54, cw * 0.25));
  const cellW = Math.max(82, cw - gapX);
  const maxRows = Math.max(3, Math.floor((H - 60) / 48));
  let rest = null;
  if (rl.length > maxRows) {
    const keep = rl.slice().sort((a, b) => b.n - a.n).slice(0, maxRows - 1), ks = new Set(keep);
    rest = { n: 0, units: rl.length - keep.length, cells: [] };
    for (const r of rl) if (!ks.has(r)) { rest.n += r.n; r.cells.forEach((c, d) => { rest.cells[d] = (rest.cells[d] || 0) + c.length; }); }
    rl = rl.filter(r => ks.has(r));
  }
  const rh = Math.min(68, Math.max(46, (H - 58) / (rl.length + (rest ? 1 : 0) + 1)));
  const cellH = Math.max(32, rh - 10);
  const top = 40;
  const th = CV.theme(), dark = th === 'dark', P = CV.pal();

  let mx = 1; for (const r of rl) r.cells.forEach(c => { mx = Math.max(mx, c.length); });
  const cellOf = new Map(); rl.forEach((r, i) => r.cells.forEach((c, d) => { for (const s of c) cellOf.set(s, i * 100 + d); }));

  let svg = '', links = new Map(), moreCell = null;
  for (const [a, d] of L.dist) {
    const ca = cellOf.get(a); if (ca == null) continue;
    for (const t of (G.out.get(a) || [])) {
      if (L.dist.get(t) !== d + 1) continue;
      const cb = cellOf.get(t); if (cb == null) continue;
      const k = ca + '>' + cb; links.set(k, (links.get(k) || 0) + 1);
    }
  }
  let lm = 1; for (const v of links.values()) lm = Math.max(lm, v);

  // Subtle horizontal row guide lines (ultra-quiet architectural alignment)
  for (let i = 0; i < rl.length; i++) {
    const gy = top + i * rh + 2 + cellH / 2;
    svg += '<line x1="' + labW + '" y1="' + gy.toFixed(1) + '" x2="' + (labW + (nC - 1) * cw + cellW).toFixed(1) + '" y2="' + gy.toFixed(1) + '" stroke="' + P.line + '" stroke-width="1"/>';
  }

  // Fan out source/target anchor ports across each cell's edge so ribbons breathe cleanly
  const outPorts = new Map(), inPorts = new Map();
  for (const [k] of links) {
    const [a, b] = k.split('>').map(Number);
    (outPorts.get(a) || outPorts.set(a, []).get(a)).push(b);
    (inPorts.get(b) || inPorts.set(b, []).get(b)).push(a);
  }
  for (const arr of outPorts.values()) arr.sort((p, q) => Math.floor(p / 100) - Math.floor(q / 100));
  for (const arr of inPorts.values()) arr.sort((p, q) => Math.floor(p / 100) - Math.floor(q / 100));
  const portY = (row, list, key) => {
    const n = list.length, idx = list.indexOf(key);
    const span = Math.min(cellH * 0.62, Math.max(0, (n - 1) * 5.5));
    const off = n <= 1 ? 0 : (idx / (n - 1) - 0.5) * span;
    return top + row * rh + 2 + cellH / 2 + off;
  };

  for (const [k, v] of links) {
    const [a, b] = k.split('>').map(Number), ra = Math.floor(a / 100), da = a % 100, rb = Math.floor(b / 100), db = b % 100;
    const x1 = labW + da * cw + cellW;
    const y1 = portY(ra, outPorts.get(a), b);
    const x2 = labW + db * cw;
    const y2 = portY(rb, inPorts.get(b), a);
    const dx = x2 - x1;
    // Slight stagger by row delta so parallel vertical drops stay visually distinct
    const bend = 0.44 + Math.min(0.18, Math.abs(rb - ra) * 0.025);
    const c1 = x1 + dx * bend, c2 = x2 - dx * (1 - bend);
    const srcPig = CV.districtRgb(rl[ra].u.hue, th);
    const sw = (1.1 + 2.6 * Math.sqrt(v / lm)).toFixed(1);
    const op = (0.30 + 0.48 * Math.sqrt(v / lm)).toFixed(2);
    svg += '<path class="lk" d="M' + x1.toFixed(1) + ',' + y1.toFixed(1) + ' C' + c1.toFixed(1) + ',' + y1.toFixed(1) + ' ' + c2.toFixed(1) + ',' + y2.toFixed(1) + ' ' + x2.toFixed(1) + ',' + y2.toFixed(1) + '" stroke="' + CV.rgbCss(srcPig) + '" stroke-width="' + sw + '" opacity="' + op + '"/>';
  }

  // Column headers
  for (let d = 0; d < nC; d++) {
    const cx = labW + d * cw;
    svg += '<text class="hd" x="' + cx + '" y="14">' + (d === 0 ? 'start' : d === 1 ? '1 call away' : d + ' calls away') + '</text>'
      + '<text class="hq" x="' + cx + '" y="29">' + (d === 0 ? '' : L.cols[d].length + ' new') + '</text>';
  }

  // Rows & high-contrast pigment-accented cells
  const baseSurf = dark ? [18, 20, 27] : [248, 247, 244];
  rl.forEach((r, i) => {
    const y = top + i * rh;
    const pig = CV.districtRgb(r.u.hue, th);
    const pigCss = CV.rgbCss(pig);
    // Row label with crisp left pigment bar
    svg += '<rect x="0" y="' + (y + 3) + '" width="3" height="' + (cellH - 2) + '" fill="' + pigCss + '"/>'
      + '<text class="un" x="12" y="' + (y + 18) + '" data-id="' + r.u.id + '">' + esc(clip(r.u.name, 18)) + '</text>'
      + '<text class="hq" x="12" y="' + (y + 33) + '">' + r.n + (r.n === 1 ? ' fn' : ' fns') + '</text>';

    r.cells.forEach((c, d) => {
      const x = labW + d * cw;
      const t = Math.sqrt(c.length / mx);
      // Calibrated high-contrast interior tint + vivid 3px left pigment bar
      const mixAmt = dark ? (0.14 + 0.19 * t) : (0.11 + 0.16 * t);
      const fillCss = CV.rgbCss(CV.mixRgb(baseSurf, pig, mixAmt));
      const isRootCell = d === 0 && c.includes(st.root);
      svg += '<rect x="' + x + '" y="' + (y + 2) + '" width="' + cellW.toFixed(1) + '" height="' + cellH.toFixed(1) + '" fill="' + fillCss + '"/>'
        + '<rect x="' + x + '" y="' + (y + 2) + '" width="' + (isRootCell ? 4 : 3) + '" height="' + cellH.toFixed(1) + '" fill="' + pigCss + '"/>';

      if (st.more === r.u.id + ':' + d) moreCell = { x, y: y + 2, c };
      const names = c.slice().sort((a, b) => (onPath.has(b) - onPath.has(a)) || ((G.out.get(b) || []).length - (G.out.get(a) || []).length));
      const lineStep = 14.5;
      const fit = Math.max(1, Math.floor((cellH - 10) / lineStep));
      const chars = Math.max(8, Math.floor((cellW - 15) / 6.35));
      const one = fit === 1 && c.length > 1;
      const showN = one ? names.slice(0, 1) : names.slice(0, c.length > fit ? fit - 1 : fit);
      const ty0 = y + 2 + (fit === 1 ? cellH / 2 + 4 : 15.5);

      showN.forEach((s, j) => {
        svg += '<text class="fn' + (s === st.root ? ' root' : '') + (s === pick ? ' pick' : onPath.has(s) ? ' onpath' : '') + '" x="' + (x + 11) + '" y="' + (ty0 + j * lineStep).toFixed(1) + '" data-entry="' + s + '">' + esc(clip(short(N[s].n), one ? Math.max(5, chars - 4) : chars)) + '</text>';
      });
      if (one) {
        svg += '<text class="cmore" data-emore="' + r.u.id + ':' + d + '" text-anchor="end" x="' + (x + cellW - 8).toFixed(1) + '" y="' + ty0.toFixed(1) + '">+' + (c.length - 1) + '</text>';
      } else if (c.length > showN.length) {
        svg += '<text class="cmore" data-emore="' + r.u.id + ':' + d + '" x="' + (x + 11) + '" y="' + (ty0 + showN.length * lineStep).toFixed(1) + '">+' + (c.length - showN.length) + ' more</text>';
      }
    });
  });

  let y = top + rl.length * rh + 4;
  if (rest) {
    svg += '<text class="un q" x="12" y="' + (y + 18) + '">' + rest.units + ' other places</text><text class="hq" x="12" y="' + (y + 33) + '">' + rest.n + ' fns</text>';
    rest.cells.forEach((n, d) => { if (n) svg += '<text class="hq" x="' + (labW + d * cw + 11) + '" y="' + (y + 18) + '">' + n + '</text>'; });
    y += rh;
  }
  svg += '<text class="un q" x="12" y="' + (y + 18) + '">shared helpers</text><text class="hq" x="12" y="' + (y + 33) + '">touched, not followed</text>';
  L.hub.forEach((n, d) => { if (n) svg += '<text class="hq" x="' + (labW + d * cw + 11) + '" y="' + (y + 18) + '">' + n + '</text>'; });

  const say = '<div class="etitle"><b>' + esc(o.n) + '</b><span class="emeta"><strong>' + CV.fmt(total) + '</strong> function' + (total === 1 ? '' : 's') + ' · <strong>' + units + '</strong> place' + (units === 1 ? '' : 's') + ' · <strong>' + K + '</strong> call' + (K === 1 ? '' : 's') + '</span></div>'
    + '<div class="esub">Each column is one call further from the start; each row is a district in its map colour. Calls are inferred' + (G.gate ? ' and checked against imports' : '') + '; a few may be wrong.</div>'
    + '<div class="ctl"><span class="epath">' + esc(N[D.fileOf[st.root]].path) + ':' + o.a + '</span>' + (pick != null && pick !== st.root && callable(N[pick]) ? '<button data-start="' + pick + '">start from ' + esc(clip(short(N[pick].n), 26)) + ' →</button>' : '') + '<span class="gapx">depth</span><input id="entRange" type="range" min="1" max="8" step="1" value="' + K + '"><b>' + K + '</b></div>'
    + (chain.length > 1 ? '<div class="echain">' + chain.map((s, i) => '<button data-entry="' + s + '" class="' + (i === chain.length - 1 ? 'cur' : '') + '">' + esc(short(N[s].n)) + '</button>').join('<i>→</i>') + '</div>' : pick != null && !inFlow && callable(N[pick]) ? '<div class="echain q">' + esc(short(N[pick].n)) + ' is not within ' + K + ' call' + (K === 1 ? '' : 's') + ' of this start.</div>' : '<div class="echain q">Click a function to read it; double-click to start from it.</div>');

  const lst = $('elist') ? $('elist').scrollTop : 0, cst = $('echart') ? [$('echart').scrollLeft, $('echart').scrollTop] : [0, 0];
  el.innerHTML = '<div id="elist">' + list + '</div><div id="echart">' + say + '<div class="ewrap"><svg width="' + W + '" height="' + (y + 44) + '">' + svg + '</svg>' + (moreCell ? '<div class="emore" style="left:' + moreCell.x.toFixed(0) + 'px;top:' + moreCell.y.toFixed(0) + 'px;min-width:' + Math.max(170, cellW).toFixed(0) + 'px"><h6>' + moreCell.c.length + ' functions</h6>' + moreCell.c.slice().sort((a, b) => N[a].n < N[b].n ? -1 : 1).map(s => '<button data-entry="' + s + '" class="' + (s === pick ? 'cur' : '') + '" title="' + esc(N[D.fileOf[s]].path) + '">' + esc(N[s].n) + '</button>').join('') + '</div>' : '') + '</div></div>';
  $('elist').scrollTop = lst; $('echart').scrollLeft = cst[0]; $('echart').scrollTop = cst[1];

  // light the same spread on the map
  const fl = new Map();
  for (const [s, d] of L.dist) { const f = D.fileOf[s]; if (!D.V[f]) continue; const k = Math.min(6, d + 1); if (!fl.has(f) || fl.get(f) > k) fl.set(f, k); }
  S.flow = { dOut: fl, dIn: new Map() }; CV.render(); CV.onFlow && CV.onFlow();
}
const clip = (s, n) => s.length > n ? s.slice(0, Math.max(1, n - 1)) + '…' : s;
CV.Entry = {
  open(){ S.entry = S.entry || { root: null, depth: 3, open: null }; S.entryOn = true; render(); },
  close(){ S.entryOn = false; S.flow = null; CV.render(); CV.onFlow && CV.onFlow(); },
  callees(id){ if (!CV.D) return []; prepare(); return G.out.get(id) || []; },
  links(id){ if (!CV.D) return { inn: [], out: [] }; prepare(); const i = S.entryOn ? lastChain.indexOf(id) : -1; return { inn: G.inn.get(id) || [], out: G.out.get(id) || [], parent: i > 0 ? lastChain[i - 1] : null, next: i >= 0 && i < lastChain.length - 1 ? lastChain[i + 1] : null }; },
  stats(){ if (!CV.D) return null; prepare(); let e = 0; for (const v of G.out.values()) e += v.length; return { gate: G.gate, dropped: G.dropped, hubs: G.hubs.size, edges: e }; },
  render, set(root, depth, grp){ if (!S.entry) return; if (root != null) S.entry.root = root; if (depth != null) S.entry.depth = Math.max(1, Math.min(8, depth)); if (grp !== undefined) S.entry.open = grp; render(); }
};
document.addEventListener('click', e => { if (!S.entryOn || !e.target.closest || S.commenting) return; const t = e.target.closest('#entry [data-entry],#entry [data-egroup],#entry [data-start],#entry [data-emore]'); if (!t) { if (S.entry && S.entry.more && e.target.closest('#entry')) { S.entry.more = null; render(); } return; }
  if (t.dataset.emore) { e.stopPropagation(); S.entry.more = S.entry.more === t.dataset.emore ? null : t.dataset.emore; return render(); } e.stopPropagation(); const d = t.dataset;
  if (d.egroup) return CV.Entry.set(null, null, d.egroup); if (d.start) return CV.Entry.set(+d.start);
  const id = +d.entry; if (t.closest('#elist') || e.detail > 1) { S.entry.root = id; S.entry.more = null; } CV.focus(id); }, true);
document.addEventListener('input', e => { if (e.target.id === 'entRange') { CV.Entry.set(null, +e.target.value); const n = document.getElementById('entRange'); if (n) n.focus(); } });
window.addEventListener('resize', () => { if (S.entryOn) render(); });
})();
