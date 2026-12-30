//! Route a single contact through egui's normal widget hit testing.
//! Keep the original touch events for canvas gestures, zoom and long press.
use crate::canvas::TOUCH_SLOP;
use eframe::egui::{
    Context, Event, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase,
};

#[cfg(target_os = "macos")]
#[path = "mac_touch.rs"]
mod mac;

#[derive(Default)]
pub(crate) struct TouchInput {
    #[cfg(target_os = "macos")]
    display: mac::Display,
    contacts: Vec<(TouchDeviceId, TouchId, Pos2)>,
    blocked: bool,
    mouse_distance: Option<f32>,
}

fn primary_button(event: &Event) -> Option<bool> {
    match event {
        Event::PointerButton {
            button: PointerButton::Primary,
            pressed,
            ..
        } => Some(*pressed),
        _ => None,
    }
}

impl TouchInput {
    pub(crate) fn new(_creation: &eframe::CreationContext<'_>) -> Self {
        let input = Self::default();
        #[cfg(target_os = "macos")]
        input.display.install(_creation);
        input
    }

    pub(crate) fn prepare(&mut self, ctx: &Context, input: &mut RawInput) {
        #[cfg(target_os = "macos")]
        self.display.append(ctx, input);

        let start = input.events.iter().any(|e| {
            matches!(
                e,
                Event::Touch {
                    phase: TouchPhase::Start,
                    ..
                }
            )
        });
        if !start && self.contacts.is_empty() {
            if let Some(distance) = self.mouse_distance.take() {
                ctx.options_mut(|o| o.input_options.max_click_dist = distance);
            }
            return;
        }

        // This must happen before begin_pass decides whether a tap became a drag.
        if self.mouse_distance.is_none() {
            ctx.options_mut(|o| {
                let distance = &mut o.input_options.max_click_dist;
                self.mouse_distance = Some(*distance);
                *distance = distance.max(TOUCH_SLOP);
            });
        }

        let mut cancel = self.blocked;
        let mut moved_on_lift = None;
        // winit normally pairs the primary contact with pointer events. Fill
        // in missing input only when the device sends contacts on their own.
        let pressed = input.events.iter().any(|e| primary_button(e) == Some(true));
        let release = input
            .events
            .iter()
            .position(|e| primary_button(e) == Some(false));
        let motion = input
            .events
            .iter()
            .any(|e| matches!(e, Event::PointerMoved(_)));
        let mut missing = Vec::new();
        for event in &input.events {
            let Event::Touch {
                device_id,
                id,
                phase,
                pos,
                ..
            } = *event
            else {
                continue;
            };
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: input.modifiers,
            };
            match phase {
                TouchPhase::Start => {
                    // A pen can repeat its contact-start while switching from
                    // hover to pressure. A repeated id is not a second finger.
                    if self
                        .contacts
                        .iter()
                        .any(|&(d, i, _)| (d, i) == (device_id, id))
                    {
                        continue;
                    }
                    cancel |= !self.contacts.is_empty();
                    self.contacts.push((device_id, id, pos));
                    if !pressed {
                        missing.extend([Event::PointerMoved(pos), button(true)]);
                    }
                }
                TouchPhase::Move => {
                    if !motion
                        && self
                            .contacts
                            .iter()
                            .any(|&(d, i, _)| (d, i) == (device_id, id))
                    {
                        missing.push(Event::PointerMoved(pos));
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    cancel |= phase == TouchPhase::Cancel;
                    if let Some(index) = self
                        .contacts
                        .iter()
                        .position(|&(d, i, _)| (d, i) == (device_id, id))
                    {
                        let (_, _, origin) = self.contacts.swap_remove(index);
                        if let Some(index) = release {
                            // Some devices report the first movement only on lift.
                            if origin.distance(pos) > TOUCH_SLOP {
                                moved_on_lift = Some((index, pos));
                            }
                        } else {
                            missing.extend([
                                Event::PointerMoved(pos),
                                button(false),
                                Event::PointerGone,
                            ]);
                        }
                    }
                }
            }
        }

        let lost_focus = !input.focused || input.events.contains(&Event::WindowFocused(false));
        if cancel || lost_focus {
            self.cancel(ctx, input, lost_focus);
        } else {
            if let Some((index, pos)) = moved_on_lift {
                input.events.insert(index, Event::PointerMoved(pos));
            }
            let insert_at = release.unwrap_or(input.events.len());
            if !missing.is_empty() {
                input.events.splice(insert_at..insert_at, missing);
            }
        }
    }

    fn cancel(&mut self, ctx: &Context, input: &mut RawInput, lost_focus: bool) {
        if lost_focus {
            // The device can lose focus without sending a release.
            input.events.extend(
                self.contacts
                    .drain(..)
                    .map(|(device_id, id, pos)| Event::Touch {
                        device_id,
                        id,
                        pos,
                        phase: TouchPhase::Cancel,
                        force: None,
                    }),
            );
        }

        input.events.retain(|event| primary_button(event).is_none());
        ctx.stop_dragging();
        // egui needs the previous pointer position to start pinch zoom.
        // Clear the click target first, then drop the held button.
        if self.contacts.len() > 1 && !self.blocked {
            input.events.push(Event::PointerGone);
        } else {
            ctx.input_mut(|i| i.pointer = Default::default());
        }
        self.blocked = !self.contacts.is_empty();
    }
}

#[test]
fn repeated_pen_contact_is_a_single_tap_even_when_press_and_release_share_a_frame() {
    use crate::canvas::touch_events::touch;
    let ctx = Context::default();
    let mut input = TouchInput::default();
    let at = Pos2::new(30., 20.);
    let mut raw = RawInput {
        events: vec![
            touch(5, TouchPhase::Start, at),
            touch(5, TouchPhase::Start, at),
            touch(5, TouchPhase::End, at),
        ],
        ..Default::default()
    };
    input.prepare(&ctx, &mut raw);
    assert_eq!(
        raw.events
            .iter()
            .filter_map(primary_button)
            .collect::<Vec<_>>(),
        [true, false]
    );
    assert!(!input.blocked && input.contacts.is_empty());
}
