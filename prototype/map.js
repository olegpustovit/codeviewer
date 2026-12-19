// map.js — camera, canvas rendering, curated pigment engine, hit testing
(function(){
const CV = window.CV;
const S = CV.S = { cam: { x: 0, y: 0, z: 0.05 }, sel: null, hover: null, lens: 'district', mode: 'map', chg: null, trail: [], trailPos: -1, rel: null, pings: null, seen: new Map(), stopBox: null };
let cv, ctx, W = 0, H = 0, dpr = 1, dirty = true, anim = null;
const MONO = '"Spline Sans Mono", ui-monospace, Menlo, monospace';
const SANS = '"Schibsted Grotesk", system-ui, -apple-system, sans-serif';
let farNow = 0;

CV.theme = () => {
  const t = document.documentElement.dataset.theme || document.body.dataset.theme;
  if (t === 'light' || t === 'dark') return t;
  return matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
};

const PAL = {
  dark: {
    bg: '#0c0d11', bgRgb: [12, 13, 17],
    mutedTile: '#181b23',
    ink: '240,239,234', text: '#f0efea', dim: '#9499a8', faint: '#686e7d', dimLabel: '#434857',
    line: 'rgba(240,239,234,0.08)',
    sel: '#ff5d42', selFrame: '#f0efea',
    out: '#4c8dff', outRgb: [76, 141, 255],
    in: '#ff7847', inRgb: [255, 120, 71],
    add: '#43c47d', del: '#f26363', ripple: '#e3a83b', seen: '#5c6375',
    comment: '108,116,134', pill: 'rgba(12,13,17,0.88)',
    kw: '#e685b1', str: '#6cd49e', num: '#f58e67', type: '#7db1ff', fn: '#ebc66e'
  },
  light: {
    bg: '#f8f7f4', bgRgb: [248, 247, 244],
    mutedTile: '#e7e5df',
    ink: '17,18,22', text: '#111216', dim: '#5e626c', faint: '#9498a3', dimLabel: '#b2b5be',
    line: 'rgba(17,18,22,0.08)',
    sel: '#e5482e', selFrame: '#111216',
    out: '#1b5bff', outRgb: [27, 91, 255],
    in: '#e55228', inRgb: [229, 82, 40],
    add: '#197a4a', del: '#cf2e3a', ripple: '#b5720c', seen: '#8c929e',
    comment: '131,136,148', pill: 'rgba(248,247,244,0.90)',
    kw: '#962b5c', str: '#1c7247', num: '#c4461e', type: '#1c52b3', fn: '#7e5109'
  }
};
CV.pal = () => PAL[CV.theme()];

// Curated 8-stop architectural pigment wheel (matched perceptual luminance, zero neon/mud)
const STOPS = {
  light: [
    [98, 150, 224],   // Fjord Cobalt
    [138, 126, 220],  // Iris Slate
    [204, 114, 154],  // Orchid Berry
    [224, 122, 98],   // Terracotta Clay
    [222, 164, 76],   // Sunlit Ochre
    [112, 174, 118],  // Botanical Sage
    [74, 166, 154],   // Verdigris Teal
    [86, 158, 198]    // Cerulean Mist
  ],
  dark: [
    [82, 134, 218],   // Luminous Cobalt
    [122, 108, 212],  // Luminous Iris
    [196, 96, 142],   // Luminous Berry
    [214, 106, 82],   // Luminous Terracotta
    [210, 150, 62],   // Luminous Ochre
    [90, 164, 106],   // Luminous Jade
    [62, 158, 146],   // Luminous Verdigris
    [72, 142, 188]    // Luminous Cerulean
  ]
};

CV.mixRgb = (a, b, t) => [
  Math.round(a[0] + (b[0] - a[0]) * t),
  Math.round(a[1] + (b[1] - a[1]) * t),
  Math.round(a[2] + (b[2] - a[2]) * t)
];
CV.rgbCss = rgb => 'rgb(' + rgb[0] + ',' + rgb[1] + ',' + rgb[2] + ')';

CV.districtRgb = function(hue, theme){
  const th = theme || CV.theme();
  const arr = STOPS[th];
  const n = arr.length;
  const u = ((((hue == null ? 200 : hue) - 200) % 360) + 360) % 360 / 360 * n;
  const i0 = Math.floor(u) % n, i1 = (i0 + 1) % n, f = u - Math.floor(u);
  return CV.mixRgb(arr[i0], arr[i1], f);
};

// Frame root without empty top root-header strip since repo title lives in top bar
CV.rootBox = function(){
  const r = CV.D && CV.D.root;
  if (!r) return null;
  const trimTop = r.head * 0.86;
  const trimPad = r.pad * 0.5;
  return { x: r.x + trimPad, y: r.y + trimTop, w: r.w - trimPad * 2, h: r.h - trimTop };
};

const LANGHUE = { rust: 22, go: 190, ts: 212, tsx: 230, js: 50, py: 135, c: 265, cpp: 285, objc: 310 };
CV.LENSES = [
  { id: 'district', name: 'Districts', hint: 'each top-level area keeps one hue everywhere' },
  { id: 'churn', name: 'Activity', hint: 'commits in the last 30 days' },
  { id: 'fanin', name: 'Traffic', hint: 'how many other files depend on this one' },
  { id: 'cx', name: 'Complexity', hint: 'most branch-heavy function in the file' },
  { id: 'tests', name: 'Tests', hint: 'test code vs. product code vs. generated' },
  { id: 'lang', name: 'Language', hint: 'source language' },
  { id: 'seen', name: 'Seen', hint: 'what you have actually read in this browser' }
];
const clamp01 = x => x < 0 ? 0 : x > 1 ? 1 : x;
const ss = (a, b, x) => { const t = clamp01((x - a) / (b - a)); return t * t * (3 - 2 * t); };
const lerp = (a, b, t) => a + (b - a) * t;
const hexRgb = h => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
function hslRgb(h, s, l){ s /= 100; l /= 100; const a = s * Math.min(l, 1 - l), f = n => { const k = (n + h / 30) % 12; return Math.round(255 * (l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)))); }; return [f(0), f(8), f(4)]; }
function ramp(t, dark, hue){ t = clamp01(t); return dark ? hslRgb(hue, 14 + 66 * t, 17 + 36 * t) : hslRgb(hue, 20 + 65 * t, 94 - 44 * t); }
CV.seenFrac = function(fid){ const m = S.seen.get(fid); if (!m) return 0; return Math.min(1, m.n / Math.max(1, CV.D.N[fid].lines)); };

// ---------- level of detail ----------
// lhpx = screen pixels per source line. Every level is a smooth function of it, so nothing pops.
//   < 1.25   pigment tiles with a tonal density silhouette (repo / district)
//   1.25–2.9 pigment recedes to paper, symbol blocks and line silhouettes come up (file)
//   5–6.5    silhouettes hand over to real text (symbols)
//   8–10.5   text takes syntax colour, block names hand over to sticky headers (code)
const farOf = lhpx => 1 - ss(1.25, 2.9, lhpx);
const INK_D = [10, 11, 14], INK_L = [250, 249, 246];
const lum = c => (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) / 255;
// text colour that sits on any fill: a deep or pale tone of that same fill
function textOn(fill, k){ const t = ss(0.36, 0.5, lum(fill)); return CV.mixRgb(CV.mixRgb(fill, INK_L, Math.min(1, k + 0.1)), CV.mixRgb(fill, INK_D, k), t); }

