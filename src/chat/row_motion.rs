// A message's way in and out of the feed. A new one rises out of the composer, fading and growing to full size
// while its slot opens, so the messages above slide up rather than jump. A deleted one fades and closes its row.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{AnyElement, App, Entity, IntoElement, ParentElement, SharedString, Styled, WeakEntity, Window, canvas, div, point, px, relative};

use crate::{Arrivals, Waffle, chat::feed_edge::FEED_FOOT, discord::Message, ui};

const ARRIVE: Duration = ui::DUR_PANEL;
const LEAVE: Duration = ui::DUR_POP;
// How small a row starts (arriving) or ends (leaving), as a fraction of its size.
const ARRIVE_SCALE: f32 = 0.92;
const LEAVE_SCALE: f32 = 0.96;

// A row's clock, read while the row builds: the list replays a row whose reads didn't change, so each frame
// notifies the clock to have the row built again.
struct Clock {
    since: Instant,
    height: Rc<Cell<f32>>,
}

// An optimistic message keeps its nonce when the server's copy replaces it, so its motion carries on.
pub(crate) fn arrival_key(message: &Message) -> &str {
    message.nonce.as_deref().unwrap_or(&message.id)
}

pub(super) fn animate(row: AnyElement, message: &Message, arrivals: &Rc<RefCell<Arrivals>>, this: &WeakEntity<Waffle>, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut a = arrivals.borrow_mut();
    if let Some(&(since, height)) = a.leaving.get(&message.id) {
        return leaving(row, message, since, height, this, window, cx);
    }
    let key = arrival_key(message);
    if !a.fresh.contains(key) || cx.reduce_motion() {
        a.fresh.remove(key);
        return row;
    }
    let clock = window.use_keyed_state(SharedString::from(format!("arriving-{key}")), cx, |_, _| Clock { since: Instant::now(), height: Rc::default() });
    let (since, height) = clock.read_with(cx, |c, _| (c.since, c.height.clone()));
    let t = progress(since, ARRIVE);
    if t >= 1. {
        a.fresh.remove(key);
        return row;
    }
    tick(clock, window);
    let e = ease_out(t);
    let measure = height.clone();
    let rising = div()
        .absolute()
        .bottom_0()
        .left_0()
        .w_full()
        // Starts at the composer's top edge, below the feed's foot, and rises into its place.
        .translate_y(px(FEED_FOOT * (1. - e)))
        .scale(ARRIVE_SCALE + (1. - ARRIVE_SCALE) * e)
        .transform_origin(point(relative(0.), relative(1.)))
        .opacity(e)
        .child(row)
        .child(canvas(move |bounds, _, _| measure.set(f32::from(bounds.size.height)), |_, _, _, _| {}).absolute().size_full());
    // lint-allow(raw-px): the opening slot's height, from the row's measured height
    div().relative().w_full().h(px(height.get() * e)).child(rising).into_any_element()
}

fn leaving(row: AnyElement, message: &Message, since: Instant, height: f32, this: &WeakEntity<Waffle>, window: &mut Window, cx: &mut App) -> AnyElement {
    let clock = window.use_keyed_state(SharedString::from(format!("leaving-{}", message.id)), cx, |_, _| Clock { since, height: Rc::default() });
    clock.read(cx);
    let t = progress(since, LEAVE);
    match t < 1. {
        true => tick(clock, window),
        false => {
            let (this, channel_id, id) = (this.clone(), message.channel_id.clone(), message.id.clone());
            cx.defer(move |cx| {
                this.update(cx, |this, cx| this.finish_leaving(&channel_id, &id, cx)).ok();
            });
        }
    }
    let e = ease_out(t);
    div()
        .w_full()
        .overflow_hidden()
        // lint-allow(raw-px): the closing row's height, from its measured height
        .h(px(height * (1. - e)))
        .child(div().opacity(1. - e).scale(1. - (1. - LEAVE_SCALE) * e).child(row))
        .into_any_element()
}

fn progress(since: Instant, length: Duration) -> f32 {
    (since.elapsed().as_secs_f32() / length.as_secs_f32()).min(1.)
}

// The house enter curve's shape: fast off the mark, settling gently.
fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

fn tick(clock: Entity<Clock>, window: &mut Window) {
    window.request_animation_frame();
    window.on_next_frame(move |_, cx| clock.update(cx, |_, cx| cx.notify()));
}
