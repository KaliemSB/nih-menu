//! The menu: shadcn/ui's command menu in a dialog, drawn over a full-screen overlay.
//!
//! Built from gpuicn, the shadcn/ui components for GPUI, laid out as its `Command` palette
//! in a `command_dialog_popup`: the dialog surface, the search field (gpuicn's `Input`
//! with a search icon, over a `border-b`), a group heading, rows `h-8 px-2 rounded-md`,
//! the chosen one `bg-muted`, and the empty state. The rows themselves are drawn here:
//! gpuicn's `Command` filters with its own matcher and draws plain labels, while the menu
//! ranks with nucleo, draws the matched letters in bold and application icons as images,
//! and shows as many rows as `lines` asks.

use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use async_channel::Sender;
use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::input::{DeleteToBeginningOfLine, DeleteToPreviousWordStart, Paste};
use gpui_kit::{
    Animation, AnimationExt, App, Context, Entity, FontWeight, HighlightStyle, ImageSource, KeyBinding,
    MouseButton, MouseDownEvent, Render, ScrollStrategy, SharedString, StyledText, Subscription,
    UniformListScrollHandle, Window, actions, div, ease_out_quint, img, prelude::*, px, relative,
    uniform_list,
};
use gpuicn::input::{Input, InputEvent, InputState};
use gpuicn::theme::{UiText, UiTheme, locale, primitives::surface};

use crate::entry::{Entry, Icon};
use crate::matcher::{self, Matched};

actions!(
    menu,
    [SelectNext, SelectPrevious, SelectNextPage, SelectPreviousPage, Confirm, ConfirmTyped, ConfirmInTerminal, Cancel]
);

const CONTEXT: &str = "Menu";

/// Application and window icons are made at this size exactly, so they are drawn pixel
/// for pixel; line icons sit in a tile of the same size.
const APP_ICON: f32 = crate::icon::SIZE;

