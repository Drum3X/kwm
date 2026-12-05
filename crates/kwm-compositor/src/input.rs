use kwm_config::{Action, ModKey};
use kwm_layout::{Command, Rect, WindowId};
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent,
        GestureEndEvent, GestureSwipeUpdateEvent, InputBackend, InputEvent, InputTime, KeyState,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::{
        keyboard::{FilterResult, Keysym, ModifiersState, xkb},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::{Logical, Point, SERIAL_COUNTER},
};

use crate::state::{ResolvedBind, State};

fn matches(bind: &ResolvedBind, mods: &ModifiersState, held: HeldMods, sym: Keysym) -> bool {
    bind.ctrl == (mods.ctrl || held.ctrl)
        && bind.alt == (mods.alt || held.alt)
        && bind.shift == (mods.shift || held.shift)
        && bind.logo == (mods.logo || held.logo)
        && bind.keysym == sym
}

impl State {
    pub fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>) {
        match event {
            InputEvent::Keyboard { event } => self.on_key::<I>(event),
            InputEvent::PointerMotion { event } => {
                let pointer = self.seat.get_pointer().expect("seat has a pointer");
                let from = pointer.current_location();
                let to = from + event.delta();
                let (x, y) = self.clamp_to_outputs((from.x, from.y), (to.x, to.y));
                self.pointer_motion((x, y).into(), event.time());
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) = self.space.outputs().next() else {
                    return;
                };
                let Some(geo) = self.space.output_geometry(output) else {
                    return;
                };
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                self.pointer_motion(pos, event.time());
            }
            InputEvent::GestureSwipeBegin { event } => {
                self.swipe_begin(GestureBeginEvent::fingers(&event));
            }
            InputEvent::GestureSwipeUpdate { event } => {
                let d = GestureSwipeUpdateEvent::delta(&event);
                self.swipe_update(d.x, d.y, event.time().micros());
            }
            InputEvent::GestureSwipeEnd { event } => {
                self.swipe_end(GestureEndEvent::cancelled(&event), event.time().micros());
            }
            InputEvent::PointerButton { event } => {
                self.pointer_button(event.button_code(), event.state(), event.time());
            }
            InputEvent::PointerAxis { event } => {
                let source = event.source();
                let amount = |axis| {
                    event
                        .amount(axis)
                        .unwrap_or_else(|| event.amount_v120(axis).unwrap_or(0.0) * 15.0 / 120.0)
                };
                let mut frame = AxisFrame::new(event.time()).source(source);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let value = amount(axis);
                    if value != 0.0 {
                        frame = frame.value(axis, value);
                        if let Some(discrete) = event.amount_v120(axis) {
                            frame = frame.v120(axis, discrete as i32);
                        }
                    } else if source == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                        frame = frame.stop(axis);
                    }
                }
                let pointer = self.seat.get_pointer().expect("seat has a pointer");
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }

    fn on_key<I: InputBackend>(&mut self, event: I::KeyboardKeyEvent) {
        self.handle_key(event.key_code(), event.state(), event.time());
    }

    /// The outer compositor sends no key releases to a window that lost focus, so keys held at
    /// that moment would stay down here (and in the focused client) for good.
    pub fn release_all_keys(&mut self) {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        for code in keyboard.pressed_keys() {
            tracing::debug!(code = code.raw(), "releasing a key held while focus left");
            self.handle_key(code, KeyState::Released, InputTime::now());
        }
    }

    pub fn handle_key(&mut self, keycode: xkb::Keycode, key_state: KeyState, time: InputTime) {
        let raw: u32 = keycode.raw();
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let pressed = keyboard.pressed_keys();
        if key_state == KeyState::Pressed && pressed.is_empty() {
            self.chord_layout = Some(
                keyboard.with_xkb_state(self, |ctx| ctx.xkb().lock().unwrap().active_layout()),
            );
        }
        let held = self
            .us_keymap
            .as_ref()
            .map(|k| held_mods(k, pressed))
            .unwrap_or_default();
        let action = keyboard.input::<Option<Action>, _>(
            self,
            keycode,
            key_state,
            SERIAL_COUNTER.next_serial(),
            time,
            |state, mods, handle| {
                // Plasma's global shortcuts see every key, as kglobalacceld does in KWin.
                let qt_key = state.globalaccel.as_ref().and_then(|_| {
                    let sym = handle.raw_latin_sym_or_raw_current_sym()?;
                    let code = kwm_kde::globalaccel::keysym_to_qt(sym.raw())?;
                    use kwm_kde::globalaccel as g;
                    let flag = |on: bool, f: i32| if on { f } else { 0 };
                    Some(
                        code | flag(mods.shift || held.shift, g::SHIFT)
                            | flag(mods.ctrl || held.ctrl, g::CTRL)
                            | flag(mods.alt || held.alt, g::ALT)
                            | flag(mods.logo || held.logo, g::META),
                    )
                });
                if key_state == KeyState::Released {
                    if let (Some(key), Some(ga)) = (qt_key, &state.globalaccel) {
                        let (_, t) = ga.registry.lock().unwrap().key_event(key, false);
                        state.pending_triggers.extend(t);
                    }
                    return if state.suppressed_keys.remove(&raw) {
                        FilterResult::Intercept(None)
                    } else {
                        FilterResult::Forward
                    };
                }
                let vt = handle.modified_sym().raw();
                let first = Keysym::XF86_Switch_VT_1.raw();
                if state.backend_kind == crate::BackendKind::Tty
                    && (first..=Keysym::XF86_Switch_VT_12.raw()).contains(&vt)
                {
                    state.pending_vt = Some((vt - first + 1) as i32);
                    state.suppressed_keys.insert(raw);
                    return FilterResult::Intercept(None);
                }
                let Some(sym) = handle.raw_latin_sym_or_raw_current_sym() else {
                    return FilterResult::Forward;
                };
                let us_sym = (sym.raw() > 0xff)
                    .then(|| {
                        state
                            .us_keymap
                            .as_ref()
                            .map(|k| us_sym(k, handle.raw_code()))
                    })
                    .flatten()
                    .flatten();
                let hit = state.binds.iter().find(|b| {
                    matches(b, mods, held, sym)
                        || us_sym.is_some_and(|us| matches(b, mods, held, us))
                });
                match hit {
                    Some(bind) => {
                        if let Some(ga) = &state.globalaccel {
                            ga.registry.lock().unwrap().reset_modifier_only();
                        }
                        state.suppressed_keys.insert(raw);
                        FilterResult::Intercept(Some(bind.action.clone()))
                    }
                    None => {
                        let Some((key, ga)) = qt_key.zip(state.globalaccel.as_ref()) else {
                            return FilterResult::Forward;
                        };
                        let (used, t) = ga.registry.lock().unwrap().key_event(key, true);
                        state.pending_triggers.extend(t);
                        if used {
                            state.suppressed_keys.insert(raw);
                            FilterResult::Intercept(None)
                        } else {
                            FilterResult::Forward
                        }
                    }
                }
            },
        );
        tracing::debug!(code = raw, ?key_state, ?action, "key");
        if let Some(vt) = self.pending_vt.take() {
            self.change_vt(vt);
        }
        if !self.pending_triggers.is_empty()
            && let Some(ga) = &self.globalaccel
        {
            for (desktop, action) in ga.send(std::mem::take(&mut self.pending_triggers)) {
                self.launch_desktop_file(&desktop, &action);
            }
        }
        if let Some(Some(action)) = action {
            self.restore_chord_layout();
            self.run_action(action);
        }
    }
}

