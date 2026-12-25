# Checks tools/ui_lint.py's counting: python3 tools/test_ui_lint.py (cargo test runs it).
import os, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ui_lint

RULES = ui_lint.load_rules()


def counts(src):
    return {rule: len(hits) for rule, hits in ui_lint.scan("src/x.rs", src, RULES).items()}


def test():
    # Code counts; strings, raw strings and comments don't.
    assert counts('div().gap(px(8.)).child("px(8.)").child(r#"px(9.)"#) // px(4.)') == {"raw-px": 1}
    # A reasoned allow exempts its rule on its own line, or on the next line from a comment-only line.
    assert counts("w(px(3.)) // lint-allow(raw-px): measured from the image") == {}
    assert counts("// lint-allow(raw-px, raw-color): the scrubber's own art\nw(px(3.)).bg(rgb(0x123456))") == {}
    assert counts("w(px(3.))\n// lint-allow(raw-px): only the line after\nw(px(3.))\nw(px(3.))") == {"raw-px": 2}
    # An allow for another rule exempts nothing, and an allow with no reason is reported.
    assert counts("w(px(3.)) // lint-allow(raw-color): the wrong rule here") == {"raw-px": 1}
    assert counts("w(px(3.)) // lint-allow(raw-px)") == {ui_lint.NO_REASON: 1}
    # Notifies count only inside `impl Waffle`, however its body's braces, chars, lifetimes and strings fall.
    waffle = """
impl Other {
    fn a(&mut self, cx: &mut Context<Self>) { cx.notify(); }
}
impl Waffle {
    fn b<'a>(&mut self, s: &'a str, cx: &mut Context<Self>) {
        let (open, close, text) = ('{', '}', "}}}{");
        if s.is_empty() { cx.notify(); }
    }
    fn c(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}
impl Render for Waffle {
    fn render(&mut self, cx: &mut Context<Self>) { cx.notify(); }
}
fn free(cx: &mut App) { cx.notify(); }
"""
    assert counts(waffle) == {"global-notify": 3}, counts(waffle)
    # A string spanning lines keeps its braces out of the scope.
    assert counts('impl Waffle {\n  const T: &str = "{\n{";\n}\nfn f() { cx.notify(); }') == {}


    # A reason too thin to act on is reported too.
    assert counts("w(px(3.)) // lint-allow(raw-px): needed") == {ui_lint.WEAK_REASON: 1}


def elements():
    # A clickable, hovered, rounded div is a button, however its chain is split across lines and closures.
    button = """
fn f() -> Div {
    div()
        .id("x")
        .squircle(RADIUS_SM)
        .when(on, |d| d.hover(|s| s.bg(fill)))
        .child(div().child("label"))
        .on_click(go)
}
"""
    assert counts(button)["custom-button"] == 1
    # Children are their own elements: a plain child doesn't make its parent anything.
    assert "custom-button" not in counts("div().child(div().on_click(go)).hover(|s| s).squircle(R)")
    # A click target with no Tab stop is unreachable by keyboard; one that is a Tab stop isn't.
    assert counts('ui::row().id("r").on_click(go)')["unreachable-click"] == 1
    assert "unreachable-click" not in counts('div().id("r").tab_index(0).on_click(go)')
    assert "unreachable-click" not in counts('ui::Button::new("b").on_click(go)')
    # Rows and columns: a raw flex div, not ui::row().
    assert counts("div().flex().items_center().gap_2()") == {"raw-row": 1}
    assert counts("div().flex().flex_col().gap_2()") == {"raw-col": 1}
    assert counts("ui::row().gap_2().child(ui::col().gap_1())") == {}
    # Margins: spacing between siblings is the parent's gap. A method that only starts with m isn't one.
    assert counts("ui::row().child(x.mt_2()).child(y.mx_neg_1p5()).child(z.ml_auto())") == {"raw-margin": 3}
    assert counts("let id = self.my_id(); x.map(f).min_w_0()") == {}
    # An allow for a component rule names the ui:: item it considered; one that doesn't is reported.
    card = "\nlet card = div().bg(a).shadow(b);"
    assert counts("// lint-allow(custom-surface): ui::surface has no stage ring option yet" + card) == {}
    assert counts("// lint-allow(custom-surface): the stage needs its own ring colour" + card) == {ui_lint.NO_REFERENCE: 1}
    assert counts("// lint-allow(custom-surface): ui::not_a_thing lacks the stage ring" + card) == {ui_lint.NO_REFERENCE: 1}
    # A list that scrolls but builds every row is reported; one that says how big it can get is let off.
    rows = "\nlet list = div().id(\"l\").track_scroll(&handle).children(items.iter().map(row));"
    assert counts(rows) == {"unvirtualized-list": 1}
    assert counts("// lint-allow(unvirtualized-list): a server's roles, a few dozen at most" + rows) == {}
    # A raw scroll box is reported; ui::ScrollArea is the way to scroll.
    assert counts("\nlet box_ = div().id(\"b\").overflow_y_scroll().child(body);") == {"raw-scroll": 1}
    assert counts("\nlet list = ui::ScrollArea::fading(\"l\", ui::col().children(rows), fill);") == {}
    assert counts("// lint-allow(unvirtualized-list): rows are cheap to draw here" + rows) == {ui_lint.NO_BOUND: 1}
    # A function named like a component builds it from one; a domain wrapper over a ui:: component is fine.
    assert counts("fn stage_button(cx: &App) -> Stateful<Div> { div().id(\"b\") }") == {"custom-component": 1}
    assert counts("fn stage_button(cx: &App) -> Stateful<Div> { ui::Button::new(\"b\").variant(ui::ButtonVariant::Ghost) }") == {}
    assert counts("fn show_toast(&mut self, cx: &mut App) { self.toast = 1; }") == {}
    # A hand-built split (a control and its chevron side by side) is a ButtonGroup.
    assert counts("fn split_control(a: Div, b: Div) -> Div { ui::row().gap_px().child(a).child(b) }") == {"custom-component": 1}
    assert counts("fn split_control(a: Div, b: Div) -> ui::ButtonGroup { ui::ButtonGroup::new().item(a).item(b) }") == {}


