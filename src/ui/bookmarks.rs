use ely_nsh_base::{
    motion::{animate, state_transition},
    tokens::{color, font, motion, radius, size, space, stroke, text as type_scale},
};
use nsh_core::{PointerEvents, TransformKind, prelude::*};
use std::{cell::Cell, rc::Rc};

pub fn bookmark_list(
    entries: impl ExactSizeIterator<Item = (String, usize)>,
    current: Memo<Option<usize>>,
    on_jump: impl Fn(usize) + 'static,
) -> impl IntoElement {
    let title = format!("共 {} 项", entries.len());
    let frames = signal(vec![None::<Bounds<Points>>; entries.len()]);
    let active_frame = computed(move || current.get().and_then(|i| frames.with(|rows| rows[i])));
    let top = animated_value(0.);
    let scale = animated_value(0.);
    let initial = current.get_untracked();
    let target = element_ref();
    let opening = Cell::new(initial.is_some());
    effect(move || {
        let Some(frame) = active_frame.get() else {
            scale.set(0.);
            return;
        };
        let y = frame.origin.y.0;
        let height = frame.size.height.0 / stroke::BORDER.0;
        if opening.replace(false) {
            top.set(y);
            scale.set(height);
            target.reveal(
                RevealOptions::default()
                    .vertical(ScrollAlignment::Center)
                    .animated(false),
            );
        } else {
            animate(&top, y, motion::BASE, motion::OUT);
            animate(&scale, height, motion::BASE, motion::OUT);
        }
    });

    let on_jump = Rc::new(on_jump);
    let rows = entries.enumerate().map(|(i, (name, depth))| {
        let selected = move || current.get() == Some(i);
        let label = SharedString::from(name);
        let accessible_name = label.clone();
        let on_jump = on_jump.clone();
        state_transition(nsh_base::link())
            .when(initial == Some(i), |row| row.element_ref(&target))
            .current(selected)
            .accessibility_label(move || {
                Some(if selected() {
                    SharedString::from(format!("当前：{accessible_name}"))
                } else {
                    accessible_name.clone()
                })
            })
            .on_press(move || on_jump(i))
            .on_layout(move |frame: &Bounds<Points>| frames.update(|rows| rows[i] = Some(*frame)))
            .flex_row()
            .items_center()
            .min_h(size::CONTROL_SMALL)
            .pl(space::S3 * (1 + depth.min(6)) as f32)
            .pr(space::S2)
            .rounded(radius::MICRO)
            .bg(move || {
                if selected() {
                    super::selected_fill()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(|s| s.bg(color::muted))
            .active(|s| s.bg(color::border))
            .focus_visible(|s| s.outline(stroke::FOCUS).outline_color(color::ring))
            .child(
                text(label)
                    .flex_1()
                    .font_family(font::GROTESK)
                    .font_weight(FontWeight(type_scale::BODY.weight))
                    .text_size(type_scale::BODY.size)
                    .line_height(type_scale::BODY.line_height)
                    .text_color(move || {
                        if selected() {
                            color::foreground()
                        } else {
                            color::muted_foreground()
                        }
                    }),
            )
    });
    scroll().flex_1().child(
        view()
            .accessible(true)
            .role(AccessibilityRole::Navigation)
            .label(title.clone())
            .p(space::S4)
            .gap(space::S2)
            .child(
                super::muted_text(title)
                    .pb(space::S1)
                    .border_b(stroke::HAIRLINE)
                    .border_color(super::hairline),
            )
            .child(
                view()
                    .relative()
                    .border_l(stroke::HAIRLINE)
                    .border_color(super::hairline)
                    .children(rows)
                    .child(
                        view()
                            .absolute()
                            .top(space::S0)
                            .left(space::S0)
                            .w(stroke::FOCUS)
                            .h(stroke::BORDER)
                            .bg(color::accent)
                            .origin_top_left()
                            .bind_translate_y(&top)
                            .bind_transform(TransformKind::ScaleY, &scale)
                            .pointer_events(PointerEvents::None),
                    ),
            ),
    )
}
