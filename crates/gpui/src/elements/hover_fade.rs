use std::time::Duration;

use scheduler::Instant;

use crate::{Fill, Hsla, Rgba, Style};

/// How far an element has eased toward its hover look, kept between frames so hover colors blend in and out over
/// [`App::hover_fade`](crate::App::hover_fade) instead of switching.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HoverFade {
    hovered: bool,
    from: f32,
    since: Instant,
    /// Which hover styles made up the hover look the last time the element was hovered, so it fades out of that look.
    lit: Lit,
}

/// Which of an element's hover styles apply: its group's, its own, or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lit {
    pub(crate) group: bool,
    pub(crate) element: bool,
}

impl Lit {
    pub(crate) fn any(self) -> bool {
        self.group || self.element
    }
}

impl HoverFade {
    pub(crate) fn new(lit: Lit, now: Instant) -> Self {
        Self {
            hovered: lit.any(),
            from: if lit.any() { 1. } else { 0. },
            since: now,
            lit,
        }
    }

    /// Notes whether the element is hovered at `now`, starting a fade from wherever it is when that changes.
    pub(crate) fn aim(&mut self, lit: Lit, now: Instant, duration: Duration) {
        if lit.any() != self.hovered {
            self.from = self.amount(now, duration);
            self.hovered = lit.any();
            self.since = now;
        }
        if lit.any() {
            self.lit = lit;
        }
    }

    /// The hover styles to blend toward.
    pub(crate) fn lit(&self) -> Lit {
        self.lit
    }

    /// How much of the hover look shows at `now`, from 0 to 1, before easing.
    pub(crate) fn amount(&self, now: Instant, duration: Duration) -> f32 {
        let to = if self.hovered { 1. } else { 0. };
        let gone = now.duration_since(self.since).as_secs_f32() / duration.as_secs_f32();
        self.from + (to - self.from) * gone.clamp(0., 1.)
    }

    pub(crate) fn settled(&self, now: Instant, duration: Duration) -> bool {
        let to = if self.hovered { 1. } else { 0. };
        self.amount(now, duration) == to
    }
}

/// `rest` with its background, border, text color and opacity moved `amount` of the way to `hovered`'s, eased so the
/// change starts and ends gently. Everything else comes from `hovered` once the fade is past half way.
pub(crate) fn blend(rest: &Style, hovered: &Style, amount: f32) -> Style {
    let eased = amount * amount * (3. - 2. * amount);
    let mut style = if eased < 0.5 {
        rest.clone()
    } else {
        hovered.clone()
    };
    style.background = blend_fill(rest.background.as_ref(), hovered.background.as_ref(), eased);
    style.border_color = blend_color(rest.border_color, hovered.border_color, eased);
    style.text.color = blend_color(rest.text.color, hovered.text.color, eased);
    style.opacity = match (rest.opacity, hovered.opacity) {
        (None, None) => None,
        (from, to) => Some(mix(from.unwrap_or(1.), to.unwrap_or(1.), eased)),
    };
    style
}

fn blend_fill(rest: Option<&Fill>, hovered: Option<&Fill>, amount: f32) -> Option<Fill> {
    let solid = |fill: Option<&Fill>| match fill {
        None => Some(None),
        Some(Fill::Color(background)) => background.as_solid().map(Some),
    };
    match (solid(rest), solid(hovered)) {
        (Some(from), Some(to)) => blend_color(from, to, amount).map(Fill::from),
        _ if amount < 0.5 => rest.cloned(),
        _ => hovered.cloned(),
    }
}

/// Mixes two colors in RGB, treating a missing one as the other made fully clear.
fn blend_color(rest: Option<Hsla>, hovered: Option<Hsla>, amount: f32) -> Option<Hsla> {
    let (from, to) = match (rest, hovered) {
        (None, None) => return None,
        (Some(from), Some(to)) => (from, to),
        (Some(from), None) => (from, Hsla { a: 0., ..from }),
        (None, Some(to)) => (Hsla { a: 0., ..to }, to),
    };
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    Some(Hsla::from(Rgba {
        r: mix(from.r, to.r, amount),
        g: mix(from.g, to.g, amount),
        b: mix(from.b, to.b, amount),
        a: mix(from.a, to.a, amount),
    }))
}

fn mix(from: f32, to: f32, amount: f32) -> f32 {
    from + (to - from) * amount
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::{
        Context, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Render, Rgba,
        Styled as _, TestAppContext, VisualTestContext, Window, blue, div, point, px, red,
    };

    const FADE: Duration = Duration::from_millis(200);

    struct Row;

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .id("row")
                    .size(px(40.))
                    .bg(blue())
                    .hover(|style| style.bg(red())),
            )
        }
    }

    /// Draws a frame and returns how red the row is, from 0 (its blue at rest) to 1 (its red hover).
    fn redness(cx: &mut VisualTestContext) -> f32 {
        cx.update(|window, cx| {
            window.draw(cx).clear();
            let quad = window
                .rendered_frame
                .scene
                .quads
                .last()
                .expect("the row is drawn");
            Rgba::from(quad.background.as_solid().expect("a solid row")).r
        })
    }

    fn row(cx: &mut TestAppContext, fade: Duration) -> &mut VisualTestContext {
        cx.update(|cx| cx.set_hover_fade(fade));
        let (_, cx) = cx.add_window_view(|_, _| Row);
        redness(cx);
        cx
    }

    fn hover(cx: &mut VisualTestContext, on: bool) {
        let x = if on { 20. } else { 200. };
        cx.simulate_mouse_move(point(px(x), px(20.)), None, Modifiers::default());
    }

    #[test]
    fn hover_colors_blend_in_and_back_out() {
        let mut cx = TestAppContext::single();
        let cx = row(&mut cx, FADE);
        assert_eq!(redness(cx), 0.);

        hover(cx, true);
        redness(cx);
        cx.executor().advance_clock(FADE / 2);
        let halfway = redness(cx);
        assert!(0.1 < halfway && halfway < 0.9, "halfway in: {halfway}");
        cx.executor().advance_clock(FADE);
        assert_eq!(redness(cx), 1.);

        hover(cx, false);
        redness(cx);
        cx.executor().advance_clock(FADE / 2);
        let halfway = redness(cx);
        assert!(0.1 < halfway && halfway < 0.9, "halfway out: {halfway}");
        cx.executor().advance_clock(FADE);
        assert_eq!(redness(cx), 0.);
    }

    #[test]
    fn leaving_part_way_in_turns_back_from_where_it_got_to() {
        let mut cx = TestAppContext::single();
        let cx = row(&mut cx, FADE);
        hover(cx, true);
        redness(cx);
        cx.executor().advance_clock(FADE / 4);
        let reached = redness(cx);

        hover(cx, false);
        let turned = redness(cx);
        assert!(
            (turned - reached).abs() < 0.05,
            "no jump: {reached} then {turned}"
        );
        cx.executor().advance_clock(FADE);
        assert_eq!(redness(cx), 0.);
    }

    #[test]
    fn without_a_hover_fade_hover_colors_switch_at_once() {
        let mut cx = TestAppContext::single();
        let cx = row(&mut cx, Duration::ZERO);
        hover(cx, true);
        assert_eq!(redness(cx), 1.);
        hover(cx, false);
        assert_eq!(redness(cx), 0.);
    }
}
