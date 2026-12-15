use nsh_core::prelude::*;

pub(super) fn vertical(target: ElementRef) -> nsh_core::element::Scroll {
    let view = scroll().element_ref(&target).smooth_wheel(true);
    #[cfg(target_os = "linux")]
    let view = {
        linux::touchpad(target);
        view.wheel_line_height(px(64.))
    };
    view
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use nsh_core::scroll::{projected, rate};
    use nsh_platform_linux::gtk4::{self as gtk, gdk, glib, prelude::*};
    use std::{cell::Cell, rc::Rc};

    const TOUCHPAD_GAIN: f32 = 2.;
    const MIN_FLING_PX_PER_SECOND: f32 = 50.;

    enum Motion {
        Move(f32),
        Release(f32),
    }

    pub(super) fn touchpad(target: ElementRef) {
        let viewport = Rc::new(Cell::new((0., 0.)));
        watch_scroll(move || target.node(), {
            let viewport = viewport.clone();
            move |e| {
                let limit = (e.content_size.height.0 - e.size.height.0).max(0.);
                viewport.set((e.offset.y.0, limit));
            }
        });
        spawn(async move {
            next_frame().await;
            let Some(node) = target.node() else { return };
            let (tx, rx) = async_channel::unbounded();
            let _ = run_on_main_thread(move || listen(node, tx)).await;
            let mut position = None;
            while let Ok(motion) = rx.recv().await {
                match motion {
                    Motion::Move(dy) => {
                        let (offset, limit) = viewport.get();
                        let y = (position.unwrap_or(offset) + dy * TOUCHPAD_GAIN).clamp(0., limit);
                        position = Some(y);
                        target.scroll_to_offset(px(y), false);
                    }
                    Motion::Release(speed) => {
                        if let Some(y) = position.take()
                            && speed.abs() > MIN_FLING_PX_PER_SECOND
                            && !reduce_motion()
                        {
                            let velocity = speed * TOUCHPAD_GAIN / 1000.;
                            let end = projected(px(y), velocity, rate(&Default::default()));
                            target.scroll_to_offset(end, true);
                        }
                    }
                }
            }
        });
    }

    fn listen(node: nsh_core::NodeId, tx: async_channel::Sender<Motion>) {
        let Some(view) = nsh_platform_linux::native_view(node) else {
            return;
        };
        let Some(window) = view.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let hover = gtk::EventControllerMotion::new();
        view.add_controller(hover.clone());
        let controller = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::BOTH_AXES | gtk::EventControllerScrollFlags::KINETIC,
        );
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);
        let reading = Rc::new(Cell::new(None));
        controller.connect_scroll({
            let reading = reading.clone();
            let tx = tx.clone();
            move |controller, dx, dy| {
                if controller.unit() != gdk::ScrollUnit::Surface {
                    return glib::Propagation::Proceed;
                }
                let vertical = reading
                    .get()
                    .unwrap_or_else(|| hover.contains_pointer() && dy.abs() > dx.abs());
                reading.set(Some(vertical));
                if vertical && tx.try_send(Motion::Move(dy as f32)).is_ok() {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        });
        controller.connect_decelerate(move |_, _, vy| {
            if reading.take() == Some(true) {
                let _ = tx.try_send(Motion::Release(vy as f32));
            }
        });
        window.add_controller(controller.clone());
        let window = window.downgrade();
        view.connect_destroy(move |_| {
            if let Some(window) = window.upgrade() {
                window.remove_controller(&controller);
            }
        });
    }
}
