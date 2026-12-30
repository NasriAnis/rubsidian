//! Small shared pieces: icons, tooltips, scrollbars.
use crate::theme::{Theme, UI_FONT};
use gpui::{prelude::*, *};
use std::cell::Cell;
use std::rc::Rc;

pub type Grab = Rc<Cell<Option<Pixels>>>;

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(color)
}

/// A floating label: tooltips and drag previews.
pub struct Label(pub SharedString);

impl Render for Label {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div().when(!self.0.is_empty(), |d| {
            d.px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.raised)
                .text_color(theme.text)
                .text_size(px(12.))
                .font_family(UI_FONT)
                .child(self.0.clone())
        })
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Label(text.clone())).into()
}

/// An overlay scrollbar for a scroll container; place it in the container's parent.
pub fn scrollbar(handle: ScrollHandle, grab: Grab) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |track, _, window, cx| {
            let theme = Theme::get(cx);
            let range = handle.max_offset().y;
            if range <= px(1.) {
                return;
            }
            let length = (track.size.height * (track.size.height / (track.size.height + range))).max(px(32.));
            let travel = track.size.height - length;
            let top = track.top() + travel * (-handle.offset().y / range).clamp(0., 1.);
            let thumb = Bounds::new(point(track.left(), top), size(track.size.width, length));
            let bar = Bounds::new(thumb.origin + point(px(2.), px(2.)), thumb.size - size(px(4.), px(4.)));
            let color = theme.faint.opacity(if grab.get().is_some() { 0.7 } else { 0.35 });
            window.paint_quad(fill(bar, color).corner_radii(px(3.)));
            let view = window.current_view();
            window.on_mouse_event({
                let grab = grab.clone();
                move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && thumb.contains(&event.position) {
                        grab.set(Some(event.position.y - thumb.top()));
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event({
                let grab = grab.clone();
                move |_: &MouseUpEvent, _, _, cx| {
                    if grab.take().is_some() {
                        cx.notify(view);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                if let Some(at) = grab.get().filter(|_| event.dragging()) {
                    let progress = ((event.position.y - at - track.top()) / travel).clamp(0., 1.);
                    handle.set_offset(point(handle.offset().x, range * -progress));
                    cx.notify(view);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .right_0()
    .h_full()
    .w(px(10.))
}

/// A key binding where `secondary` means Ctrl, or Cmd on macOS.
pub fn bind(keys: &str, action: impl Action, context: &str, cx: &App) -> KeyBinding {
    try_bind(keys, action, context, cx).expect("valid key binding")
}

/// The same for keys from the settings file, which may not make sense.
pub fn try_bind(keys: &str, action: impl Action, context: &str, cx: &App) -> Option<KeyBinding> {
    let context = KeyBindingContextPredicate::parse(context).expect("valid key context");
    KeyBinding::load(keys, Box::new(action), Some(context.into()), false, None, cx).ok()
}