/// Modifier keys that are physically held, read by their US-layout position. xkb options such as
/// `grp:alt_shift_toggle` turn Shift (or Alt) into a layout switch while the other is held, so
/// the xkb modifier state alone would never see Alt+Shift. Right Alt is left out: it is AltGr
/// on most non-US layouts.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct HeldMods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

fn held_mods(keymap: &xkb::Keymap, keys: impl IntoIterator<Item = xkb::Keycode>) -> HeldMods {
    let mut held = HeldMods::default();
    for code in keys {
        match us_sym(keymap, code) {
            Some(Keysym::Control_L | Keysym::Control_R) => held.ctrl = true,
            Some(Keysym::Alt_L) => held.alt = true,
            Some(Keysym::Shift_L | Keysym::Shift_R) => held.shift = true,
            Some(Keysym::Super_L | Keysym::Super_R) => held.logo = true,
            _ => {}
        }
    }
    held
}

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;

/// A window being moved or resized with Mod and a mouse button.
#[derive(Debug, Clone, Copy)]
pub struct Drag {
    pub id: WindowId,
    button: u32,
    pub kind: DragKind,
    start: Point<f64, Logical>,
    /// Pointer position at the previous motion.
    last: Point<f64, Logical>,
    rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    MoveFloating,
    /// Which edges follow the pointer: -1 left/top, 1 right/bottom.
    ResizeFloating(i8, i8),
    /// A tiled window follows the pointer and swaps places with the window it is dropped on.
    SwapTiled,
    /// The layout grows the window towards the edges it was grabbed by.
    ResizeTiled(i8, i8),
}

