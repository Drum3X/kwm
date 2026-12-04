use kwm_config::Action;
use kwm_layout::Layout;
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        InputTime, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    input::{
        keyboard::{FilterResult, Keysym, ModifiersState, xkb},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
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
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) = self.space.outputs().next() else {
                    return;
                };
                let Some(geo) = self.space.output_geometry(output) else {
                    return;
                };
                let pos = event.position_transformed(geo.size) + geo.loc.to_f64();
                let under = self.surface_under(pos);
                let pointer = self.seat.get_pointer().expect("seat has a pointer");
                pointer.motion(
                    self,
                    under,
                    &MotionEvent {
                        location: pos,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerButton { event } => {
                let pointer = self.seat.get_pointer().expect("seat has a pointer");
                let serial = SERIAL_COUNTER.next_serial();
                if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                    let clicked = self
                        .space
                        .element_under(pointer.current_location())
                        .and_then(|(w, _)| State::window_id(w));
                    if let Some(id) = clicked
                        && self.workspaces.focused() != Some(id)
                    {
                        self.workspaces.focus_window(id);
                        self.needs_relayout = true;
                    }
                }
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial,
                        time: event.time(),
                    },
                );
                pointer.frame(self);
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
                if key_state == KeyState::Released {
                    return if state.suppressed_keys.remove(&raw) {
                        FilterResult::Intercept(None)
                    } else {
                        FilterResult::Forward
                    };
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
                        state.suppressed_keys.insert(raw);
                        FilterResult::Intercept(Some(bind.action.clone()))
                    }
                    None => FilterResult::Forward,
                }
            },
        );
        tracing::debug!(code = raw, ?key_state, ?action, "key");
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
