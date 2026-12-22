use super::super::folder::{
    fit_folder_path, fitted_folder_text, middle_ellipsis, needs_mp4_container, output_extension,
    text_fits_width,
};
use super::*;
use gpui_kit::{
    base::TestTextExt as _,
    component::{
        input::{Copy, Cut, Paste, SelectAll},
        native_menu::NativeMenu,
        tooltip::Tooltip,
    },
    ClipboardItem, MouseButton, MouseDownEvent, Role,
};

/// Fallback character budget before the first prepaint measures the folder field width.
const INITIAL_FOLDER_MAX_CHARS: usize = 32;

impl ExportPanel {
    pub(super) fn render_folder_field(
        &self,
        width_state: &Entity<Option<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let language = self.settings.read(cx).language();
        let folder_label = tr(language, Text::ExportOutputFolder);
        let folder_focus = self.folder.read(cx).focus_handle(cx);
        let full_path = self.folder.read(cx).value();
        let measured = (*width_state.read(cx))
            .filter(|width| *width > px(0.))
            .or_else(|| {
                self.folder
                    .read(cx)
                    .text_bounds()
                    .map(|bounds| bounds.size.width)
                    .filter(|width| *width > px(0.))
            });
        let fits = measured.map_or_else(
            || full_path.chars().count() <= INITIAL_FOLDER_MAX_CHARS,
            |width| text_fits_width(&full_path, width, window, cx),
        );
        if folder_focus.is_focused(window) || fits {
            return Input::new(&self.folder)
                .id("export-folder")
                .aria_label(folder_label)
                .small()
                .into_any_element();
        }
        let display: SharedString = match measured {
            Some(width) => {
                fit_folder_path(
                    &full_path,
                    width,
                    window.text_style().font(),
                    window.rem_size() * 0.875,
                    cx.theme().foreground,
                    window,
                )
                .0
            }
            None => middle_ellipsis(&full_path, INITIAL_FOLDER_MAX_CHARS).into(),
        };
        let tip = full_path.clone();
        div()
            .id("export-folder")
            .test_support()
            .role(Role::TextInput)
            .tab_index(0)
            .track_focus(&folder_focus)
            .h_flex()
            .w_full()
            .min_w_0()
            .h_6()
            .px(px(8.))
            .py(px(2.))
            .text_sm()
            .bg(cx.theme().input_background())
            .border_1()
            .border_color(cx.theme().input)
            .rounded(cx.theme().radius)
            .text_color(cx.theme().foreground)
            .cursor_text()
            .items_center()
            .aria_label(folder_label)
            .aria_value(full_path.clone())
            .when(!full_path.is_empty(), |this| {
                let tip = tip.clone();
                this.aria_description(full_path.clone())
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.folder.update(cx, |input, cx| input.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Cut, window, cx| {
                let selected = {
                    let input = this.folder.read(cx);
                    let range = input.selected_range();
                    (!range.is_empty())
                        .then(|| input.value().as_str().get(range).map(str::to_owned))
                        .flatten()
                };
                let Some(selected) = selected else {
                    return;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(selected));
                this.folder
                    .update(cx, |input, cx| input.replace("", window, cx));
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                let input = this.folder.read(cx);
                let range = input.selected_range();
                if range.is_empty() {
                    cx.propagate();
                    return;
                }
                if let Some(selected) = input.value().as_str().get(range) {
                    cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, window, cx| {
                let Some(text) = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .map(|text| text.replace('\n', ""))
                    .filter(|text| !text.is_empty())
                else {
                    return;
                };
                this.folder
                    .update(cx, |input, cx| input.replace(text, window, cx));
            }))
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.folder
                    .update(cx, |input, cx| input.select_all(window, cx));
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.folder.update(cx, |input, cx| input.focus(window, cx));
                    let (folder, lang, pos) = (
                        this.folder.clone(),
                        this.settings.read(cx).language(),
                        event.position,
                    );
                    window.defer(cx, move |window, cx| {
                        let has_sel = !folder.read(cx).selected_range().is_empty();
                        NativeMenu::new()
                            .menu_with_disabled(tr(lang, Text::InputCut), !has_sel, Box::new(Cut))
                            .menu_with_disabled(tr(lang, Text::InputCopy), !has_sel, Box::new(Copy))
                            .menu(tr(lang, Text::InputPaste), Box::new(Paste))
                            .separator()
                            .menu(tr(lang, Text::InputSelectAll), Box::new(SelectAll))
                            .show(pos, window, cx);
                    });
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .id("export-folder-text")
                    .test_support()
                    .w_full()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .test_text(display)
                    .child(fitted_folder_text(full_path)),
            )
            .into_any_element()
    }

    pub(super) fn render_stem_field(
        &self,
        reencoded: bool,
        window: &mut Window,
        cx: &gpui_kit::App,
    ) -> gpui_kit::AnyElement {
        let stem_text = self.stem.read(cx).value();
        let reencoded = reencoded || self.source.as_deref().is_some_and(needs_mp4_container);
        let extension = output_extension(self.source.as_deref(), self.cut, self.format, reencoded);
        let full_name = match &extension {
            Some(ext) => SharedString::from(format!("{stem_text}{ext}")),
            None => stem_text.clone(),
        };
        let truncated = is_stem_truncated(&stem_text, &self.stem, window, cx);
        let stem_input = Input::new(&self.stem)
            .id("export-stem-input")
            .small()
            .when_some(extension, |this, ext| {
                this.suffix(
                    text_node("export-stem-extension", ext)
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            });
        div()
            .id("export-stem")
            .test_support()
            .w_full()
            .min_w_0()
            .aria_value(stem_text)
            .when(truncated, |this| {
                let tip = full_name.clone();
                this.aria_description(full_name)
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .child(stem_input)
            .into_any_element()
    }
}

fn is_stem_truncated(
    stem: &str,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &gpui_kit::App,
) -> bool {
    let available = input
        .read(cx)
        .text_bounds()
        .map(|bounds| bounds.size.width)
        .filter(|width| *width > px(0.))
        .unwrap_or_else(|| window.rem_size() * 12.);
    !text_fits_width(stem, available, window, cx)
}
