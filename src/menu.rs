//! The menu: shadcn/ui's command menu in a dialog, drawn over a full-screen overlay.
//!
//! Sizes follow the classic ("vega") style of shadcn/ui's `Command` and `Dialog`: a panel a
//! third of the way down the screen, `rounded-xl p-1` with a `ring-1 ring-foreground/10`;
//! a search field `h-8 rounded-lg bg-input/30`; rows `px-2 py-1.5 text-sm rounded-lg`, the
//! chosen one `bg-muted`; group headings `px-2 py-1.5 text-xs font-medium`.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use async_channel::Sender;
use gpui::{
    Animation, AnimationExt, App, Context, Entity, Focusable, FontWeight,
    HighlightStyle, ImageSource, KeyBinding, MouseButton, MouseDownEvent, Render, ScrollStrategy,
    SharedString, StyledText, UniformListScrollHandle, Window, actions, div, ease_out_quint, img,
    prelude::*, px, svg, uniform_list,
};

use crate::entry::{Entry, Icon};
use crate::input::TextInput;
use crate::matcher::{self, Matched};
use crate::theme::{Theme, fade};

actions!(
    menu,
    [SelectNext, SelectPrevious, SelectNextPage, SelectPreviousPage, Confirm, ConfirmTyped, ConfirmInTerminal, Cancel]
);

const CONTEXT: &str = "Menu";

/// `h-8` + `py-1.5` text rows: 20 pixels of text and 6 above and below.
const ROW_HEIGHT: f32 = 32.;
const TEXT_SIZE: f32 = 14.;
const LINE_HEIGHT: f32 = 20.;
/// Line icons are `size-4`; application and window icons get a little more room.
const LINE_ICON: f32 = 16.;
/// Images are made at this size exactly, so they are drawn pixel for pixel.
const APP_ICON: f32 = crate::icon::SIZE;

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, context),
        KeyBinding::new("ctrl-n", SelectNext, context),
        KeyBinding::new("ctrl-j", SelectNext, context),
        KeyBinding::new("tab", SelectNext, context),
        KeyBinding::new("up", SelectPrevious, context),
        KeyBinding::new("ctrl-p", SelectPrevious, context),
        KeyBinding::new("ctrl-k", SelectPrevious, context),
        KeyBinding::new("shift-tab", SelectPrevious, context),
        KeyBinding::new("pagedown", SelectNextPage, context),
        KeyBinding::new("pageup", SelectPreviousPage, context),
        KeyBinding::new("enter", Confirm, context),
        KeyBinding::new("shift-enter", ConfirmTyped, context),
        KeyBinding::new("ctrl-enter", ConfirmInTerminal, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("ctrl-g", Cancel, context),
        KeyBinding::new("ctrl-[", Cancel, context),
    ]);
}

/// How the menu ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// A row was chosen; `terminal` asks for it to run in a terminal.
    Chosen { index: usize, terminal: bool },
    /// The typed text, used as it is: nothing matched, or Shift+Enter.
    Typed { text: String, terminal: bool },
    Cancelled,
}

/// Everything a menu shows.
pub struct Spec {
    pub entries: Arc<Vec<Entry>>,
    /// Score added to each entry, from history.
    pub bonus: Vec<u32>,
    pub heading: Option<SharedString>,
    pub placeholder: SharedString,
    pub query: String,
    pub lines: usize,
    pub theme: Theme,
    pub font_family: SharedString,
    pub width: f32,
    pub overlay: gpui::Hsla,
}

pub struct Menu {
    spec: Spec,
    input: Entity<TextInput>,
    matched: Vec<Matched>,
    selected: usize,
    last_query: String,
    scroll: UniformListScrollHandle,
    outcome: Option<Sender<Outcome>>,
    focused_once: bool,
}