// full-strength tile colour of a file under the current lens
function pigment(v){
  const D = CV.D, th = CV.theme(), dark = th === 'dark', P = PAL[th], o = v.o, L = S.lens;
  if (L === 'district') {
    if (o.gen) return dark ? [46, 51, 64] : [214, 211, 203];
    let base = CV.districtRgb(v.hue, th);
    // subtle deterministic tonal rhythm across sibling files
    const h = ((v.id * 2654435761) >>> 0) % 1000 / 1000, shift = (h - 0.5) * 0.12;
    if (shift > 0) base = CV.mixRgb(base, dark ? [240, 239, 234] : [255, 255, 255], shift);
    else base = CV.mixRgb(base, dark ? [16, 18, 24] : [28, 30, 38], -shift * 0.75);
    if (o.test) base = dark ? CV.mixRgb(base, [40, 44, 56], 0.46) : CV.mixRgb(base, P.bgRgb, 0.31);
    return base;
  }
  if (L === 'churn') return ramp(o.recent ? 0.15 + 0.85 * Math.sqrt(o.recent / D.maxRecent) : 0, dark, 18);
  if (L === 'fanin') return ramp(o.fanIn ? 0.12 + 0.88 * Math.sqrt(o.fanIn / D.maxFan) : 0, dark, 205);
  if (L === 'cx') return ramp(o.cx > 4 ? Math.min(1, Math.log(o.cx / 4) / Math.log(Math.max(5, D.maxCx) / 4)) : 0, dark, 330);
  if (L === 'tests') return o.gen ? (dark ? [27, 29, 34] : [230, 232, 235]) : o.test ? ramp(0.62, dark, 168) : ramp(0.16, dark, 225);
  if (L === 'lang') { const h = LANGHUE[o.lang]; return h == null ? (dark ? [24, 27, 33] : [233, 235, 238]) : ramp(0.5, dark, h); }
  if (L === 'seen') return ramp(CV.seenFrac(v.id) ? 0.2 + 0.8 * CV.seenFrac(v.id) : 0, dark, 150);
  return [34, 34, 34];
}
// how much pigment stays in the paper once the file is open: a tint at file level, fainter under real text
function paperK(v, lhpx){
  const dark = CV.theme() === 'dark', code = ss(5, 10, lhpx);
  if (S.lens !== 'district') return lerp(0.5, 0.3, code);
  if (v.o.gen) return 0.35;
  return dark ? lerp(0.15, 0.085, code) : lerp(0.15, 0.07, code);
}
function fileFill(v, far){ return CV.rgbCss(pigment(v)); }

// ---------- density thumbnails (far levels) ----------
// A neutral mask per file: code darkens, comments lighten whatever pigment lies beneath, so the hint is always tonal.
// Tiers: 1 pixel row per f source lines, TPX / f pixels per text column. Built numerically (exact box filter), lazily, within a frame budget.
const TPX = 48, THUMB_CAP = 18e6;
const thumbs = new Map(); let thumbPx = 0, frameNo = 0, buildDeadline = 0, buildPending = false, fading = false;
function thumb(v, f){
  const key = v.id * 16 + f; let t = thumbs.get(key);
  if (t) { t.used = frameNo; return t; }
  if (performance.now() > buildDeadline) { buildPending = true; return null; }
  const sh = CV.D.shapes, so = (v.o.so || 0) * 2, tw = TPX / f, R = v.R, w = v.k * tw, h = Math.ceil(R / f), n = w * h;
  const code = new Float32Array(n), com = new Float32Array(n), inv = 1 / f, sc = tw / 88;
  for (let i = 0; i < v.lines; i++) {
    const b0 = sh[so + i * 2], len = sh[so + i * 2 + 1]; if (!len) continue;
    const ind = b0 & 127, arr = (b0 & 128) ? com : code, base = Math.floor((i % R) / f) * w + Math.floor(i / R) * tw;
    const x0 = Math.min(tw - 0.6, ind * sc), x1 = Math.min(tw, Math.max(x0 + 0.6, (ind + len) * sc));
    for (let p = Math.floor(x0); p < x1; p++) arr[base + p] += (Math.min(x1, p + 1) - Math.max(x0, p)) * inv;
  }
  const c = document.createElement('canvas'); c.width = w; c.height = h; const g = c.getContext('2d'), im = g.createImageData(w, h), px = im.data;
  for (let i = 0, j = 0; i < n; i++, j += 4) { const a = code[i], m = com[i] * 0.5, s = a + m; if (s <= 0) continue; const gv = 255 * m / s; px[j] = px[j + 1] = px[j + 2] = gv; px[j + 3] = Math.min(255, s * 255); }
  g.putImageData(im, 0, 0);
  t = { c, used: frameNo, born: performance.now(), px: n }; thumbs.set(key, t); thumbPx += n;
  if (thumbPx > THUMB_CAP) for (const [k, o] of thumbs) { if (o.used < frameNo - 1) { thumbs.delete(k); thumbPx -= o.px; if (thumbPx < THUMB_CAP * 0.7) break; } }
  return t;
}

