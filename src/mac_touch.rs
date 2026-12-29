//! AppKit delivers direct display contacts through gesture recognizers. The
//! winit Mac backend only forwards mouse input, including emulated clicks.
use eframe::egui::{self, TouchId, TouchPhase};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSEvent, NSGestureRecognizer, NSGestureRecognizerDelegate, NSGestureRecognizerState as State,
    NSTouchPhase, NSTouchType, NSTouchTypeMask, NSView,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSProcessInfo, NSRect};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Clone, Copy)]
struct Sample {
    id: TouchId,
    phase: TouchPhase,
    pos: egui::Pos2,
}

#[derive(Default, Clone)]
pub(super) struct Display(Rc<RefCell<VecDeque<Sample>>>);

impl Display {
    pub(super) fn install(&self, creation: &eframe::CreationContext<'_>) {
        if NSProcessInfo::processInfo()
            .operatingSystemVersion()
            .majorVersion
            < 27
        {
            return;
        }
        let (Some(mtm), Ok(handle)) = (MainThreadMarker::new(), creation.window_handle()) else {
            return;
        };
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return;
        };
        // SAFETY: The borrowed window handle keeps the NSView alive on the main thread.
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        self.attach(view, mtm, &creation.egui_ctx);
    }

    pub(super) fn attach(&self, view: &NSView, mtm: MainThreadMarker, ctx: &egui::Context) {
        let recognizer = DirectTouch::alloc(mtm).set_ivars(Input {
            ctx: ctx.clone(),
            display: self.clone(),
            contacts: RefCell::default(),
        });
        // SAFETY: DirectTouch implements the action and delegates to itself.
        // The view owns the recognizer. Its target and delegate are weak.
        unsafe {
            let recognizer: Retained<DirectTouch> = msg_send![
                super(recognizer), initWithTarget: None::<&AnyObject>, action: Some(sel!(deliverTouches:))
            ];
            recognizer.setTarget(Some(&recognizer));
            recognizer.setDelegate(Some(ProtocolObject::from_ref(&*recognizer)));
            recognizer.setAllowedTouchTypes(NSTouchTypeMask::Direct);
            view.addGestureRecognizer(&recognizer);
        }
    }

    pub(super) fn append(&self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let mut queue = self.0.borrow_mut();
        let Some(first) = queue.front().copied() else {
            return;
        };
        if !input.focused || input.events.contains(&egui::Event::WindowFocused(false)) {
            queue.clear();
            crate::theme::pending_display_input(ctx, false);
            return;
        }
        // egui hit-tests once per frame. Give the press its own hit test even
        // if the user has already dragged or tapped a second button.
        let zoom = ctx.zoom_factor();
        while let Some(sample) = queue.pop_front_if(|s| s.phase == first.phase) {
            input.events.push(egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: sample.id,
                phase: sample.phase,
                pos: sample.pos / zoom,
                force: None,
            });
        }
        crate::theme::pending_display_input(ctx, !queue.is_empty());
        if !queue.is_empty() {
            ctx.request_repaint();
        }
    }
}

fn position(point: NSPoint, bounds: NSRect, flipped: bool) -> egui::Pos2 {
    // Both AppKit values are logical points. Only egui's own UI zoom
    // needs to be applied, independent of the Retina backing scale.
    let y = point.y - bounds.origin.y;
    let y = if flipped { y } else { bounds.size.height - y };
    egui::pos2((point.x - bounds.origin.x) as f32, y as f32)
}

#[derive(Default)]
struct Contacts {
    next_id: u64,
    active: Vec<(Retained<AnyObject>, Sample)>,
    last: NSPoint,
}

