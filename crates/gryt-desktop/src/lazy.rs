use gpui::{AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Size, Style, Window};

// A fixed-size slot whose child is built, laid out and painted only while the slot is inside the clip.
pub struct Lazy {
    size: Size<Pixels>,
    build: Option<Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>>,
}

pub fn lazy(size: Size<Pixels>, build: impl FnOnce(&mut Window, &mut App) -> AnyElement + 'static) -> Lazy {
    Lazy { size, build: Some(Box::new(build)) }
}

impl gpui::IntoElement for Lazy {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Lazy {
    type RequestLayoutState = ();
    type PrepaintState = Option<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size = self.size.map(Into::into);
        style.flex_shrink = 0.0;
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        if !window.content_mask().bounds.intersects(&bounds) {
            return None;
        }
        let mut child = (self.build.take()?)(window, cx);
        child.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        Some(child)
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), child: &mut Option<AnyElement>, window: &mut Window, cx: &mut App) {
        if let Some(child) = child {
            child.paint(window, cx);
        }
    }
}
