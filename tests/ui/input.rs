#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    use std::{fs::File, io, os::fd::AsFd, time::Instant};
    use wayland_client::{
        Connection, Dispatch, QueueHandle, delegate_noop,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{
            wl_pointer::{Axis, AxisSource, ButtonState},
            wl_registry,
            wl_seat::WlSeat,
        },
    };
    use wayland_protocols_wlr::virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
        zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    };

    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
        zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
        zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
    };

    struct State;
    delegate_noop!(State: ignore WlSeat);
    delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
    delegate_noop!(State: ZwpVirtualKeyboardV1);
    delegate_noop!(State: ZwlrVirtualPointerManagerV1);
    delegate_noop!(State: ZwlrVirtualPointerV1);
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<State>(&connection)?;
    let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&queue.handle(), 1..=2, ())?;
    let pointer = manager.create_virtual_pointer(None, &queue.handle(), ());
    let seat: WlSeat = globals.bind(&queue.handle(), 1..=7, ())?;
    let keyboards: ZwpVirtualKeyboardManagerV1 = globals.bind(&queue.handle(), 1..=1, ())?;
    let keyboard = keyboards.create_virtual_keyboard(&seat, &queue.handle(), ());
    let map = File::open(std::env::args_os().nth(1).expect("需要键盘映射文件"))?;
    keyboard.keymap(1, map.as_fd(), map.metadata()?.len() as u32);
    let start = Instant::now();
    for line in io::stdin().lines() {
        let line = line?;
        let time = start.elapsed().as_millis() as u32;
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["move", x, y, width, height] => {
                pointer.motion_absolute(
                    time,
                    x.parse()?,
                    y.parse()?,
                    width.parse()?,
                    height.parse()?,
                );
                pointer.frame();
            }
            [action @ ("press" | "release"), button] => {
                let state = if *action == "press" {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                pointer.button(time, button.parse()?, state);
                pointer.frame();
            }
            ["wheel", steps, modifiers] => {
                let steps: i32 = steps.parse()?;
                keyboard.modifiers(modifiers.parse()?, 0, 0, 0);
                pointer.axis_source(AxisSource::Wheel);
                pointer.axis_discrete(time, Axis::VerticalScroll, 15. * f64::from(steps), steps);
                pointer.frame();
                keyboard.modifiers(0, 0, 0, 0);
            }
            ["key", code, modifiers] => {
                let code = code.parse()?;
                keyboard.modifiers(modifiers.parse()?, 0, 0, 0);
                keyboard.key(time, code, 1);
                keyboard.key(time, code, 0);
                keyboard.modifiers(0, 0, 0, 0);
            }
            _ => anyhow::bail!("未知输入操作 {line}"),
        }
        connection.roundtrip()?;
        println!("ok");
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