// ---------- tokenizer ----------
const KW = new Set('fn let mut pub impl struct enum trait use mod crate self Self super match if else for while loop return break continue where as in ref move async await dyn unsafe const static type func var package import defer go chan map range select switch case default interface function class extends implements new this export from typeof instanceof void null undefined true false try catch finally throw yield def lambda None True False and or not is with pass raise elif except global nonlocal del assert int char float double long short unsigned signed sizeof typedef union extern inline namespace template public private protected virtual override nil'.split(' '));
const TOKRE = /(\/\/.*$|#(?![!\[]).*$|\/\*.*?(?:\*\/|$))|("(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.){0,3}'|`[^`]*`?)|(\b\d[\w.]*\b)|([A-Za-z_][A-Za-z0-9_]*)|(\s+)|(.)/g;
CV.tokenize = function(line, lang, isComment){
  if (isComment) return [[line, 'c']];
  const out = []; let m; TOKRE.lastIndex = 0; const hash = lang === 'py' || (lang || '').startsWith('other');
  while ((m = TOKRE.exec(line))) {
    if (m[1] != null) { if (m[1][0] === '#' && !hash) { out.push(['#', '']); TOKRE.lastIndex = m.index + 1; continue; } out.push([m[1], 'c']); }
    else if (m[2] != null) out.push([m[2], 's']);
    else if (m[3] != null) out.push([m[3], 'n']);
    else if (m[4] != null) { const w = m[4]; let cls = KW.has(w) ? 'k' : (w[0] >= 'A' && w[0] <= 'Z') ? 't' : (line[TOKRE.lastIndex] === '(' ? 'f' : 'i'); out.push([w, cls]); }
    else { const last = out[out.length - 1]; if (last && last[1] === '' ) last[0] += m[0]; else out.push([m[0], '']); }
  }
  return out;
};
const tokCache = new Map();
function toks(fid, i, line, lang, isC){ let a = tokCache.get(fid); if (!a) tokCache.set(fid, a = []); return a[i] || (a[i] = CV.tokenize(line, lang, isC)); }

// ---------- camera ----------
CV.mapRect = () => ({ w: W, h: H });
CV.resize = function(){ const r = cv.getBoundingClientRect(); dpr = window.devicePixelRatio || 1; W = r.width; H = r.height; cv.width = Math.max(1, Math.round(W * dpr)); cv.height = Math.max(1, Math.round(H * dpr)); dirty = true; };
CV.fitCam = function(b, margin, maxZ){
  margin = margin == null ? 0.08 : margin;
  const z = Math.min(maxZ || 1.15, Math.min(W / (b.w * (1 + 2 * margin)), H / (b.h * (1 + 2 * margin))));
  return { z, x: b.x + b.w / 2 - W / 2 / z, y: b.y + b.h / 2 - H / 2 / z };
};
CV.flyTo = function(target, instant){
  const a = S.cam, b = target; if (!W) return;
  if (instant) { S.cam = { ...b }; anim = null; dirty = true; return; }
  const p0 = [a.x + W / 2 / a.z, a.y + H / 2 / a.z, W / a.z], p1 = [b.x + W / 2 / b.z, b.y + H / 2 / b.z, W / b.z];
  const rho = 1.25, rho2 = rho * rho, rho4 = rho2 * rho2, dx = p1[0] - p0[0], dy = p1[1] - p0[1], d2 = dx * dx + dy * dy; let f, Sx;
  if (d2 < 1e-6) { Sx = Math.log(p1[2] / p0[2]) / rho; f = t => [p0[0] + t * dx, p0[1] + t * dy, p0[2] * Math.exp(rho * t * Sx)]; }
  else { const d1 = Math.sqrt(d2), b0 = (p1[2] * p1[2] - p0[2] * p0[2] + rho4 * d2) / (2 * p0[2] * rho2 * d1), b1 = (p1[2] * p1[2] - p0[2] * p0[2] - rho4 * d2) / (2 * p1[2] * rho2 * d1), r0 = Math.log(Math.sqrt(b0 * b0 + 1) - b0), r1 = Math.log(Math.sqrt(b1 * b1 + 1) - b1); Sx = (r1 - r0) / rho; f = t => { const s = t * Sx, ch = Math.cosh(r0), u = p0[2] / (rho2 * d1) * (ch * Math.tanh(rho * s + r0) - Math.sinh(r0)); return [p0[0] + u * dx, p0[1] + u * dy, p0[2] * ch / Math.cosh(rho * s + r0)]; }; }
  const dur = Math.max(140, Math.min(420, Math.abs(Sx) * 190));
  anim = { t0: performance.now(), dur, f, end: { ...b } }; dirty = true;
};
CV.frame = function(id, opts){ const b = CV.boxOf(id); if (!b) return; opts = opts || {}; const o = CV.D.N[id]; const m = o.k === 's' ? 0.55 : 0.07; let c = CV.fitCam(b, opts.margin != null ? opts.margin : m, o.k === 's' ? 0.62 : 1.0); if (o.k === 's' && b.h * c.z > H * 0.9) { c = { z: c.z, x: b.first.x + b.first.w / 2 - W / 2 / c.z, y: b.first.y - H * 0.12 / c.z }; } CV.flyTo(c, opts.instant); };
CV.render = () => { dirty = true; };
CV.onData = () => { dirty = true; CV.onSrc && CV.onSrc(); };

// ---------- drawing ----------
function vis(x, y, w, h){ const c = S.cam; return !(x + w < c.x || y + h < c.y || x > c.x + W / c.z || y > c.y + H / c.z); }
const mwCache = new Map();
function mw(t){ const k = ctx.font + '|' + t; let w = mwCache.get(k); if (w == null) { if (mwCache.size > 30000) mwCache.clear(); mwCache.set(k, w = ctx.measureText(t).width); } return w; }
function fitText(t, maxW, min){
  let tw = mw(t); if (!maxW || tw <= maxW) return [t, tw];
  t = t.slice(0, Math.max(min, Math.ceil(t.length * maxW / tw)));
  while (t.length > min && mw(t + '…') > maxW) t = t.slice(0, -1);
  if (t.length <= min) return null; t += '…'; return [t, mw(t)];
}
function haloText(text, x, y, font, color, maxW, useHalo){
  ctx.font = font; const ft = fitText(text, maxW, 3); if (!ft) return 0;
  if (useHalo) { ctx.save(); ctx.strokeStyle = CV.pal().bg; ctx.lineWidth = 3.5; ctx.lineJoin = 'round'; ctx.strokeText(ft[0], x, y); ctx.restore(); }
  ctx.fillStyle = color; ctx.fillText(ft[0], x, y); return ft[1];
}

const labels = [], stickies = [];
function drawNode(v){
  const c = S.cam, z = c.z; if (!vis(v.x, v.y, v.w, v.h)) return;
  const sx = (v.x - c.x) * z, sy = (v.y - c.y) * z, sw = v.w * z, sh = v.h * z, P = CV.pal();
  if (v.kind === 'd') {
    if (sw < 1.2 || sh < 1.2) return;
    for (const ch of v.children) drawNode(ch);
    if (v.depth > 0) {
      const hp = v.head * z;
      const minW = S.flow ? 58 : (v.depth >= 4 ? 54 : 36);
      const minH = S.flow ? 24 : (v.depth >= 4 ? 22 : 16);
      if (hp >= 11 && sw > 50) labels.push({ v, sx, sy, sw, sh, hp, header: true, pr: 1e12 + sw * sh });
      else if (sw >= minW && sh >= minH) labels.push({ v, sx, sy, sw, sh, hp, header: false, pr: (v.depth <= 3 ? 1e9 : 1e8) + sw * sh });
    }
    return;
  }
  drawFile(v, sx, sy, sw, sh, z, P);
}

function fileState(v){ // 0 normal, 1 dim
  if (S.flow) return S.flow.dOut.has(v.id) ? 0 : 1;
  if (S.chg) return S.chg.files.has(v.id) || (S.chg.ripple && S.chg.ripple.has(v.id)) ? 0 : 1;
  if (S.rel && S.sel != null) { if (S.rel.files.has(v.id) || CV.contains(S.sel, v.id) || CV.D.fileOf[S.sel] === v.id) return 0; return 1; }
  return 0;
}

const DEP_STEPS = [0, 1.0, 0.48, 0.28, 0.18, 0.12, 0.08];
const FLOW_STEPS = [0, 1.0, 0.96, 0.80, 0.64, 0.50, 0.38];

// Dependency / entry-flow lighting. Returns { fill, tone, split } or null when the file is not lit.
function litColors(v, P, far){
  const RR = S.flow || S.rel; if (!RR || !RR.dOut) return null;
  const o = RR.dOut.get(v.id), i = RR.dIn.get(v.id); if (!o && !i) return null;
  if (S.flow) { const pig = CV.districtRgb(v.hue); return { fill: CV.mixRgb(P.bgRgb, pig, (FLOW_STEPS[o] || 0.3) * (0.24 + 0.76 * far)), tone: pig }; }
  const scale = 0.22 + 0.78 * far;
  const oc = o ? CV.mixRgb(P.bgRgb, P.outRgb, (DEP_STEPS[o] || 0.09) * scale) : null;
  const ic = i ? CV.mixRgb(P.bgRgb, P.inRgb, (DEP_STEPS[i] || 0.09) * scale) : null;
  if (o && i) return { fill: oc, split: ic, tone: P.outRgb };
  return { fill: oc || ic, tone: o ? P.outRgb : P.inRgb };
}

const comQ = [];
function drawBars(v, z, lhpx, barCss, comCss, alpha){
  const { LH, COL, PADX, HEAD } = CV, c = S.cam, sh = CV.D.shapes, so = (v.o.so || 0) * 2, R = v.R, n = v.lines;
  const c0 = Math.max(0, Math.floor((c.x - v.x - PADX) / COL)), c1 = Math.min(v.k - 1, Math.floor((c.x + W / z - v.x - PADX) / COL));
  const r0 = Math.max(0, Math.floor((c.y - v.y - HEAD) / LH)), r1 = Math.min(R - 1, Math.ceil((c.y + H / z - v.y - HEAD) / LH));
  const chw = 7.5 * z, bh = Math.max(1, lhpx * 0.46), y0 = (v.y + HEAD - c.y) * z + (lhpx - bh) * 0.5;
  ctx.globalAlpha = alpha; ctx.fillStyle = barCss; comQ.length = 0;
  for (let col = c0; col <= c1; col++) { const x = (v.x + PADX + col * COL - c.x) * z;
    for (let r = r0; r <= r1; r++) { const i = col * R + r; if (i >= n) break; const b0 = sh[so + i * 2], len = sh[so + i * 2 + 1]; if (!len) continue;
      const ind = Math.min(86, b0 & 127), w = Math.max(1, Math.min(len, 88 - ind) * chw);
      if (b0 & 128) comQ.push(x + ind * chw, y0 + r * lhpx, w); else ctx.fillRect(x + ind * chw, y0 + r * lhpx, w, bh); } }
  ctx.fillStyle = comCss; for (let q = 0; q < comQ.length; q += 3) ctx.fillRect(comQ[q], comQ[q + 1], comQ[q + 2], bh);
  ctx.globalAlpha = 1;
}

let synKey = '', syn = null;
function synColors(P, tc){ // syntax colours ease in from plain ink, so text never snaps from mono to colour
  const key = CV.theme() + Math.round(tc * 24); if (key === synKey) return syn; synKey = key;
  const ink = P.ink.split(',').map(Number), m = h => CV.rgbCss(CV.mixRgb(ink, hexRgb(h), tc));
  return syn = { k: m(P.kw), s: m(P.str), n: m(P.num), t: m(P.type), f: m(P.fn) };
}
function drawText(v, lines, z, P, lhpx, alpha){
  const { LH, COL, PADX, HEAD, COLCH } = CV, c = S.cam, fpx = 12.5 * z, tc = ss(8, 10.5, lhpx), colored = tc > 0, sh = CV.D.shapes, so = (v.o.so || 0) * 2;
  ctx.font = fpx + 'px ' + MONO; ctx.textBaseline = 'alphabetic'; const chw = ctx.measureText('MMMMMMMMMM').width / 10;
  const c0 = Math.max(0, Math.floor((c.x - v.x - PADX) / COL)), c1 = Math.min(v.k - 1, Math.floor((c.x + W / z - v.x - PADX) / COL));
  const r0 = Math.max(0, Math.floor((c.y - v.y - HEAD) / LH)), r1 = Math.min(v.R - 1, Math.ceil((c.y + H / z - v.y - HEAD) / LH));
  const ink = 'rgba(' + P.ink + ',' + lerp(0.78, 0.92, tc) + ')', cm = 'rgba(' + P.comment + ',0.95)', sc = colored ? synColors(P, tc) : null;
  ctx.globalAlpha = alpha;
  for (let col = c0; col <= c1; col++) { const x = (v.x + PADX + col * COL - c.x) * z;
    for (let r = r0; r <= r1; r++) { const i = col * v.R + r; if (i >= lines.length) break; let line = lines[i]; if (!line) continue; const isC = !!(sh[so + i * 2] & 128);
      if (line.indexOf('\t') >= 0) line = line.replace(/\t/g, '    '); if (line.length > COLCH) line = line.slice(0, COLCH - 1) + '…';
      const y = (v.y + HEAD + r * LH - c.y) * z + fpx * 0.95;
      if (!colored) { ctx.fillStyle = isC ? cm : ink; ctx.fillText(line, x, y); continue; }
      let cx = 0; for (const t of toks(v.id, i, line, v.o.lang, isC)) { const k = t[1]; if (k !== '' || t[0].trim()) { ctx.fillStyle = k === 'c' ? cm : sc[k] || ink; ctx.fillText(t[0], x + cx * chw, y); } cx += t[0].length; }
    } }
  ctx.globalAlpha = 1;
}

function isContainer(s){ if (s._ct == null) { const ch = CV.D.ch[s.id]; s._ct = !!(ch && ch.some(c => CV.D.N[c].k === 's')); } return s._ct; }

function drawFile(v, sx, sy, sw, sh, z, P){
  const D = CV.D, N = D.N, { LH, COL, PADX, HEAD } = CV, c = S.cam, st = fileState(v), lhpx = LH * z, far = farOf(lhpx), dark = CV.theme() === 'dark';
  const rw = Math.max(1, sw - (sw > 4 ? 0.7 : 0)), rh = Math.max(1, sh - (sh > 4 ? 0.7 : 0));

  // 1. ground: full pigment when far, receding to a paper tint of the same pigment when near
  const isDepFocus = !S.chg && !S.flow && S.rel && S.sel != null && (CV.contains(S.sel, v.id) || D.fileOf[S.sel] === v.id);
  const lit = (!S.chg || S.flow) && (S.flow || (S.rel && S.sel != null)) && !isDepFocus ? litColors(v, P, far) : null;
  let fill, tone;
  if (lit) { fill = lit.fill; tone = lit.tone; }
  else if (st === 1) { fill = P.mutedRgb; tone = CV.mixRgb(P.mutedRgb, dark ? INK_L : INK_D, 0.3); }
  else { tone = pigment(v); fill = CV.mixRgb(CV.mixRgb(P.bgRgb, tone, paperK(v, lhpx)), tone, S.chg && !S.flow ? far * 0.22 : far); }
  const fillCss = CV.rgbCss(fill);
  ctx.fillStyle = fillCss; ctx.fillRect(sx, sy, lit ? Math.max(2, rw) : rw, lit ? Math.max(2, rh) : rh);
  if (lit && lit.split) { // used both ways: upper-left = used by, lower-right = uses
    ctx.fillStyle = CV.rgbCss(lit.split); ctx.beginPath(); ctx.moveTo(sx, sy); ctx.lineTo(sx + Math.max(2, rw), sy); ctx.lineTo(sx, sy + Math.max(2, rh)); ctx.closePath(); ctx.fill();
  }
  if (sw < 4 || sh < 4) return;
  const near = 1 - far, quiet = st === 1;

  // 2. symbol blocks: containers (impl / class / mod) as a pale field, their members and free functions one step deeper
  const colPx = COL * z, symLabels = lhpx < 8.5 && colPx >= 54 && !quiet;
  if (near > 0.02 && sw >= 16 && v.o.syms.length) {
    const recede = lerp(1, 0.5, ss(6, 10, lhpx)) * near * (quiet ? 0.5 : 1), kC = (dark ? 0.11 : 0.12) * recede, kL = (dark ? 0.2 : 0.22) * recede;
    const gap = Math.min(2, lhpx * 0.3), vx0 = c.x - 40 / z, vx1 = c.x + (W + 40) / z, vy0 = c.y - 40 / z, vy1 = c.y + (H + 40) / z;
    for (const sid of v.o.syms) { const s = N[sid]; if (s.depth > 1) continue; const hpx = (s.b - s.a + 1) * lhpx; if (hpx < 2.5) continue;
      const cont = isContainer(s), inset = s.depth ? 4 : 0, blk = CV.mixRgb(fill, tone, cont ? kC : (s.depth ? kL : kL * 0.85)), segs = CV.segments(v, s.a, s.b);
      ctx.fillStyle = CV.rgbCss(blk); let first = null;
      for (const g of segs) { if (g.x > vx1 || g.x + g.w < vx0 || g.y > vy1 || g.y + g.h < vy0) continue; if (!first && g === segs[0]) first = g;
        ctx.fillRect((g.x - 9 + inset - c.x) * z, (g.y - c.y) * z + gap * 0.5, (g.w + 16 - inset * 2) * z, Math.max(1, g.h * z - gap)); }
      if (S.lens === 'cx' && s.cx > 8 && !quiet) { ctx.fillStyle = 'rgba(255,60,140,' + Math.min(0.5, s.cx / 120) + ')'; for (const g of segs) ctx.fillRect((g.x - c.x) * z, (g.y - c.y) * z, g.w * z, g.h * z); }
      if (first && symLabels && hpx >= 12 && (s.depth === 0 || (s.a - N[s.p].a) * lhpx >= 13)) {
        const a = near * ss(12, 16, hpx) * (1 - ss(7.2, 8.1, lhpx)) * ss(54, 70, colPx); if (a > 0.03) {
          const strong = cont || /struct|enum|trait|class|interface|type/.test(s.sk);
          labels.push({ text: s.n, x: (first.x - 9 + inset - c.x) * z + 4, y: (first.y - c.y) * z + gap * 0.5 + 10, font: (strong ? '600 ' : '400 ') + '10px ' + MONO, fpx: 10,
            color: CV.rgbCss(textOn(blk, strong ? 0.86 : 0.74)), maxW: (first.w + 16 - inset * 2) * z - 8, ko: CV.rgbCss(blk), kr: [(first.x - 9 + inset - c.x) * z, (first.y - c.y) * z + gap * 0.5, (first.w + 16 - inset * 2) * z, Math.min(14, hpx - gap)], alpha: a, min: 2, pr: 1e3 + hpx * (s.depth ? 0.5 : 1) + (strong ? 40 : 0) });
        } }
    }
  }

  // 3. the source itself: density silhouette -> line silhouettes -> text
  if (sw >= 5 && sh >= 5) {
    const tA = 1 - ss(1.15, 1.7, lhpx), lines = lhpx >= 5 ? CV.lines(v.id) : null, textOk = lines && !(anim && lhpx < 7), xA = textOk ? ss(5, 6.5, lhpx) : 0, bA = (1 - tA) * (1 - xA);
    if (tA > 0.01) {
      const f = lhpx <= 0.2 ? 8 : lhpx <= 0.4 ? 4 : lhpx <= 0.8 ? 2 : 1, t = thumb(v, f);
      if (t) { let a = tA * (dark ? 0.3 : 0.17) * lerp(0.8, 1, ss(0.1, 0.35, lhpx)) * (quiet ? 0.45 : 1) * ss(5, 12, Math.min(sw, sh));
        if (lit && lum(fill) < 0.42) a *= 1.25;
        const age = (performance.now() - t.born) / 220; if (age < 1) { a *= age; fading = true; }
        ctx.globalAlpha = a; ctx.imageSmoothingEnabled = true; ctx.imageSmoothingQuality = 'medium';
        ctx.drawImage(t.c, sx + PADX * z, sy + HEAD * z, v.k * COL * z, v.R * LH * z); ctx.globalAlpha = 1; }
    }
    if (bA > 0.01) {
      // on pigment: a deeper tone of the pigment. on paper: the pigment itself. comments: halfway back to the ground.
      const onPig = CV.mixRgb(fill, INK_D, dark ? 0.3 : 0.2), onPaper = quiet ? tone : dark ? CV.mixRgb(fill, CV.mixRgb(tone, INK_L, 0.08), 0.56) : CV.mixRgb(fill, CV.mixRgb(tone, INK_D, 0.14), 0.72);
      const bar = CV.mixRgb(onPaper, onPig, far), com = CV.mixRgb(fill, far > 0.5 ? CV.mixRgb(fill, INK_L, 0.3) : bar, far > 0.5 ? 1 : 0.4);
      drawBars(v, z, lhpx, CV.rgbCss(bar), CV.rgbCss(CV.mixRgb(com, CV.mixRgb(fill, bar, 0.4), near)), bA * (quiet ? 0.6 : 1));
    }
    if (xA > 0) drawText(v, lines, z, P, lhpx, xA * (quiet ? 0.3 : 1));
  }

  // 4. change overlay
  if (S.chg) { const cf = S.chg.files.get(v.id); if (cf) drawChange(v, cf, z, P, lhpx, sx, sy, sw, sh); else if (S.chg.ripple && S.chg.ripple.has(v.id) && sw > 5) { ctx.strokeStyle = P.ripple; ctx.setLineDash([3, 3]); ctx.lineWidth = 1; ctx.strokeRect(sx + 0.5, sy + 0.5, sw - 1, sh - 1); ctx.setLineDash([]); } }

  // 5. file name: on the tile when far, settling into the header strip as the file opens
  const hp = HEAD * z;
  if (sw >= 40 && sh >= 15 && lhpx >= 0.15) {
    const a = ss(42, 52, sw) * ss(15, 20, sh) * ss(0.15, 0.24, lhpx);
    if (a > 0.03) {
      const fpx = Math.max(10, Math.min(13, hp * 0.6)), padx = Math.max(4, PADX * z * 0.62), ty = sy + Math.max(fpx + 1.5, hp * 0.7);
      const col = quiet ? CV.mixRgb(fill, dark ? INK_L : INK_D, 0.42) : textOn(fill, lerp(0.92, 0.88, far));
      const lx = Math.max(sx + padx, Math.min(6, sx + sw - 80));
      labels.push({ text: v.name, x: lx, y: ty, font: (hp >= 14 ? '600 ' : '500 ') + fpx.toFixed(1) + 'px ' + SANS, fpx, color: CV.rgbCss(col), maxW: sx + sw - lx - 5, ko: hp < fpx + 4 ? fillCss : null, alpha: a, min: Math.min(v.name.length - 1, 7),
        meta: hp >= 13 ? CV.fmt(v.lines) + ' lines' + (v.o.test ? ' · test' : '') + (v.o.gen ? ' · generated' : '') : null, metaColor: CV.rgbCss(CV.mixRgb(fill, col, 0.55)), pr: 1e6 + sw * sh * 1e-3 });
    }
  }

  // 6. sticky column headers once the top of the file has scrolled away: file name, then where you are in it
  if (sy + hp < 0 && sy + sh > 44 && lhpx >= 3 && !quiet) {
    const symA = ss(7.4, 8.4, lhpx), topLineY = c.y + 21 / z - v.y - HEAD, row = Math.floor(topLineY / LH);
    const c0 = Math.max(0, Math.floor((c.x - v.x - PADX + COL * 0.45) / COL)), c1 = Math.min(v.k - 1, Math.floor((c.x + W / z - v.x - PADX) / COL));
    for (let col = c0; col <= c1; col++) {
      const parts = []; if (col === c0) parts.push([v.name, '600 11px ' + SANS, P.text, 1]);
      if (symA > 0 && row >= 0 && row < v.R) { const line = col * v.R + row + 1; if (line <= v.lines) { let s = CV.symAtLine(v.id, line); while (s >= 0 && N[s].depth > 1) s = N[s].p;
        if (s >= 0 && N[s].a < line) { if (N[s].depth === 1) parts.push([N[N[s].p].n, '400 10.5px ' + MONO, P.dim, symA]); parts.push([N[s].n, '500 10.5px ' + MONO, P.text, symA]); } } }
      else if (col === c0 && symA === 0) parts.push([CV.fmt(v.lines) + ' lines', '400 10.5px ' + SANS, P.dim, 1, 1]);
      if (parts.length) stickies.push({ x: (v.x + PADX + col * COL - 9 - c.x) * z, w: (COL - 6) * z, parts, bg: fill, a: col === c0 ? 1 : symA });
    }
  }
}

function drawChange(v, cf, z, P, lhpx, sx, sy, sw, sh){
  const c = S.cam;
  if (sw < 7 || lhpx < 0.35) { const frac = Math.min(1, (cf.add + cf.del) / Math.max(1, v.lines)); ctx.fillStyle = cf.done ? P.seen : P.add; ctx.globalAlpha = 0.3 + 0.6 * Math.sqrt(frac); ctx.fillRect(sx, sy, Math.max(2.5, sw), Math.max(2.5, sh)); ctx.globalAlpha = 1; if (sw >= 7) { ctx.strokeStyle = cf.done ? P.seen : P.add; ctx.lineWidth = 1; ctx.strokeRect(sx + 0.5, sy + 0.5, sw - 1, sh - 1); } return; }
  const rail = Math.max(2, 3 * Math.min(1, z * 4));
  for (const rg of cf.ranges) { const col = rg.done ? P.seen : P.add; for (const g of CV.segments(v, rg.a, rg.b)) { const x = (g.x - 9 - c.x) * z, y = (g.y - c.y) * z; ctx.fillStyle = col; ctx.globalAlpha = lhpx >= 5 ? 0.15 : 0.34; ctx.fillRect(x, y, (g.w + 16) * z, Math.max(1.5, g.h * z)); ctx.globalAlpha = 1; ctx.fillRect(x - rail, y, rail, Math.max(1.5, g.h * z)); } }
  for (const d of cf.dels) { if (d.line > v.lines + 1) continue; const p = CV.linePos(v, Math.min(v.lines, d.line)); const x = (p.x - 9 - c.x) * z, y = (p.y - c.y) * z; ctx.fillStyle = d.done ? P.seen : P.del; ctx.fillRect(x - rail, y - 1, Math.max(6, 14 * z) + rail, Math.max(2, Math.min(3, lhpx * 0.3))); }
  ctx.strokeStyle = cf.done ? P.seen : P.add; ctx.lineWidth = 1; ctx.strokeRect(sx + 0.5, sy + 0.5, sw - 1, sh - 1);
}

function boxPath(id){ const D = CV.D, o = D.N[id], c = S.cam, z = c.z; if (o.k === 's') { const v = D.V[D.fileOf[id]]; return CV.segments(v, o.a, o.b).map(g => [(g.x - 9 - c.x) * z, (g.y - c.y) * z, (g.w + 16) * z, g.h * z]); } const v = D.V[id]; return v ? [[(v.x - c.x) * z, (v.y - c.y) * z, v.w * z, v.h * z]] : []; }
function center(id){ const b = CV.boxOf(id), c = S.cam; if (!b) return null; const f = b.first || b; return [(f.x + f.w / 2 - c.x) * c.z, (f.y + Math.min(f.h, 60 / c.z) / 2 - c.y) * c.z]; }

function draw(){
  const P = CV.pal(), D = CV.D;
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.globalAlpha = 1;
  ctx.fillStyle = P.bg;
  ctx.fillRect(0, 0, W, H);
  if (!D || !D.root) return;
  if (!P.mutedRgb) P.mutedRgb = hexRgb(P.mutedTile);

  frameNo++; buildDeadline = performance.now() + 7; buildPending = false; fading = false;
  farNow = farOf(CV.LH * S.cam.z);
  labels.length = 0; stickies.length = 0;
  drawNode(D.root);
  if (buildPending || fading) dirty = true;
  const z = S.cam.z, lhpx = CV.LH * z;

  // symbol-level relation tints
  if (S.rel && S.rel.symLevel && !S.chg) {
    for (const [m, col] of [[S.rel.out, P.out], [S.rel.in, P.in]]) {
      for (const [sid] of m) {
        ctx.fillStyle = col;
        for (const r of boxPath(sid)) if (r[2] > 3) { ctx.globalAlpha = 0.2; ctx.fillRect(r[0], r[1], r[2], Math.max(2, r[3])); ctx.globalAlpha = 0.9; ctx.fillRect(r[0], r[1], Math.max(1.5, Math.min(3, 3 * z)), Math.max(2, r[3])); }
        ctx.globalAlpha = 1;
      }
    }
  }

  // Labels: districts, then files, then symbols. One collision pass, one type scale:
  // Schibsted Grotesk 700/600 for districts, 600/500 for files, Spline Sans Mono 10px for symbols.
  labels.sort((p, q) => q.pr - p.pr);
  const placed = [];
  for (const s of stickies) if (s.a > 0.5) placed.push([s.x, 0, s.w, 23]);
  const free = (x, y, w, h) => {
    if (y + h < 0 || y > H || x > W || x + w < 0) return false;
    for (const r of placed) if (x < r[0] + r[2] && x + w > r[0] && y < r[1] + r[3] && y + h > r[1]) return false;
    placed.push([x, y, w, h]);
    return true;
  };

  for (const l of labels) {
    if (l.text != null) {
      if (l.maxW < 16) continue;
      ctx.font = l.font; const ft = fitText(l.text, l.maxW, l.min); if (!ft) continue;
      if (!free(l.x - 2, l.y - l.fpx, ft[1] + 4, l.fpx + 3)) continue;
      ctx.globalAlpha = l.alpha;
      if (l.ko) { ctx.fillStyle = l.ko; if (l.kr) ctx.fillRect(l.kr[0], l.kr[1], l.kr[2], l.kr[3]); else ctx.fillRect(l.x - 3, l.y - l.fpx + 0.5, ft[1] + 7, l.fpx + 3); }
      ctx.fillStyle = l.color; ctx.fillText(ft[0], l.x, l.y);
      if (l.meta) { ctx.font = '400 ' + (l.fpx * 0.84).toFixed(1) + 'px ' + SANS; if (ft[1] + 12 + mw(l.meta) < l.maxW) { ctx.fillStyle = l.metaColor; ctx.fillText(l.meta, l.x + ft[1] + 10, l.y); } }
      ctx.globalAlpha = 1;
      continue;
    }
    const v = l.v;
    const isDimDir = (S.rel && S.sel != null && !S.chg && !CV.contains(S.sel, v.id) && !CV.contains(v.id, S.sel) && !v.fl.some(f => S.rel.files.has(f))) ||
                     (S.flow && !v.fl.some(f => S.flow.dOut.has(f)));
    const labelColor = isDimDir ? P.dimLabel : P.text;
    const tx = l.sx + Math.max(1, v.pad * z);

    if (l.header) {
      if (v.name === 'src' && v.parent && v.parent.depth > 0 && v.parent.w * z < 2.2 * l.sw) continue;
      const fpx = Math.max(10, Math.min(19, l.hp * 0.48));
      const font = (fpx >= 13 ? '700 ' : '600 ') + fpx.toFixed(1) + 'px ' + SANS;
      ctx.font = font;
      const ty = l.sy + l.hp - Math.max(3, l.hp * 0.16);
      ctx.save();
      ctx.beginPath(); ctx.rect(l.sx, l.sy - 2, l.sw - 2, l.hp + 4); ctx.clip();
      ctx.fillStyle = labelColor;
      ctx.fillText(v.name, tx, ty);
      const w0 = ctx.measureText(v.name).width;
      placed.push([tx - 2, ty - fpx * 0.9, w0 + 8, fpx * 1.05]);
      if (fpx >= 13 && !S.flow) {
        ctx.font = '400 ' + Math.max(10, fpx * 0.64).toFixed(1) + 'px ' + MONO;
        ctx.fillStyle = isDimDir ? P.faint : P.dim;
        ctx.fillText(CV.fmt(v.lines) + ' · ' + v.files + (v.files === 1 ? ' file' : ' files'), tx + w0 + 10, ty);
      }
      ctx.restore();
    } else {
      if (v.name === 'src' && v.parent && v.parent.depth > 0 && (v.parent.w * z < 1.9 * l.sw || v.parent.id === S.sel)) continue;
      if (farNow > 0.7 && v.depth >= 2 && v.name.length <= 3 && !/^(abi|cli|mcp|acp|obs|src|app|api|web|cmd)$/i.test(v.name)) continue;
      const big = l.sw * l.sh > 8500;
      const fpx = big ? 11 : 10;
      const font = (big ? '600 ' : '500 ') + fpx + 'px ' + SANS;
      const nm = v.name;
      const isSelDir = S.sel != null && v.id === S.sel;
      const useFont = isSelDir ? ('700 ' + (fpx + 0.5) + 'px ' + SANS) : font;
      ctx.font = useFont;
      const rawW = ctx.measureText(nm).width;
      const maxW = isSelDir ? 240 : Math.max(l.sw + 28, 72);
      const tw = Math.min(maxW, rawW) + 6;
      const ty = isSelDir ? (l.sy - 7) : (l.sy + Math.max(fpx - 2, l.hp - 3.5));
      if (tw > 18 && free(tx - 1, ty - fpx, tw, fpx + 2)) {
        haloText(nm, tx, ty, useFont, isSelDir ? P.text : labelColor, maxW, !isSelDir && l.hp < fpx + 2);
      }
    }
  }

  // sticky headers: a strip of the file's own paper with a hairline, no chips
  for (const s of stickies) {
    const x0 = Math.max(s.x, -1), x1 = Math.min(s.x + s.w, W + 1); if (x1 - x0 < 30) continue;
    ctx.globalAlpha = s.a; ctx.fillStyle = CV.rgbCss(s.bg); ctx.fillRect(x0, 0, x1 - x0, 21);
    ctx.fillStyle = 'rgba(' + P.ink + ',0.16)'; ctx.fillRect(x0, 21, x1 - x0, 1);
    let x = Math.max(s.x + 9 * z, 8), room = x1 - x - 8;
    for (let i = 0; i < s.parts.length && room > 24; i++) { const p = s.parts[i];
      ctx.globalAlpha = s.a * p[3];
      if (i > 0 && p[4]) { x += 9; room -= 9; } else if (i > 0) { ctx.font = '400 10.5px ' + SANS; ctx.fillStyle = P.faint; ctx.fillText('›', x + 6, 14.5); x += 17; room -= 17; }
      ctx.font = p[1]; const ft = fitText(p[0], room, 3); if (!ft) break; ctx.fillStyle = p[2]; ctx.fillText(ft[0], x, 14.5); x += ft[1]; room -= ft[1]; }
    ctx.globalAlpha = 1;
  }

  // Entry-point start beacon
  if (S.flow && S.entry && S.entry.root != null) {
    const fid = D.fileOf[S.entry.root];
    const p = fid >= 0 ? center(fid) : null;
    if (p) {
      ctx.save();
      ctx.strokeStyle = P.bg; ctx.lineWidth = 4;
      ctx.beginPath(); ctx.arc(p[0], p[1], 6, 0, Math.PI * 2); ctx.stroke();
      ctx.strokeStyle = P.text; ctx.lineWidth = 1.8;
      ctx.beginPath(); ctx.arc(p[0], p[1], 6, 0, Math.PI * 2); ctx.stroke();
      ctx.fillStyle = P.sel;
      ctx.beginPath(); ctx.arc(p[0], p[1], 2.6, 0, Math.PI * 2); ctx.fill();
      ctx.restore();
    }
  }

  // hover: a hairline. selection: a fine ink frame standing just off the tile; a symbol gets an ink rule in the margin and a breath of tone.
  const px = q => Math.round(q) + 0.5;
  if (S.hover != null && S.hover !== S.sel) {
    const sym = D.N[S.hover].k === 's';
    ctx.strokeStyle = 'rgba(' + P.ink + ',' + (sym ? 0.3 : 0.5) + ')'; ctx.lineWidth = 1;
    for (const r of boxPath(S.hover)) ctx.strokeRect(px(r[0]), px(r[1]), Math.round(r[2]) - 1, Math.round(r[3]) - 1);
  }
  if (S.sel != null) {
    const rs = boxPath(S.sel), o = D.N[S.sel];
    ctx.save();
    if (o.k === 's') {
      const rail = Math.max(2, Math.min(3, 4 * z));
      for (const r of rs) {
        ctx.fillStyle = 'rgba(' + P.ink + ',' + lerp(0.1, 0.05, ss(5, 9, lhpx)) + ')'; ctx.fillRect(r[0], r[1], r[2], Math.max(2, r[3]));
        ctx.fillStyle = P.bg; ctx.fillRect(r[0] - rail - 1.5, r[1] - 1, rail + 1.5, Math.max(2, r[3]) + 2);
        ctx.fillStyle = P.selFrame; ctx.fillRect(r[0] - rail - 0.5, r[1], rail, Math.max(2, r[3]));
      }
    } else {
      const selV = o.k === 'd' ? D.V[S.sel] : null;
      const topInset = selV ? Math.max(0, (selV.head + selV.pad * 0.4) * z - 5) : 0;
      for (const r of rs) {
        const rx = px(r[0] - 4), ry = px(r[1] + topInset - 4), rw = Math.round(r[2] + 8), rh = Math.round(r[3] - topInset + 8);
        ctx.strokeStyle = P.bg; ctx.lineWidth = 4; ctx.strokeRect(rx, ry, rw, rh);
        ctx.strokeStyle = P.selFrame; ctx.lineWidth = 1.25; ctx.strokeRect(rx, ry, rw, rh);
      }
    }
    const r = rs[0];
    if (r && Math.max(r[2], r[3]) < 14) {
      ctx.strokeStyle = P.bg; ctx.lineWidth = 4; ctx.beginPath(); ctx.arc(r[0] + r[2] / 2, r[1] + r[3] / 2, 10, 0, Math.PI * 2); ctx.stroke();
      ctx.strokeStyle = P.selFrame; ctx.lineWidth = 1.25; ctx.beginPath(); ctx.arc(r[0] + r[2] / 2, r[1] + r[3] / 2, 10, 0, Math.PI * 2); ctx.stroke();
    }
    ctx.restore();
  }

  // pings (jump matches)
  if (S.pings) for (const p of S.pings) {
    const b = center(p.id); if (!b) continue;
    ctx.strokeStyle = p.hot ? P.sel : P.in; ctx.fillStyle = p.hot ? P.sel : P.in;
    ctx.lineWidth = p.hot ? 2 : 1.25;
    if (p.hot) { ctx.save(); ctx.strokeStyle = P.bg; ctx.lineWidth = 5; ctx.beginPath(); ctx.arc(b[0], b[1], 11, 0, Math.PI * 2); ctx.stroke(); ctx.restore(); }
    ctx.beginPath(); ctx.arc(b[0], b[1], p.hot ? 11 : 5, 0, Math.PI * 2); ctx.stroke();
    ctx.beginPath(); ctx.arc(b[0], b[1], 2, 0, Math.PI * 2); ctx.fill();
  }

  locator(P);
}

function locator(P){
  const D = CV.D, r = D.root, c = S.cam; const vw = W / c.z, vh = H / c.z;
  const rb = CV.rootBox();
  if (vw >= rb.w * 0.96 && vh >= rb.h * 0.96) return;
  const mw = Math.min(160, W * 0.28), k = mw / r.w, mh = r.h * k, x0 = W - mw - 18, y0 = 14;
  ctx.fillStyle = P.bg; ctx.fillRect(x0 - 6, y0 - 6, mw + 12, mh + 12);
  (function w(v){
    if (v.kind === 'd') { for (const ch of v.children) w(ch); }
    else { ctx.fillStyle = fileFill(v, 1); ctx.fillRect(x0 + v.x * k, y0 + v.y * k, Math.max(1, v.w * k), Math.max(1, v.h * k)); }
  })(r);
  if (S.chg) for (const [fid] of S.chg.files) { const v = D.V[fid]; ctx.fillStyle = P.add; ctx.fillRect(x0 + (v.x + v.w / 2) * k - 1, y0 + (v.y + v.h / 2) * k - 1, 2.5, 2.5); }
  ctx.strokeStyle = P.sel; ctx.lineWidth = 1.5; const vx = Math.max(0, c.x), vy = Math.max(0, c.y);
  ctx.strokeRect(x0 + vx * k, y0 + vy * k, Math.max(4, Math.min(r.w - vx, vw - (vx - c.x)) * k), Math.max(4, Math.min(r.h - vy, vh - (vy - c.y)) * k));
  S.locator = { x0, y0, k, mw, mh };
}
if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => { dirty = true; });
function loop(now){
  if (anim) { let t = (now - anim.t0) / anim.dur; if (t >= 1) { S.cam = anim.end; anim = null; } else { t = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2; const p = anim.f(t); const z = W / p[2]; S.cam = { z, x: p[0] - W / 2 / z, y: p[1] - H / 2 / z }; } dirty = true; CV.onCam && CV.onCam(); }
  if (dirty) { dirty = false; draw(); }
  requestAnimationFrame(loop);
}