def performance():
    # Render-path work counts in element-building functions, but not in their handlers, which run later.
    render = "fn view(&self, cx: &App) -> Div {\n    roles.sort_by_key(|r| r.position);\n    div().on_click(|_, _, cx| list.sort())\n}"
    assert counts(render).get("render-work") == 1, counts(render)
    assert "render-work" not in counts("fn load(&mut self) { roles.sort(); }")
    # Blocking I/O on the UI thread, but not inside work handed to another thread.
    io = "fn open(&mut self, cx: &mut Context<Self>) {\n    let a = std::fs::read(p);\n    cx.background_spawn(async move { std::fs::read(q) });\n}"
    assert counts(io).get("main-thread-io") == 1, counts(io)
    # A timer loop's notify needs a check that something changed first.
    tick = "fn t(cx: &mut App) {\n    loop {\n        timer(ms).await;\n        cx.notify();\n    }\n}"
    assert counts(tick).get("hot-notify") == 1, counts(tick)
    guarded = "fn t(cx: &mut App) {\n    loop {\n        timer(ms).await;\n        if left != before { cx.notify(); }\n    }\n}"
    assert "hot-notify" not in counts(guarded)
    # A hover handler is high-rate too: rows pass under a still pointer while a list scrolls.
    hover = "fn v(&self, cx: &mut Context<Self>) {\n    div().on_hover(cx.listener(|this, h: &bool, _, cx| {\n        this.h = *h;\n        cx.notify();\n    }))\n}"
    assert counts(hover).get("hot-notify") == 1, counts(hover)
    # A free function handed Waffle notifies every column; a method on another view doesn't count.
    handed = "fn set_hovered(this: &WeakEntity<Waffle>, cx: &mut App) {\n    this.update(cx, |this, cx| cx.notify()).ok();\n}"
    assert counts(handed).get("waffle-notify") == 1, counts(handed)
    assert "waffle-notify" not in counts("fn tick(&mut self, cx: &mut Context<Self>) { cx.notify(); }")
    # A full-window refresh, and a scan of every server on the render path (not in its handlers).
    assert counts("fn f(window: &mut Window) { window.refresh(); }").get("full-refresh") == 1
    scan = "fn row(&self, cx: &App) -> Div {\n    let g = self.guilds.iter().find(|g| g.id == id);\n    div().on_click(|_, _, _| self.dms.iter().count())\n}"
    assert counts(scan).get("render-scan") == 1, counts(scan)
    # Memory: a field the app grows and never shrinks, resets or lends out.
    grows = "struct S {\n    seen_ids_xyz: HashMap<String, u32>,\n}\nfn f(s: &mut S) { s.seen_ids_xyz.insert(k, 1); }"
    ui_lint._CORPUS = grows
    assert counts(grows).get("unbounded-growth") == 1, counts(grows)
    ui_lint._CORPUS = grows + "\nfn g(s: &mut S) { s.seen_ids_xyz.retain(|_, v| *v > 0); }"
    assert "unbounded-growth" not in counts(grows)
    ui_lint._CORPUS = None
    # A CDN image asks for the size it's drawn at.
    assert counts('let u = format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png");') == {"unsized-image": 1}
    assert counts('let u = format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=64");') == {}


def duplicate_one_offs():
    rule = "// lint-allow(custom-surface): ui::surface lacks the stage's ring for now\n"
    one = rule + "let a = div().id(\"a\").bg(x).shadow(y).p_2().squircle(R);"
    other = rule + "let b = div().id(\"b\").bg(x).shadow(y).p_2().squircle(R);"
    tree = {"src/a.rs": ui_lint.scan("src/a.rs", one, RULES), "src/b.rs": ui_lint.scan("src/b.rs", other, RULES)}
    assert len(ui_lint.duplicates(tree, RULES)) == 1
    unlike = rule + "let c = div().bg(x).shadow(y).absolute().top_0().w_full().h_10().flex();"
    tree["src/b.rs"] = ui_lint.scan("src/b.rs", unlike, RULES)
    assert ui_lint.duplicates(tree, RULES) == []
    # Every allow is listed for the next reader, under its rule.
    assert "## custom-surface" in ui_lint.one_offs(tree, RULES)