pub fn bind_keys(cx: &mut App) {
    // The search field has the focus, and gpuicn's input binds Enter, Escape, Up, Down,
    // Tab and Page Up/Down for itself. These are scoped to the menu's input and bound after
    // the input's own, so they win there.
    let context = Some("Menu > Input");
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
        // A shell's editing keys, which the input does not bind.
        KeyBinding::new("ctrl-w", DeleteToPreviousWordStart, context),
        KeyBinding::new("ctrl-u", DeleteToBeginningOfLine, context),
        KeyBinding::new("shift-insert", Paste, context),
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

/// Everything a menu shows. Colors, radius and font come from the installed gpuicn theme.
pub struct Spec {
    pub entries: Arc<Vec<Entry>>,
    /// Score added to each entry, from history.
    pub bonus: Vec<u32>,
    pub heading: Option<SharedString>,
    pub placeholder: SharedString,
    pub query: String,
    pub lines: usize,
    pub width: f32,
    pub overlay: gpui_kit::Hsla,
}

pub struct Menu {
    spec: Spec,
    input: Entity<InputState>,
    matched: Vec<Matched>,
    selected: usize,
    last_query: String,
    scroll: UniformListScrollHandle,
    outcome: Option<Sender<Outcome>>,
    focused_once: bool,
    _input_events: Subscription,
}

impl Menu {
    pub fn new(spec: Spec, outcome: Sender<Outcome>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = spec.placeholder.clone();
        let query = spec.query.clone();
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).placeholder(placeholder);
            // Unlike `default_value`, this puts the caret after the text.
            input.set_value(query.clone(), window, cx);
            input
        });
        // No closing when the window loses the focus: GPUI cannot tell a real loss from the
        // window manager's grab around a key binding, which closed the menu the moment the
        // keys were let go. The menu holds the keyboard and covers the screen instead.
        let input_events = cx.subscribe(&input, |menu, _, event, cx| {
            if let InputEvent::Change = event {
                menu.refilter(cx);
            }
        });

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
            _input_events: input_events,
        }
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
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

    /// One row, as gpuicn's `Command` draws an item: `h-8 px-2 gap-2 rounded-md`, the
    /// chosen one `bg-muted text-foreground`, a muted description at the trailing edge.
    fn row(&self, position: usize, theme: &UiTheme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = theme.colors;
        let matched = &self.matched[position];
        let entry = &self.spec.entries[matched.index];
        let selected = position == self.selected;

        let icon = entry.icon.as_ref().map(|icon| match icon {
            Icon::Image(image) => {
                img(ImageSource::Render(image.clone())).flex_none().size(px(APP_ICON)).into_any_element()
            }
            // A line icon in a tile the size of an application icon, so commands and
            // windows without an icon line up with, and weigh the same as, applications.
            Icon::Builtin(icon) => div()
                .flex_none()
                .size(px(APP_ICON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.radius.sm)
                .border_1()
                .border_color(colors.border)
                .bg(if selected { colors.popover } else { colors.muted })
                .child(lucide(*icon).size(theme.space(4.)).text_color(if selected {
                    colors.foreground
                } else {
                    colors.muted_foreground
                }))
                .into_any_element(),
        });
        let highlight = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
        let highlights: Vec<(Range<usize>, HighlightStyle)> =
            matched.highlights.iter().map(|range| (range.clone(), highlight)).collect();
        let label = StyledText::new(entry.label.clone()).with_highlights(highlights);

        div()
            .id(position)
            .w_full()
            .h(theme.space(8.))
            .px(theme.space(2.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .rounded(theme.radius.md)
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .when(selected, |row| row.bg(colors.muted).text_color(colors.foreground))
            .children(icon)
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(label))
            .children(entry.detail.clone().map(|detail| {
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .max_w(relative(0.5))
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(theme.text(12.))
                    .text_color(colors.muted_foreground)
                    .child(detail)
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
            self.input.update(cx, |input, cx| input.focus(window, cx));
            // An override-redirect window gets no focus from the window manager: take the keyboard.
            if let Some(id) = crate::x11::window_id(window) {
                crate::x11::take_keyboard(id);
            }
            // Icons are made for the display's scale; on a change, the next lists are
            // made at the new size (the daemon refreshes them after each menu).
            crate::icon::set_scale(window.scale_factor());
        }

        let theme = UiTheme::read(cx).clone();
        let colors = theme.colors;
        let screen = window.viewport_size();
        let width = self.spec.width.min(f32::from(screen.width) - 32.).round();
        // Whole pixels, so icons made at their exact size are not drawn between pixels.
        let left = ((f32::from(screen.width) - width) / 2.).round();
        // `top-1/3`: the panel grows downwards, so it does not move while typing.
        let top = (f32::from(screen.height) / 3.).round();
        let rows = self.matched.len().min(self.spec.lines);

        // `CommandInput`: the search icon and gpuicn's input, without its own frame.
        let search = div()
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .h(theme.space(9.))
            .px(theme.space(3.))
            .border_b_1()
            .border_color(colors.border)
            .child(
                lucide(LucideIcon::Search).size(theme.space(4.)).flex_shrink_0().text_color(colors.muted_foreground),
            )
            .child(Input::new(&self.input).aria_label(self.spec.placeholder.clone()).bordered(false).px_0());

        let results = if self.matched.is_empty() {
            // `CommandEmpty`.
            div()
                .py(theme.space(6.))
                .text_center()
                .text_size(theme.text(14.))
                .text_color(colors.muted_foreground)
                .child(locale::text(cx, UiText::NoResults))
                .into_any_element()
        } else {
            let row_theme = theme.clone();
            let list = uniform_list(
                "entries",
                self.matched.len(),
                cx.processor(move |menu, range: Range<usize>, _, cx| {
                    range.map(|position| menu.row(position, &row_theme, cx)).collect()
                }),
            )
            .track_scroll(&self.scroll)
            .w_full()
            .h(theme.space(8.) * rows as f32);
            div()
                .p(theme.space(1.))
                .children(self.spec.heading.clone().map(|heading| {
                    // `CommandGroup`'s heading.
                    div()
                        .h(theme.space(8.))
                        .px(theme.space(2.))
                        .pt(theme.space(2.5))
                        .text_size(theme.text(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.muted_foreground)
                        .child(heading)
                }))
                .child(list)
                .into_any_element()
        };

        // `command_dialog_popup`: the dialog surface, `rounded-xl shadow-lg`.
        let panel = surface::modal(div(), &theme)
            .id("panel")
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .flex()
            .flex_col()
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
            .font_family(theme.fonts.body.clone())
            .text_size(theme.text(14.))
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
