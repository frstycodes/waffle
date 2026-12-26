// Headlines whose letters can be knocked. Each is a small spring, so anything that touches one makes it hop.
export function letters(heads, wake) {
  const all = [];
  for (const h of heads) {
    h.setAttribute("aria-label", h.textContent.replace(/\s+/g, " ").trim()); const walk = document.createTreeWalker(h, NodeFilter.SHOW_TEXT), nodes = []; while (walk.nextNode()) nodes.push(walk.currentNode);
    for (const n of nodes) {
      const f = document.createDocumentFragment(); for (const w of n.textContent.split(/(\s+)/)) { if (!w) continue; if (!w.trim()) { f.append(" "); continue; } const word = document.createElement("span"); word.className = "word"; word.ariaHidden = "true"; for (const c of w) { const e = document.createElement("span"); e.className = "letter"; e.textContent = c; word.append(e); all.push({ e, h, y: 0, vy: 0, r: 0, vr: 0, x0: 0, x1: 0, y0: 0, y1: 0 }); } f.append(word); }
      n.replaceWith(f);
    }
  }
  const knock = (l, vx, vy) => { l.vy += Math.max(-520, Math.min(520, vy)); l.vr += Math.max(-420, Math.min(420, vx)); wake(); };
  return {
    measure() { for (const l of all) { let e = l.e, x = 0, y = 0; for (; e; e = e.offsetParent) { x += e.offsetLeft; y += e.offsetTop; } const w = l.e.offsetWidth, h = l.e.offsetHeight; Object.assign(l, { x0: x, x1: x + w, y0: y + h * .16, y1: y + h * .92 }); } },
    /// Something at (x, y) going (vx, vy). Knocks the letter it's on, once until it has left.
    touch(x, y, vx, vy, who, r = 0) { let hit = null; for (const l of all) if (x > l.x0 - r && x < l.x1 + r && y > l.y0 - r && y < l.y1 + r) { hit = l; break; } if (hit && who.on !== hit) knock(hit, vx * .32, (Math.abs(vy) > Math.abs(vx) ? Math.sign(vy) || -1 : -1) * Math.min(420, Math.hypot(vx, vy) * .3 + 90)); who.on = hit; },
    /// A hop that runs along a headline.
    hop(h) { all.filter(l => l.h === h).forEach((l, i) => setTimeout(() => knock(l, (i % 2 ? 1 : -1) * 60, -330), i * 34)); },
    tick(dt) { let busy = false; for (const l of all) { if (!l.y && !l.vy && !l.r && !l.vr) continue; const n = Math.ceil(dt / .009), d = dt / n; for (let i = 0; i < n; i++) { l.vy += (-l.y * 420 - l.vy * 15) * d; l.y += l.vy * d; l.vr += (-l.r * 380 - l.vr * 14) * d; l.r += l.vr * d; } if (Math.abs(l.y) < .1 && Math.abs(l.vy) < 3 && Math.abs(l.r) < .1 && Math.abs(l.vr) < 3) { l.y = l.vy = l.r = l.vr = 0; l.e.style.transform = ""; } else { l.e.style.transform = `translateY(${l.y.toFixed(2)}px) rotate(${l.r.toFixed(2)}deg)`; busy = true; } } return busy; },
  };
}