def file_lines():
    limit = next(r["pattern"] for r in RULES if r["name"] == "file-lines")
    body = "fn f() {}\n" * limit
    tests = "#[cfg(test)]\nmod tests {\n    fn g() {\n    }\n}\n"
    comments = "// a comment\n\n/* block */\n" * 50
    # At the limit is fine; blank lines, comments and the test module don't count toward it.
    assert counts(body + comments + tests) == {}
    hits = ui_lint.scan("src/x.rs", body + tests, RULES)
    assert hits.code_lines == limit, hits.code_lines
    # One line over: every line of code counts, so the baseline holds the file at its size.
    assert counts(body + "fn h() {}\n") == {"file-lines": limit + 1}
    # Code after the test module counts again.
    assert counts(body + tests + "fn h() {}\n") == {"file-lines": limit + 1}
    # A reasoned allow at the top of the file waives it; one further down doesn't.
    assert counts("// lint-allow(file-lines): a generated lookup table\n" + body + "fn h() {}\n") == {}
    assert counts(body + "// lint-allow(file-lines): this comes too late\nfn h() {}\n") == {"file-lines": limit + 1}
    # The design system is held to the limit too, though not to the value rules.
    assert {r for r in ui_lint.scan("src/ui/x.rs", body + "fn h() { px(3.) }\n", RULES)} == {"file-lines"}


def titlebar():
    head = "fn head(&self) -> Div {{ ui::row().window_control_area(WindowControlArea::Drag).child(x){} }}"
    # A title-line header that leaves no room for the window's corners is reported; one that does isn't.
    assert counts(head.format("")) == {"titlebar-clearance": 1}
    assert counts(head.format(".child(self.caption_clearance(true))")) == {}
    assert counts(head.format(".pl(px(HEADER_PAD + layout::traffic_lights_overhang(window)))")) == {}


def perf_gates():
    # A store setter that writes and notifies blind is reported; one that compares first isn't.
    blind = "impl Store {{ fn set(&mut self, k: String, v: V, cx: &mut Context<Self>) {{ {}self.map.insert(k, v); cx.notify(); }} }}"
    assert counts(blind.format("")) == {"blind-store-notify": 1}
    assert counts(blind.format("if self.map.get(&k) == Some(&v) { return; } ")) == {}
    # can_view inside a closure over channels; Guild::viewable is the way.
    assert counts("fn f() { g.channels.iter().filter(|c| c.kind == Text && g.can_view(me, c)).count(); }") == {"per-item-permission": 1}
    assert counts("fn f() { g.viewable(me, g.channels.iter()).count(); }") == {}
    # spots() names every frequent event, or each missing one is reported.
    spots = "impl W {{ fn spots(&self, e: &Event) -> Option<Spots> {{ match e {{ Event::Typing {{ .. }} => None, Event::Reaction {{ .. }} | Event::PollVote {{ .. }} | Event::MessageDelete {{ .. }} => None, Event::MessageUpdate(_) => None, Event::Ack {{ .. }} => None, {} _ => None }} }} }}"
    assert counts(spots.format("")) == {"unscoped-event": 1}
    assert counts(spots.format("Event::MessageCreate(_) => None,")) == {}
    # An endless inline animation is reported, in the design system too, but not inside ui::Looping itself.
    loop = 'fn dots() -> Div {\n    div().with_animation("d", Animation::new(T)\n        .repeat(), |d, t| d.opacity(t))\n}\n'
    assert counts(loop) == {"inline-loop": 1, "endless-animation": 1}
    assert {r for r in ui_lint.scan("src/ui/x.rs", loop, RULES)} == {"inline-loop"}
    assert ui_lint.scan(ui_lint.LOOPING, loop, RULES).get("inline-loop", []) == []
    assert counts('fn once() -> Div { div().with_animation("d", Animation::new(T), |d, t| d.opacity(t)) }') == {}


def baseline_rises():
    before, now = ui_lint.Counter({"raw-px": 3}), ui_lint.Counter({"raw-px": 3, "raw-color": 1, "brand-new": 4})
    # A rule the base had at zero may not come back; one the base didn't have records its first counts.
    assert ui_lint.risen({"raw-px", "raw-color"}, before, now) == [("raw-color", 1)]
    assert ui_lint.risen({"raw-px"}, before, ui_lint.Counter({"raw-px": 4})) == [("raw-px", 4)]


test()
baseline_rises()
perf_gates()
titlebar()
elements()
performance()
duplicate_one_offs()
file_lines()
print("test_ui_lint: ok")