// ---------- hit testing ----------
CV.hit = function(px, py){
  const D = CV.D, c = S.cam, z = c.z, wx = c.x + px / z, wy = c.y + py / z; let v = D.root, best = null;
  if (wx < v.x || wy < v.y || wx > v.x + v.w || wy > v.y + v.h) return null;
  for (;;) { if (v.kind === 'f') { best = v; break; } let nxt = null; for (const ch of v.children) if (wx >= ch.x && wy >= ch.y && wx <= ch.x + ch.w && wy <= ch.y + ch.h) { nxt = ch; break; } if (!nxt || Math.max(nxt.w, nxt.h) * z < 7) { best = v; break; } best = v = nxt; }
  if (best.kind === 'f' && CV.LH * z >= 1.1 && wy > best.y + CV.HEAD) { const col = Math.floor((wx - best.x - CV.PADX) / CV.COL), row = Math.floor((wy - best.y - CV.HEAD) / CV.LH); if (col >= 0 && col < best.k && row >= 0 && row < best.R) { const line = col * best.R + row + 1; let s = CV.symAtLine(best.id, line); while (s >= 0 && (D.N[s].b - D.N[s].a + 1) * CV.LH * z < 5 && D.N[D.N[s].p].k === 's') s = D.N[s].p; if (s >= 0) return { id: s, line }; return { id: best.id, line }; } }
  return { id: best.id };
};
CV.viewCenterId = function(){ const h = CV.hit(W / 2, H / 2); return h ? h.id : 0; };

