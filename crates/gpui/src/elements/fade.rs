use std::time::Duration;

use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

/// Wraps `child` so that when it is no longer rendered, what it last painted stays on screen and fades out over
/// `duration` instead of vanishing. `id` must stay the same from frame to frame, or every frame counts as a removal.
/// The fading copy is drawn over the window and takes no input. Under reduced motion it vanishes at once.
pub fn fade_out_when_removed(
    id: impl Into<ElementId>,
    duration: Duration,
    child: impl IntoElement,
) -> FadeOutWhenRemoved {
    FadeOutWhenRemoved {
        id: id.into(),
        duration,
        child: Some(child.into_any_element()),
    }
}

/// An element that fades out after it is removed. See [`fade_out_when_removed`].
pub struct FadeOutWhenRemoved {
    id: ElementId,
    duration: Duration,
    child: Option<AnyElement>,
}

impl IntoElement for FadeOutWhenRemoved {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for FadeOutWhenRemoved {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut child = self.child.take().expect("request_layout runs once");
        (child.request_layout(window, cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let id = id.expect("a fading element has an id");
        let duration = if cx.reduce_motion() {
            Duration::ZERO
        } else {
            self.duration
        };
        window.paint_fading_out_when_removed(id, duration, |window| child.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use crate::{
        AnyWindowHandle, AppContext as _, Context, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, Window, div, fade_out_when_removed, px, red,
    };

    const FADE: Duration = Duration::from_millis(200);

    struct Menu {
        shown: Rc<Cell<bool>>,
    }

    impl Render for Menu {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children(
                self.shown
                    .get()
                    .then(|| fade_out_when_removed("menu", FADE, div().size(px(40.)).bg(red()))),
            )
        }
    }

    /// Draws a frame and returns the alpha of each red square in it.
    fn red_squares(cx: &mut TestAppContext, window: AnyWindowHandle) -> Vec<f32> {
        cx.update_window(window, |_, window, cx| {
            window.draw(cx).clear();
            window
                .rendered_frame
                .scene
                .quads
                .iter()
                .filter_map(|quad| quad.background.as_solid())
                .filter(|color| color.h == red().h && color.s == red().s)
                .map(|color| color.a)
                .collect()
        })
        .unwrap()
    }

    fn menu_window(cx: &mut TestAppContext) -> (AnyWindowHandle, Rc<Cell<bool>>) {
        let shown = Rc::new(Cell::new(true));
        let window = cx.add_window({
            let shown = shown.clone();
            move |_, _| Menu { shown }
        });
        (window.into(), shown)
    }

    #[test]
    fn a_removed_element_fades_out_and_then_is_gone() {
        let mut cx = TestAppContext::single();
        let (window, shown) = menu_window(&mut cx);
        assert_eq!(red_squares(&mut cx, window), [1.]);

        shown.set(false);
        assert_eq!(red_squares(&mut cx, window), [1.], "it stays as it leaves");

        cx.executor().advance_clock(FADE / 2);
        let halfway = red_squares(&mut cx, window);
        assert_eq!(halfway.len(), 1);
        assert!(
            0. < halfway[0] && halfway[0] < 0.5,
            "halfway it is faint: {halfway:?}"
        );

        cx.executor().advance_clock(FADE);
        assert_eq!(red_squares(&mut cx, window), [] as [f32; 0]);
    }

    #[test]
    fn an_element_that_returns_while_fading_shows_once_at_full_strength() {
        let mut cx = TestAppContext::single();
        let (window, shown) = menu_window(&mut cx);
        red_squares(&mut cx, window);
        shown.set(false);
        red_squares(&mut cx, window);
        cx.executor().advance_clock(FADE / 2);
        red_squares(&mut cx, window);

        shown.set(true);
        assert_eq!(red_squares(&mut cx, window), [1.]);
        cx.executor().advance_clock(FADE);
        assert_eq!(red_squares(&mut cx, window), [1.]);
    }

    #[test]
    fn an_element_still_shown_never_leaves_a_copy() {
        let mut cx = TestAppContext::single();
        let (window, _) = menu_window(&mut cx);
        for _ in 0..3 {
            assert_eq!(red_squares(&mut cx, window), [1.]);
        }
    }
}