impl Contacts {
    fn record(
        &mut self,
        identity: Retained<AnyObject>,
        phase: TouchPhase,
        pos: egui::Pos2,
    ) -> Option<Sample> {
        // NSTouch instances change between callbacks. Match their opaque
        // NSObject identities by equality, not by pointer address or hash.
        let index = self.active.iter().position(|(key, _)| {
            // SAFETY: NSTouch.identity conforms to NSObjectProtocol.
            unsafe { msg_send![&**key, isEqual: &*identity] }
        });
        match (phase, index) {
            (TouchPhase::Start, None) => {
                self.next_id = self.next_id.wrapping_add(1);
                let sample = Sample {
                    id: TouchId(self.next_id),
                    phase,
                    pos,
                };
                self.active.push((identity, sample));
                Some(sample)
            }
            (TouchPhase::Move, Some(i)) => {
                let sample = &mut self.active[i].1;
                sample.pos = pos;
                sample.phase = phase;
                Some(*sample)
            }
            (TouchPhase::End, Some(i)) => {
                let (_, sample) = self.active.swap_remove(i);
                Some(Sample {
                    phase,
                    pos,
                    ..sample
                })
            }
            _ => None,
        }
    }
}

struct Input {
    ctx: egui::Context,
    display: Display,
    contacts: RefCell<Contacts>,
}

define_class!(
    // SAFETY: AppKit invokes these overrides on the main thread. Each calls
    // super, and every stream ends, fails or cancels before reuse.
    #[unsafe(super = NSGestureRecognizer)]
    #[thread_kind = MainThreadOnly]
    #[name = "SeyirDisplayTouchRecognizer"]
    #[ivars = Input]
    struct DirectTouch;

    unsafe impl NSObjectProtocol for DirectTouch {}

    unsafe impl NSGestureRecognizerDelegate for DirectTouch {
        #[allow(non_snake_case)]
        #[unsafe(method(gestureRecognizer:shouldAttemptToRecognizeWithEvent:))]
        fn gestureRecognizer_shouldAttemptToRecognizeWithEvent(
            &self, _: &NSGestureRecognizer, _: &NSEvent,
        ) -> bool {
            // Only invoked for pointer input. Leave mouse and trackpad to winit.
            false
        }
    }

    impl DirectTouch {
        #[unsafe(method(touchesBeganWithEvent:))]
        fn began(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesBeganWithEvent: event]; }
            self.receive(event, NSTouchPhase::Began, TouchPhase::Start);
        }

        #[unsafe(method(touchesMovedWithEvent:))]
        fn moved(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesMovedWithEvent: event]; }
            self.receive(event, NSTouchPhase::Moved, TouchPhase::Move);
        }

        #[unsafe(method(touchesEndedWithEvent:))]
        fn ended(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesEndedWithEvent: event]; }
            self.receive(event, NSTouchPhase::Ended, TouchPhase::End);
        }

        #[unsafe(method(touchesCancelledWithEvent:))]
        fn cancelled(&self, event: &NSEvent) {
            unsafe { let _: () = msg_send![super(self), touchesCancelledWithEvent: event]; }
            self.cancel_contacts();
            self.setState(State::Cancelled);
        }

        #[unsafe(method(reset))]
        fn reset_tracking(&self) {
            unsafe { let _: () = msg_send![super(self), reset]; }
            self.cancel_contacts();
        }

        #[unsafe(method(locationInView:))]
        fn location(&self, destination: Option<&NSView>) -> NSPoint {
            let point = self.ivars().contacts.borrow().last;
            self.view().map_or(point, |view| view.convertPoint_toView(point, destination))
        }

        #[unsafe(method(deliverTouches:))]
        fn deliver(&self, _: &NSGestureRecognizer) {
            self.ivars().ctx.request_repaint();
        }
    }
);

impl DirectTouch {
    fn receive(&self, event: &NSEvent, native: NSTouchPhase, phase: TouchPhase) {
        let Some(view) = self.view() else {
            self.cancel_contacts();
            self.setState(State::Failed);
            return;
        };
        let bounds = view.bounds();
        let flipped = view.isFlipped();
        let touches = event.touchesMatchingPhase_inView(native, None);
        let input = self.ivars();
        let state = {
            let mut contacts = input.contacts.borrow_mut();
            let was_empty = contacts.active.is_empty();
            for touch in touches.iter().filter(|t| t.r#type() == NSTouchType::Direct) {
                let point = touch.locationInView(Some(&view));
                let pos = position(point, bounds, flipped);
                if pos.is_finite()
                    && let Some(sample) = contacts.record(touch.identity(), phase, pos)
                {
                    contacts.last = point;
                    input.display.0.borrow_mut().push_back(sample);
                }
            }
            match (was_empty, contacts.active.is_empty()) {
                (true, true) => State::Failed,
                (true, false) => State::Began,
                (false, true) => State::Ended,
                (false, false) => State::Changed,
            }
        };
        self.setState(state);
    }

