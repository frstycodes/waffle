// The window's composer works: what you type is sent, and somebody answers. Nothing leaves the page.
const ANSWERS = [["Tam", "agreed. also bring crisps"], ["Sol", "is there shade though"], ["Jun", "there is one (1) tree"], ["Tam", "the dog says yes"], ["Sol", "ok I’m in"], ["Jun", "saturday it is"]];
export function talk(feed, input) {
  const last = () => [...feed.querySelectorAll(".msg")].at(-1), faces = {}; let n = 0, who = "";
  for (const m of feed.querySelectorAll(".msg")) { const w = m.querySelector(".who")?.textContent, f = m.querySelector(".av"); if (w && f) faces[w] ??= f.cloneNode(); }
  const you = feed.closest(".app").querySelector(".me .av");
  const add = (name, text, face) => {
    const m = document.createElement("div"); m.className = `msg${who === name ? " more" : ""}`; who = name; if (face) { const f = face.cloneNode(); f.className = "av"; f.width = f.height = 40; m.append(f); } else m.append(Object.assign(document.createElement("span"), { className: "av" }));
    const d = document.createElement("div"), t = new Date(); d.innerHTML = `<span class="who"></span><time>${String(t.getHours()).padStart(2, 0)}:${String(t.getMinutes()).padStart(2, 0)}</time><p></p>`; d.querySelector(".who").textContent = name; d.querySelector("p").textContent = text; if (m.classList.contains("more")) d.querySelector(".who").remove(), d.querySelector("time").remove(); m.append(d); last().after(m);
    feed.scrollTo({ top: 1e6, behavior: "smooth" }); m.animate?.([{ opacity: 0, transform: "translateY(14px)" }, { opacity: 1, transform: "none" }], { duration: 220, easing: "cubic-bezier(.23, 1, .32, 1)" });
  };
  input.removeAttribute("tabindex"); input.maxLength = 200;
  input.form.addEventListener("submit", e => { e.preventDefault(); if (!input.value.trim()) return; add("You", input.value.trim(), you); input.value = ""; const [name, text] = ANSWERS[n++ % ANSWERS.length]; setTimeout(() => add(name, text, faces[name] ?? Object.assign(new Image(), { src: `pics/${name.toLowerCase()}.svg`, alt: "" })), 1100); });
}
