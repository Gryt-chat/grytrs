use std::cell::RefCell;

use gpui::{prelude::*, px, AnyElement, App, Context, Entity, StyleRefinement, Window};

struct Held {
    view: Entity<Slotted>,
    key: u64,
}

struct Slotted {
    slot: Option<AnyElement>,
}

impl Render for Slotted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.slot.take().unwrap_or_else(|| gpui::div().into_any_element())
    }
}

pub struct Cache {
    held: RefCell<Option<Held>>,
    probe: &'static str,
}

impl Cache {
    pub const fn new(probe: &'static str) -> Self {
        Cache { held: RefCell::new(None), probe }
    }

    pub fn wrap(&self, content: AnyElement, key: u64, live: bool, fixed: Option<StyleRefinement>, cx: &mut App) -> AnyElement {
        let (view, steady) = {
            let mut held = self.held.borrow_mut();
            if let Some(h) = held.as_ref().filter(|h| !live && h.key == key) {
                (h.view.clone(), true)
            } else {
                let view = cx.new(|_| Slotted { slot: None });
                *held = Some(Held { view: view.clone(), key });
                (view, false)
            }
        };
        view.update(cx, |v, _| v.slot = Some(content));
        let style = fixed.or_else(|| {
            let b = crate::probe::bounds(self.probe)?;
            Some(StyleRefinement::default().w(px(f32::from(b.size.width))).h(px(f32::from(b.size.height))).flex_none())
        });
        match style {
            Some(style) if steady => view.cached(style).into_any_element(),
            _ => view.into_any_element(),
        }
    }
}