CV.initMap = function(canvas){
  cv = canvas; ctx = cv.getContext('2d'); CV.resize(); new ResizeObserver(() => { const old = { w: W, h: H }; CV.resize(); CV.onResize && CV.onResize(old); }).observe(cv);
  let drag = null;
  cv.addEventListener('wheel', e => { e.preventDefault(); anim = null; const c = S.cam; const r = cv.getBoundingClientRect(), px = e.clientX - r.left, py = e.clientY - r.top;
    const pinch = e.ctrlKey || e.metaKey, mouseWheel = !pinch && e.deltaX === 0 && Math.abs(e.deltaY) >= 40 && Number.isInteger(e.deltaY);
    if (pinch || mouseWheel) { const k = Math.exp(-e.deltaY * (pinch ? 0.012 : 0.0016)); const root = CV.D.root; const zmin = Math.min(W / root.w, H / root.h) * 0.5; const nz = Math.max(zmin, Math.min(1.8, c.z * k)); const wx = c.x + px / c.z, wy = c.y + py / c.z; S.cam = { z: nz, x: wx - px / nz, y: wy - py / nz }; }
    else S.cam = { z: c.z, x: c.x + e.deltaX / c.z, y: c.y + e.deltaY / c.z };
    dirty = true; CV.onCam && CV.onCam(); }, { passive: false });
  cv.addEventListener('pointerdown', e => { const r = cv.getBoundingClientRect(); const px = e.clientX - r.left, py = e.clientY - r.top; const L = S.locator, c = S.cam;
    if (L && px >= L.x0 && px <= L.x0 + L.mw && py >= L.y0 && py <= L.y0 + L.mh && !(W / c.z >= CV.D.root.w)) { const wx = (px - L.x0) / L.k, wy = (py - L.y0) / L.k; CV.flyTo({ z: c.z, x: wx - W / 2 / c.z, y: wy - H / 2 / c.z }); return; }
    drag = { x: e.clientX, y: e.clientY, cx: c.x, cy: c.y, moved: false }; cv.setPointerCapture(e.pointerId); });
  cv.addEventListener('pointermove', e => { const r = cv.getBoundingClientRect(); if (drag) { const dx = e.clientX - drag.x, dy = e.clientY - drag.y; if (Math.abs(dx) + Math.abs(dy) > 4) drag.moved = true; if (drag.moved) { anim = null; S.cam = { z: S.cam.z, x: drag.cx - dx / S.cam.z, y: drag.cy - dy / S.cam.z }; dirty = true; CV.onCam && CV.onCam(); } return; }
    const h = CV.hit(e.clientX - r.left, e.clientY - r.top); const id = h ? h.id : null; if (id !== S.hover) { S.hover = id; dirty = true; } CV.onHover && CV.onHover(h, e.clientX, e.clientY); });
  cv.addEventListener('pointerup', e => { const d = drag; drag = null; if (!d || d.moved) return; const r = cv.getBoundingClientRect(); const h = CV.hit(e.clientX - r.left, e.clientY - r.top); CV.onPick && CV.onPick(h, e); });
  cv.addEventListener('dblclick', e => { const r = cv.getBoundingClientRect(); const h = CV.hit(e.clientX - r.left, e.clientY - r.top); if (h) CV.frame(h.id); });
  cv.addEventListener('pointerleave', () => { S.hover = null; dirty = true; CV.onHover && CV.onHover(null); });
  requestAnimationFrame(loop);
};
})();
