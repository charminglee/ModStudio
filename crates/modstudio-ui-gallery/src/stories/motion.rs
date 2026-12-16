use super::{code, hex, panel};
use crate::app::Gallery;
use gpui::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window, div, px,
};
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};
use modstudio_ui_kit::motion::{Motion, ScalarTransition, fade, mix_color, scale, slide};
use modstudio_ui_kit::theme::{ResolvedTheme, ThemeManager};

#[cfg(test)]
#[path = "../tests/stories/motion.rs"]
mod tests;

#[derive(Clone, Copy, Default, PartialEq)]
enum Preset {
    #[default]
    Slide,
    Enter,
    Accent,
}

impl Preset {
    fn resolve(self, t: &ResolvedTheme) -> (Motion, &'static str) {
        match self {
            Self::Slide => (t.motion.slide, "slide"),
            Self::Enter => (t.motion.enter, "enter"),
            Self::Accent => (t.motion.accent_pop, "accent_pop"),
        }
    }
}

pub struct MotionStory {
    preset: Preset,
    value: ScalarTransition,
}

impl Default for MotionStory {
    fn default() -> Self {
        Self {
            preset: Preset::Slide,
            value: ScalarTransition::new(1.0),
        }
    }
}

impl MotionStory {
    fn play(&mut self, reverse: bool, cx: &gpui::App) {
        let (selected, _) = self.preset.resolve(ThemeManager::current(cx));
        let target = if reverse {
            1.0 - self.value.target()
        } else {
            self.value.snap(0.);
            1.
        };
        self.value
            .set_target(target, selected, cx.background_executor().now());
    }

    pub fn render(
        &mut self,
        t: &ResolvedTheme,
        window: &Window,
        cx: &Context<Gallery>,
    ) -> impl IntoElement + use<> {
        let now = cx.background_executor().now();
        if self.value.advance(now) && window.visibility().is_visible() {
            window.request_animation_frame();
        }
        let progress = self.value.value(now);
        let c = t.colors;
        let d = t.dimensions;
        let choices = [
            (Preset::Slide, "标准"),
            (Preset::Enter, "舒缓"),
            (Preset::Accent, "强调"),
        ];
        let (_, token) = self.preset.resolve(t);
        let options =
            div()
                .flex()
                .flex_wrap()
                .gap(d.gap)
                .children(
                    choices
                        .into_iter()
                        .enumerate()
                        .map(|(index, (preset, name))| {
                            let (motion, _) = preset.resolve(t);
                            Button::new(("motion-preset", index))
                                .label(format!("{name}　{} ms", motion.duration.as_millis()))
                                .size(ButtonSize::Small)
                                .variant(if self.preset == preset {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.motion.preset = preset;
                                    this.motion.play(false, cx);
                                    cx.notify();
                                }))
                        }),
                );
        let opacity = fade(progress);
        let offset = slide(-108., progress);
        let factor = scale(0.45, progress);
        let color = mix_color(c.inverse, c.accent, progress);
        let tracks = [
            (
                "淡入",
                div()
                    .text_color(c.accent)
                    .font_weight(t.typography.bold)
                    .child("Mod Studio")
                    .opacity(opacity),
                format!("{:.0}％", opacity * 100.),
            ),
            (
                "位移",
                div()
                    .w(px(42.))
                    .h(px(8.))
                    .rounded_full()
                    .bg(c.accent)
                    .relative()
                    .left(px(offset)),
                format!("{} px", offset.round() as i32),
            ),
            (
                "缩放",
                div()
                    .size(px(28. * factor))
                    .rounded(d.control_radius)
                    .bg(c.accent),
                format!("{:.0}％", factor * 100.),
            ),
            (
                "颜色",
                div().w(px(76.)).h(px(22.)).rounded_full().bg(color),
                hex(color),
            ),
        ];
        let lanes =
            div()
                .flex()
                .flex_col()
                .gap(d.gap)
                .children(
                    tracks
                        .into_iter()
                        .enumerate()
                        .map(|(index, (title, mark, value))| {
                            div()
                                .flex()
                                .gap(d.padding)
                                .items_center()
                                .child(div().text_color(c.text_muted).child(title))
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(40.))
                                        .rounded(d.control_radius)
                                        .bg(c.canvas)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(mark.id(("motion-mark", index))),
                                )
                                .child(
                                    div()
                                        .w(px(64.))
                                        .font_family(t.typography.mono_family)
                                        .text_size(t.typography.mono)
                                        .text_right()
                                        .child(value),
                                )
                        }),
                );
        let actions = div()
            .flex()
            .items_center()
            .gap(d.gap)
            .child(
                Button::new("motion-play")
                    .label("重新播放")
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.motion.play(false, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("motion-reverse")
                    .label("反向")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.motion.play(true, cx);
                        cx.notify();
                    })),
            );
        let target = self.value.target();
        let sample = format!(
            r#"let now = cx.background_executor().now();
let motion = ThemeManager::current(cx).motion.{token};
self.value.set_target({target:.1}, motion, now);
let t = self.value.value(now);
let color = mix_color(c.inverse, c.accent, t);
if self.value.advance(now) && window.visibility().is_visible() {{
    window.request_animation_frame();
}}"#
        );
        div()
            .flex()
            .flex_col()
            .gap(d.padding)
            .child(
                panel(t, "过渡预设")
                    .child(options)
                    .child(lanes)
                    .child(actions),
            )
            .child(code(t, sample))
    }
}