impl Drag {
    /// Where a tiled window being swapped is drawn while it follows the pointer.
    pub fn swap_location(&self) -> Option<Point<i32, Logical>> {
        (self.kind == DragKind::SwapTiled).then(|| {
            (
                (self.rect.x + self.last.x - self.start.x).round() as i32,
                (self.rect.y + self.last.y - self.start.y).round() as i32,
            )
                .into()
        })
    }
}

impl State {
    pub fn pointer_motion(&mut self, pos: Point<f64, Logical>, time: InputTime) {
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let under = match self.drag {
            Some(drag) => {
                self.drag_to(drag, pos);
                None
            }
            None => self.surface_under(pos),
        };
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location: pos,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        pointer.frame(self);
    }

    pub fn pointer_button(&mut self, button: u32, state: ButtonState, time: InputTime) {
        if state == ButtonState::Pressed
            && let Some(ga) = &self.globalaccel
        {
            ga.registry.lock().unwrap().pointer_pressed();
        }
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let serial = SERIAL_COUNTER.next_serial();
        if let Some(drag) = self.drag {
            if state == ButtonState::Released && button == drag.button {
                self.drag = None;
                let mut changed = drag.last != drag.start;
                if drag.kind == DragKind::SwapTiled {
                    if let (Some(loc), Some(anim)) =
                        (drag.swap_location(), self.anims.get_mut(&drag.id))
                    {
                        let [_, _, w, h] = anim.rect.target();
                        anim.rect.jump([loc.x as f64, loc.y as f64, w, h]);
                    }
                    changed = self.drop_swapped(drag.id, pointer.current_location());
                }
                if drag.kind == DragKind::MoveFloating {
                    self.drop_floating(drag.id);
                }
                if let DragKind::ResizeTiled(..) = drag.kind {
                    self.workspaces.end_resize();
                    self.needs_relayout = true;
                }
                self.workspaces.end_change(changed);
            }
            return;
        }
        if state == ButtonState::Pressed && !pointer.is_grabbed() {
            let at = pointer.current_location();
            let clicked = self
                .space
                .element_under(at)
                .and_then(|(w, _)| State::window_id(w));
            let on_layer = self
                .layer_surface_under(
                    at,
                    &[
                        smithay::wayland::shell::wlr_layer::Layer::Overlay,
                        smithay::wayland::shell::wlr_layer::Layer::Top,
                    ],
                )
                .is_some();
            let clicked = clicked.filter(|_| !on_layer);
            if on_layer && self.focus_layer_under(at) {
                // A panel or launcher was clicked.
            } else if let Some(id) = clicked
                && self.shell_windows.contains_key(&id)
            {
                self.shell_focus = Some(id);
                self.layer_focus = None;
                self.needs_relayout = true;
            } else if let Some(id) = clicked {
                if self.shell_focus.is_some() || self.layer_focus.is_some() {
                    self.shell_focus = None;
                    self.layer_focus = None;
                    self.needs_relayout = true;
                }
                if self.workspaces.focused() != Some(id) {
                    self.workspaces.focus_window(id);
                    self.needs_relayout = true;
                }
                if self.mod_held() && self.start_drag(id, button, at) {
                    return;
                }
            } else {
                // The desktop or an empty part of a screen: shell popups lose the keyboard.
                if self.shell_focus.take().is_some() {
                    self.needs_relayout = true;
                }
                if !self.focus_layer_under(at) && self.layer_focus.take().is_some() {
                    self.needs_relayout = true;
                }
                if let Some(screen) = self.output_at(at.x, at.y)
                    && self.workspaces.focus_screen(&screen)
                {
                    self.needs_relayout = true;
                }
            }
        }
        pointer.button(
            self,
            &ButtonEvent {
                button,
                state,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }

    fn start_drag(&mut self, id: WindowId, button: u32, at: Point<f64, Logical>) -> bool {
        let Some(rect) = self.placements.iter().find(|p| p.id == id).map(|p| p.rect) else {
            return false;
        };
        let side = |p: f64, start: f64, len: f64| if p < start + len / 2.0 { -1 } else { 1 };
        let edges = (side(at.x, rect.x, rect.w), side(at.y, rect.y, rect.h));
        let floating = self.workspaces.is_floating(id);
        let kind = match (button, floating) {
            (BTN_LEFT, true) => DragKind::MoveFloating,
            (BTN_RIGHT, true) => DragKind::ResizeFloating(edges.0, edges.1),
            (BTN_LEFT, false) => DragKind::SwapTiled,
            (BTN_RIGHT, false) => DragKind::ResizeTiled(edges.0, edges.1),
            _ => return false,
        };
        self.workspaces.begin_change();
        self.drag = Some(Drag {
            id,
            button,
            kind,
            start: at,
            last: at,
            rect,
        });
        true
    }

    fn drag_to(&mut self, mut drag: Drag, pos: Point<f64, Logical>) {
        let (dx, dy) = (pos.x - drag.start.x, pos.y - drag.start.y);
        let r = drag.rect;
        match drag.kind {
            DragKind::MoveFloating | DragKind::ResizeFloating(..) => {
                let new = match drag.kind {
                    DragKind::ResizeFloating(ex, ey) => {
                        let edge = |start: f64, len: f64, d: f64, e: i8| {
                            let len2 = (len + d * e as f64).max(FLOAT_MIN);
                            let start2 = if e < 0 { start + len - len2 } else { start };
                            (start2, len2)
                        };
                        let (x, w) = edge(r.x, r.w, dx, ex);
                        let (y, h) = edge(r.y, r.h, dy, ey);
                        Rect::new(x, y, w, h)
                    }
                    _ => Rect::new(r.x + dx, r.y + dy, r.w, r.h),
                };
                if self.workspaces.set_floating_rect(drag.id, new) {
                    self.needs_relayout = true;
                }
            }
            DragKind::ResizeTiled(ex, ey) => {
                let grow = Command::Resize {
                    dx: (pos.x - drag.last.x) * ex as f64,
                    dy: (pos.y - drag.last.y) * ey as f64,
                    from_top: ey < 0,
                };
                if self.workspaces.focused() == Some(drag.id) && self.workspaces.apply(grow) {
                    self.needs_relayout = true;
                }
            }
            DragKind::SwapTiled => {}
        }
        drag.last = pos;
        self.drag = Some(drag);
        if let (Some(loc), Some(window)) = (drag.swap_location(), self.windows.get(&drag.id)) {
            self.space.map_element(window.clone(), loc, false);
        }
    }

    fn drop_swapped(&mut self, id: WindowId, at: Point<f64, Logical>) -> bool {
        let target = self.placements.iter().find(|p| {
            p.visible
                && p.id != id
                && !self.workspaces.is_floating(p.id)
                && at.x >= p.rect.x
                && at.x < p.rect.right()
                && at.y >= p.rect.y
                && at.y < p.rect.bottom()
        });
        self.needs_relayout = true;
        let target = target.map(|p| p.id);
        if target.is_some_and(|t| self.workspaces.swap_windows(id, t)) {
            return true;
        }
        // Dropped on another screen: the window moves there.
        let screen = self.output_at(at.x, at.y);
        match screen {
            Some(s) if Some(s.as_str()) != self.workspaces.screen_of(id) => {
                self.workspaces.focus_window(id);
                self.workspaces.move_focused_to_screen(&s)
            }
            _ => false,
        }
    }

    /// A floating window dropped with its centre on another screen moves to that screen and
    /// stays where it was dropped.
    fn drop_floating(&mut self, id: WindowId) {
        let Some(rect) = self.placements.iter().find(|p| p.id == id).map(|p| p.rect) else {
            return;
        };
        let Some(screen) = self.output_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0) else {
            return;
        };
        if Some(screen.as_str()) == self.workspaces.screen_of(id) {
            return;
        }
        self.workspaces.focus_window(id);
        if self.workspaces.move_focused_to_screen(&screen) {
            self.relayout();
            self.workspaces.set_floating_rect(id, rect);
            self.needs_relayout = true;
        }
    }

    fn mod_held(&self) -> bool {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let mods = keyboard.modifier_state();
        let held = self
            .us_keymap
            .as_ref()
            .map(|k| held_mods(k, keyboard.pressed_keys()))
            .unwrap_or_default();
        match self.mod_key() {
            ModKey::Alt => mods.alt || held.alt,
            ModKey::Ctrl => mods.ctrl || held.ctrl,
            _ => mods.logo || held.logo,
        }
    }
}

const FLOAT_MIN: f64 = 50.0;

impl State {
    /// A binding pressed as Alt+Shift+key also toggled the layout on the way; undo that.
    fn restore_chord_layout(&mut self) {
        let Some(layout) = self.chord_layout.take() else {
            return;
        };
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        keyboard.with_xkb_state(self, |mut ctx| {
            let current = ctx.xkb().lock().unwrap().active_layout();
            if current != layout {
                ctx.set_layout(layout);
            }
        });
    }
}

pub fn us_keymap() -> Option<xkb::Keymap> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        "us",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

fn us_sym(keymap: &xkb::Keymap, code: xkb::Keycode) -> Option<Keysym> {
    keymap.key_get_syms_by_level(code, 0, 0).first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_fallback_finds_brackets_by_position() {
        let us = us_keymap().expect("xkb data for the us layout");
        // evdev KEY_LEFTBRACE is 26; XKB keycodes are evdev + 8.
        assert_eq!(
            us_sym(&us, xkb::Keycode::new(26 + 8)),
            Some(Keysym::bracketleft)
        );
        assert_eq!(us_sym(&us, xkb::Keycode::new(35 + 8)), Some(Keysym::h));
    }

    #[test]
    fn alt_shift_survives_a_layout_toggle_option() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &context,
            "",
            "pc104",
            "tr,us",
            "",
            Some("grp:alt_shift_toggle".into()),
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .expect("xkb data for tr,us");
        let mut state = xkb::State::new(&keymap);
        let (lalt, lshift, ralt) = (
            xkb::Keycode::new(56 + 8),
            xkb::Keycode::new(42 + 8),
            xkb::Keycode::new(100 + 8),
        );
        state.update_key(lalt, xkb::KeyDirection::Down);
        state.update_key(lshift, xkb::KeyDirection::Down);
        assert!(
            !state.mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE),
            "xkb no longer eats Shift here; the workaround may be unneeded"
        );

        let us = us_keymap().unwrap();
        let held = held_mods(&us, [lalt, lshift]);
        assert!(held.alt && held.shift && !held.ctrl && !held.logo);
        assert_eq!(held_mods(&us, [ralt]), HeldMods::default());
    }
}