impl Menu {
    pub fn new(spec: Spec, outcome: Sender<Outcome>, cx: &mut Context<Self>) -> Self {
        let theme = spec.theme;
        let placeholder = spec.placeholder.clone();
        let query = spec.query.clone();
        let input = cx.new(|cx| {
            TextInput::new(placeholder, theme.muted_foreground, fade(theme.popover_foreground, 0.2), &query, cx)
        });
        // No closing when the window loses the focus: GPUI cannot tell a real loss from the
        // window manager's grab around a key binding, which closed the menu the moment the
        // keys were let go. The menu holds the keyboard and covers the screen instead.
        cx.observe(&input, |menu, _, cx| menu.refilter(cx)).detach();

        let matched = matcher::filter(&spec.entries, &query, &spec.bonus);
        Self {
            spec,
            input,
            matched,
            selected: 0,
            last_query: query,
            scroll: UniformListScrollHandle::new(),
            outcome: Some(outcome),
            focused_once: false,
        }
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_string();
        if query == self.last_query {
            return;
        }
        self.matched = matcher::filter(&self.spec.entries, &query, &self.spec.bonus);
        self.last_query = query;
        self.select(0, cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.matched.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn step(&mut self, by: isize, wrap: bool, cx: &mut Context<Self>) {
        let count = self.matched.len() as isize;
        if count == 0 {
            return;
        }
        let target = self.selected as isize + by;
        let target = if wrap { target.rem_euclid(count) } else { target.clamp(0, count - 1) };
        self.select(target as usize, cx);
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, true, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, true, cx);
    }

    fn select_next_page(&mut self, _: &SelectNextPage, _: &mut Window, cx: &mut Context<Self>) {
        self.step(self.spec.lines as isize, false, cx);
    }

    fn select_previous_page(&mut self, _: &SelectPreviousPage, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-(self.spec.lines as isize), false, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(false, window, cx);
    }

    fn confirm_in_terminal(&mut self, _: &ConfirmInTerminal, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(true, window, cx);
    }

    /// The chosen row, or the typed text when nothing matches.
    fn choose(&mut self, terminal: bool, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = match self.matched.get(self.selected) {
            Some(matched) => Outcome::Chosen { index: matched.index, terminal },
            None => Outcome::Typed { text: self.last_query.clone(), terminal },
        };
        self.finish(outcome, window, cx);
    }

    fn confirm_typed(&mut self, _: &ConfirmTyped, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = Outcome::Typed { text: self.last_query.clone(), terminal: false };
        self.finish(outcome, window, cx);
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(Outcome::Cancelled, window, cx);
    }

    /// Report how the menu ended, once, and close it.
    fn finish(&mut self, outcome: Outcome, window: &mut Window, _: &mut Context<Self>) {
        if let Some(sender) = self.outcome.take() {
            sender.try_send(outcome).ok();
            window.remove_window();
        }
    }

    fn row(&self, position: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = self.spec.theme;
        let matched = &self.matched[position];
        let entry = &self.spec.entries[matched.index];
        let selected = position == self.selected;
        let foreground = if selected { theme.selected_fg } else { theme.popover_foreground };
        let muted = if selected { theme.selected_fg } else { theme.muted_foreground };

        let icon = entry.icon.as_ref().map(|icon| match icon {
            Icon::Image(image) => {
                img(ImageSource::Render(image.clone())).flex_none().size(px(APP_ICON)).into_any_element()
            }
            // A line icon in a tile the size of an application icon, so commands and
            // windows without an icon line up with, and weigh the same as, applications.
            Icon::Builtin(path) => div()
                .flex_none()
                .size(px(APP_ICON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px((theme.radius * 0.6).round()))
                .border_1()
                .border_color(theme.border)
                .bg(if selected { theme.popover } else { theme.selected_bg })
                .child(svg().path(*path).size(px(LINE_ICON)).text_color(muted))
                .into_any_element(),
        });
        let highlight = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let highlights: Vec<(Range<usize>, HighlightStyle)> =
            matched.highlights.iter().map(|range| (range.clone(), highlight)).collect();
        let label = StyledText::new(entry.label.clone()).with_highlights(highlights);

        div()
            .id(position)
            .w_full()
            .h(px(ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(theme.radius))
            .text_color(foreground)
            .when(selected, |row| row.bg(theme.selected_bg))
            .children(icon)
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
            .children(entry.detail.clone().map(|detail| {
                // `CommandShortcut`: `ml-auto text-xs tracking-widest text-muted-foreground`.
                div().flex_none().text_xs().text_color(muted).child(detail)
            }))
            .on_mouse_move(cx.listener(move |menu, _, _, cx| {
                if menu.selected != position {
                    menu.selected = position;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.selected = position;
                menu.choose(false, window, cx);
            }))
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused_once {
            self.focused_once = true;
            window.focus(&self.input.focus_handle(cx), cx);
            // An override-redirect window gets no focus from the window manager: take the keyboard.
            if let Some(id) = crate::x11::window_id(window) {
                crate::x11::take_keyboard(id);
            }
            // Icons are made for the display's scale; on a change, the next lists are
            // made at the new size (the daemon refreshes them after each menu).
            crate::icon::set_scale(window.scale_factor());
        }

        let theme = self.spec.theme;
        let screen = window.viewport_size();
        let width = self.spec.width.min(f32::from(screen.width) - 32.).round();
        // Whole pixels, so icons made at their exact size are not drawn between pixels.
        let left = ((f32::from(screen.width) - width) / 2.).round();
        // `top-1/3`: the panel grows downwards, so it does not move while typing.
        let top = (f32::from(screen.height) / 3.).round();
        let rows = self.matched.len().min(self.spec.lines);

        let search = div()
            .p_1()
            .pb_0()
            .child(
                div()
                    .h_8()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded(px(theme.radius))
                    .border_1()
                    .border_color(theme.input_border)
                    .bg(theme.input_bg)
                    .child(
                        svg()
                            .path("icons/search.svg")
                            .flex_none()
                            .size(px(LINE_ICON))
                            .text_color(fade(theme.popover_foreground, 0.5)),
                    )
                    .child(self.input.clone()),
            );

        let results = if self.matched.is_empty() {
            div().py_6().text_center().child("No results found.").into_any_element()
        } else {
            let list = uniform_list(
                "entries",
                self.matched.len(),
                cx.processor(|menu, range: Range<usize>, _, cx| range.map(|position| menu.row(position, cx)).collect()),
            )
            .track_scroll(&self.scroll)
            .w_full()
            .h(px(rows as f32 * ROW_HEIGHT));
            div()
                .p_1()
                .children(self.spec.heading.clone().map(|heading| {
                    div().px_2().py_1p5().text_xs().font_weight(FontWeight::MEDIUM).text_color(theme.muted_foreground).child(heading)
                }))
                .child(list)
                .into_any_element()
        };

        let panel = div()
            .id("panel")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .flex()
            .flex_col()
            .p_1()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .rounded(px(theme.radius + 4.))
            .border_1()
            .border_color(theme.ring)
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(search)
            .child(results);

        div()
            .id("menu")
            .key_context(CONTEXT)
            .size_full()
            .relative()
            .bg(self.spec.overlay)
            .font_family(self.spec.font_family.clone())
            .text_size(px(TEXT_SIZE))
            .line_height(px(LINE_HEIGHT))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::select_next_page))
            .on_action(cx.listener(Self::select_previous_page))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::confirm_typed))
            .on_action(cx.listener(Self::confirm_in_terminal))
            .on_action(cx.listener(Self::cancel))
            // A click beside the panel closes the menu, as on the dialog's overlay.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|menu, _: &MouseDownEvent, window, cx| menu.finish(Outcome::Cancelled, window, cx)),
            )
            .child(panel)
            // The dialog's `fade-in-0` over `duration-100`.
            .with_animation(
                "open",
                Animation::new(Duration::from_millis(100)).with_easing(ease_out_quint()),
                |menu, delta| menu.opacity(delta),
            )
    }
}