    fn cancel_contacts(&self) {
        let input = self.ivars();
        let mut contacts = input.contacts.borrow_mut();
        if !contacts.active.is_empty() {
            input
                .display
                .0
                .borrow_mut()
                .extend(contacts.active.drain(..).map(|(_, sample)| Sample {
                    phase: TouchPhase::Cancel,
                    ..sample
                }));
            input.ctx.request_repaint();
        }
    }
}

#[cfg(test)]
impl super::TouchInput {
    pub(crate) fn queue_mac_contact(&self, finger: u64, phase: TouchPhase, pos: egui::Pos2) {
        self.display.0.borrow_mut().push_back(Sample {
            id: TouchId(finger),
            phase,
            pos,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::TouchInput;
    use super::*;
    use egui::{TouchPhase::*, pos2};
    use objc2_foundation::{NSSize, NSString};

    #[test]
    fn mac_contacts_follow_identity_across_callbacks_and_ignore_duplicates() {
        let identity = |name| {
            // SAFETY: An NSString is an Objective-C object, like NSTouch.identity.
            unsafe { Retained::cast_unchecked(NSString::from_str(name)) }
        };
        let mut contacts = Contacts::default();
        let p = pos2(58., 72.);
        let mut record = |key, phase| contacts.record(identity(key), phase, p).map(|s| s.id);
        let a = record("first", Start).unwrap();
        let b = record("second", Start).unwrap();
        assert_ne!(a, b);
        assert_eq!(record("first", Start), None);
        assert_eq!(record("first", Move), Some(a));
        assert_eq!(record("first", End), Some(a));
        assert_eq!(record("first", Move), None);
        assert_eq!(record("second", End), Some(b));
        assert!(contacts.active.is_empty());
    }

    #[test]
    fn mac_screen_coordinates_use_view_origin_orientation_and_ui_zoom_once() {
        let bounds = NSRect::new(NSPoint::new(10., 20.), NSSize::new(800., 600.));
        let p = position(NSPoint::new(250., 100.), bounds, true);
        assert_eq!(p, pos2(240., 80.));
        assert_eq!(p, position(NSPoint::new(250., 540.), bounds, false));
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.25);
        let _ = ctx.run(Default::default(), |_| {});
        let mut touch = TouchInput::default();
        touch.queue_mac_contact(1, Start, p);
        let mut raw = egui::RawInput::default();
        touch.prepare(&ctx, &mut raw);
        let _ = ctx.run(raw, |ctx| {
            ctx.input(|i| {
                assert_eq!(i.pointer.press_origin(), Some(pos2(192., 64.)));
                assert!(i.any_touches());
            })
        });
    }

    #[test]
    fn mac_multi_finger_cancel_and_focus_loss_clear_the_pending_tap() {
        let ctx = egui::Context::default();
        let mut touch = TouchInput::default();
        let p = pos2(80., 70.);
        for focus_loss in [false, true] {
            touch.queue_mac_contact(1, Start, p);
            if !focus_loss {
                touch.queue_mac_contact(2, Start, pos2(110., 70.));
                touch.queue_mac_contact(2, Cancel, pos2(110., 70.));
                touch.queue_mac_contact(1, Cancel, p);
            } else {
                touch.queue_mac_contact(1, End, p);
            }
            for frame in 0..3 {
                let mut raw = egui::RawInput {
                    focused: !(focus_loss && frame == 1),
                    ..Default::default()
                };
                touch.prepare(&ctx, &mut raw);
                let _ = ctx.run(raw, |ctx| {
                    ctx.input(|i| {
                        assert!(!i.pointer.any_click());
                        if frame > 0 {
                            assert!(!i.any_touches() && !i.pointer.primary_down());
                        }
                    })
                });
            }
        }
    }
}
