use kwm_config::Action;
use kwm_layout::Layout;
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    input::{
        keyboard::{FilterResult, Keysym, ModifiersState, xkb},
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::SERIAL_COUNTER,
};

use crate::state::{ResolvedBind, State};

fn matches(bind: &ResolvedBind, mods: &ModifiersState, sym: Keysym) -> bool {
    bind.ctrl == mods.ctrl
        && bind.alt == mods.alt
        && bind.shift == mods.shift
        && bind.logo == mods.logo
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
                        && self.layout.focused() != Some(id)
                    {
                        self.layout.focus_window(id);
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
        let keycode = event.key_code();
        let key_state = event.state();
        let raw: u32 = keycode.raw();
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let action = keyboard.input::<Option<Action>, _>(
            self,
            keycode,
            key_state,
            SERIAL_COUNTER.next_serial(),
            event.time(),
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
                    matches(b, mods, sym) || us_sym.is_some_and(|us| matches(b, mods, us))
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
        if let Some(Some(action)) = action {
            self.run_action(action);
        }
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
}
