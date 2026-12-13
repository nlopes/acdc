//! DOM orchestration for the `AsciiDoc` live editor.
//!
//! Moves all event handling, debouncing, scroll sync, clipboard, and Tab key
//! logic from JavaScript into Rust/WASM via `web-sys`.

use std::{cell::Cell, fmt::Write as _, rc::Rc, time::Duration};

use acdc_converters_core::TimingFormat;
use wasm_bindgen::{closure::Closure, prelude::*};
use web_sys::{
    Document, Element, Event, HtmlElement, HtmlSelectElement, HtmlTextAreaElement, KeyboardEvent,
    MouseEvent, Performance, Window,
};

use crate::{EditorWarning, Timings};

#[wasm_bindgen]
extern "C" {
    /// Re-typeset math in the preview pane via MathJax.
    ///
    /// Defined in `index.html`; silently no-ops if MathJax has not loaded yet.
    #[wasm_bindgen(js_name = typesetMathPreview)]
    fn typeset_math_preview();
}

const DEBOUNCE_MS: i32 = 25;

const DEFAULT_CONTENT: &str = include_str!("../assets/default-content.adoc");

const PANE_RATIO_KEY: &str = "acdc-pane-ratio";
const DEFAULT_PANE_RATIO: f64 = 50.0;
const MIN_PANE_WIDTH: f64 = 300.0;

/// Cached references to the DOM elements the editor interacts with.
struct EditorState {
    window: Window,
    editor: HtmlTextAreaElement,
    compatibility_mode: Option<HtmlSelectElement>,
    draft_spec_notice: Option<HtmlElement>,
    highlight: Element,
    backdrop: Element,
    preview: Element,
    parse_status: HtmlElement,
    timings: Option<(Element, Performance)>,
    line_numbers_pre: Element,
    line_numbers_container: Element,
    editor_container: HtmlElement,
    body: HtmlElement,
    editor_pane: HtmlElement,
    resize_handle: HtmlElement,
    main_container: HtmlElement,
    /// Timer handle for the debounced parse. 0 means no pending timer.
    debounce_handle: Cell<i32>,
    /// Whether at least one successful render has occurred (so the preview DOM
    /// holds valid content worth preserving on error).
    had_successful_render: Cell<bool>,
}

impl EditorState {
    /// Look up all required DOM elements and return an `EditorState`.
    fn from_document(doc: &Document, window: Window) -> Result<Self, JsValue> {
        let editor: HtmlTextAreaElement = doc
            .get_element_by_id("editor")
            .ok_or("missing #editor")?
            .dyn_into()?;
        let compatibility_mode = doc
            .get_element_by_id("compatibility-mode")
            .map(JsCast::dyn_into::<HtmlSelectElement>)
            .transpose()?;
        let draft_spec_notice = doc
            .get_element_by_id("draft-spec-notice")
            .map(JsCast::dyn_into::<HtmlElement>)
            .transpose()?;
        let highlight = doc
            .get_element_by_id("highlight")
            .ok_or("missing #highlight")?;
        let backdrop = doc
            .get_element_by_id("editor-backdrop")
            .ok_or("missing #editor-backdrop")?;
        let preview = doc.get_element_by_id("preview").ok_or("missing #preview")?;
        let parse_status: HtmlElement = doc
            .get_element_by_id("parse-status")
            .ok_or("missing #parse-status")?
            .dyn_into()?;
        let line_numbers_container = doc
            .get_element_by_id("line-numbers")
            .ok_or("missing #line-numbers")?;
        line_numbers_container.set_attribute("aria-hidden", "true")?;
        let line_numbers_pre = line_numbers_container
            .query_selector("pre")
            .map_err(|_| "failed to query #line-numbers pre")?
            .ok_or("missing pre inside #line-numbers")?;
        let editor_container: HtmlElement = line_numbers_container
            .parent_element()
            .ok_or("missing .editor-container")?
            .dyn_into()?;
        let resize_handle: HtmlElement = doc
            .get_element_by_id("resize-handle")
            .ok_or("missing #resize-handle")?
            .dyn_into()?;
        let editor_pane: HtmlElement = editor_container
            .parent_element()
            .ok_or("missing .editor-pane")?
            .dyn_into()?;
        let main_container: HtmlElement = editor_pane
            .parent_element()
            .ok_or("missing .main-container")?
            .dyn_into()?;
        let body: HtmlElement = doc.body().ok_or("missing body")?;

        let timings = doc
            .get_element_by_id("editor-timings")
            .zip(window.performance());
        Ok(Self {
            window,
            timings,
            editor,
            compatibility_mode,
            draft_spec_notice,
            highlight,
            backdrop,
            preview,
            parse_status,
            line_numbers_pre,
            line_numbers_container,
            editor_container,
            body,
            editor_pane,
            resize_handle,
            main_container,
            debounce_handle: Cell::new(0),
            had_successful_render: Cell::new(false),
        })
    }
}

// ---------------------------------------------------------------------------
// Parse status badge
// ---------------------------------------------------------------------------

enum ParseStatus<'a> {
    Ok,
    Warnings(&'a [EditorWarning]),
    Error(&'a str),
}

fn set_parse_status(state: &EditorState, status: &ParseStatus<'_>) {
    let cl = state.parse_status.class_list();
    let _ = cl.remove_1("parse-ok");
    let _ = cl.remove_1("parse-warning");
    let _ = cl.remove_1("parse-error");
    let _ = cl.remove_1("expanded");

    let text_el = state
        .parse_status
        .query_selector(".parse-status-text")
        .ok()
        .flatten();
    let icon_el = state
        .parse_status
        .query_selector(".parse-status-icon")
        .ok()
        .flatten();
    let list_el = state
        .parse_status
        .query_selector(".parse-status-list")
        .ok()
        .flatten();

    if let Some(el) = list_el.as_ref() {
        el.set_inner_html("");
    }

    match status {
        ParseStatus::Ok => {
            let _ = cl.add_1("parse-ok");
            if let Some(el) = text_el {
                el.set_text_content(Some(""));
            }
            if let Some(el) = icon_el {
                el.set_inner_html(r#"<i class="fa-solid fa-check"></i>"#);
            }
            state
                .parse_status
                .set_attribute("title", "Parse OK")
                .unwrap_or(());
        }
        ParseStatus::Warnings(warnings) => {
            let _ = cl.add_1("parse-warning");
            let count = warnings.len();
            let summary = if count == 1 {
                "1 warning".to_string()
            } else {
                format!("{count} warnings")
            };
            if let Some(el) = text_el {
                el.set_text_content(Some(&summary));
            }
            if let Some(el) = icon_el {
                el.set_inner_html(r#"<i class="fa-solid fa-triangle-exclamation"></i>"#);
            }
            if let Some(el) = list_el {
                el.set_inner_html(&render_warnings_list(warnings));
            }
            state
                .parse_status
                .set_attribute("title", &summary)
                .unwrap_or(());
        }
        ParseStatus::Error(msg) => {
            let _ = cl.add_1("parse-error");
            if let Some(el) = text_el {
                el.set_text_content(Some(msg));
            }
            if let Some(el) = icon_el {
                el.set_inner_html(r#"<i class="fa-solid fa-triangle-exclamation"></i>"#);
            }
            state.parse_status.set_attribute("title", msg).unwrap_or(());
        }
    }
}

/// Named locations use `file:line:column`. Unnamed input uses `Lline:column`.
fn render_warnings_list(warnings: &[EditorWarning]) -> String {
    let mut html = String::new();
    for w in warnings {
        html.push_str("<li>");
        if w.file.is_some() || w.line.is_some() {
            html.push_str(r#"<span class="parse-status-loc">"#);
            if let Some(file) = &w.file {
                html.push_str(&crate::ast_highlight::escape_html(file));
                if w.line.is_some() {
                    html.push(':');
                }
            } else {
                html.push('L');
            }
            if let Some(line) = w.line {
                let _ = write!(html, "{line}");
                if let Some(column) = w.column {
                    let _ = write!(html, ":{column}");
                }
            }
            html.push_str("</span> ");
        }
        html.push_str(&crate::ast_highlight::escape_html(&w.message));
        if let Some(advice) = &w.advice {
            html.push_str(r#" <span class="parse-status-advice">"#);
            html.push_str(&crate::ast_highlight::escape_html(advice));
            html.push_str("</span>");
        }
        html.push_str("</li>");
    }
    html
}

// ---------------------------------------------------------------------------
// Line number gutter
// ---------------------------------------------------------------------------

fn update_line_numbers(state: &EditorState) {
    let value = state.editor.value();
    let line_count = value.chars().filter(|&c| c == '\n').count() + 1;
    // Mirror the source so CSS gives each number the height of its wrapped line.
    // Keep empty lines, including the final line after a trailing newline.
    let mut lines = String::new();
    for (index, line) in value.split('\n').enumerate() {
        let number = index + 1;
        let text = crate::ast_highlight::escape_html(line);
        let _ = write!(lines, r#"<span data-line="{number}">{text}</span>"#);
    }
    state.line_numbers_pre.set_inner_html(&lines);

    // Resize gutter to fit the widest line number: digits × 1ch + 1rem padding
    let digits = digit_count(line_count);
    let width = format!("calc({digits}ch + 1rem)");
    let _ = state
        .editor_container
        .style()
        .set_property("--gutter-width", &width);
    sync_scroll(state);
}

/// Number of decimal digits in `n` (minimum 1).
const fn digit_count(n: usize) -> u32 {
    if n == 0 {
        return 1;
    }
    let mut v = n;
    let mut d: u32 = 0;
    while v > 0 {
        v /= 10;
        d += 1;
    }
    d
}

// ---------------------------------------------------------------------------
// Unified parse + highlight + preview
// ---------------------------------------------------------------------------

fn parse_and_update_both(state: &EditorState) {
    let Some((footer, clock)) = &state.timings else {
        return update_editor(state, &mut Timings::default());
    };
    let mut timings = Timings {
        clock: Some(&|| clock.now()),
        ..Timings::default()
    };
    update_editor(state, &mut timings);
    footer.set_inner_html(&timing_report(&timings));
}

fn timing_report(timings: &Timings<'_>) -> String {
    let mut html = String::new();
    for (label, elapsed) in [
        ("Highlight", timings.highlight),
        ("Parse", timings.parse),
        ("Render", timings.render),
        ("Total", timings.total()),
    ] {
        let value = match elapsed {
            None => "—".to_owned(),
            Some(Duration::ZERO) => "≈0ms".to_owned(),
            Some(duration) => TimingFormat::HumanReadable.format(duration),
        };
        let _ = write!(html, "<span>{label} <b>{value}</b></span>");
    }
    html
}

fn update_editor(state: &EditorState, timings: &mut Timings<'_>) {
    let input = state.editor.value();

    let mode = state.compatibility_mode.as_ref().map_or_else(
        || Ok(acdc_parser::CompatibilityMode::default()),
        |select| select.value().parse::<acdc_parser::CompatibilityMode>(),
    );
    if let Some(notice) = &state.draft_spec_notice {
        notice.set_hidden(!matches!(mode, Ok(acdc_parser::CompatibilityMode::Draft)));
    }
    let result = mode
        .map_err(|error| error.to_string())
        .and_then(|mode| crate::parse_and_render_timed(&input, mode, timings));
    match result {
        Ok(result) => {
            // Trailing newline keeps the pre height in sync with the textarea
            // when the last line is empty.
            state
                .highlight
                .set_inner_html(&(result.highlight_html + "\n"));
            state.preview.set_inner_html(&result.preview_html);
            if result.has_stem {
                typeset_math_preview();
            }
            if result.warnings.is_empty() {
                set_parse_status(state, &ParseStatus::Ok);
            } else {
                set_parse_status(state, &ParseStatus::Warnings(&result.warnings));
            }
            if let Some(pane) = state.preview.parent_element() {
                let _ = pane.class_list().remove_1("preview-stale");
            }
            state.had_successful_render.set(true);
        }
        Err(e) => {
            // Show plain escaped text so the input stays visible (the textarea
            // has color:transparent — without matching highlight content the
            // text disappears).
            let escaped = crate::ast_highlight::escape_html(&input);
            state.highlight.set_inner_html(&(escaped + "\n"));

            if state.had_successful_render.get() {
                // Preview DOM still holds the last good render — mark it stale.
                if let Some(pane) = state.preview.parent_element() {
                    let _ = pane.class_list().add_1("preview-stale");
                }
            } else {
                // No prior render exists — show a helpful placeholder.
                state.preview.set_inner_html(
                    r#"<p class="preview-placeholder">Start typing valid AsciiDoc to see a preview here.</p>"#,
                );
            }

            let msg = format!("Parse error: {e}");
            set_parse_status(state, &ParseStatus::Error(&msg));
        }
    }
    update_line_numbers(state);
}

fn sync_scroll(state: &EditorState) {
    let scroll_top = state.editor.scroll_top();
    state.backdrop.set_scroll_top(scroll_top);
    state.backdrop.set_scroll_left(state.editor.scroll_left());
    state.line_numbers_container.set_scroll_top(scroll_top);
}

/// Cancel any pending debounce timer and schedule a new parse + update.
fn schedule_parse(state: &EditorState, callback: &js_sys::Function) {
    let prev = state.debounce_handle.get();
    if prev != 0 {
        state.window.clear_timeout_with_handle(prev);
    }
    if let Ok(handle) = state
        .window
        .set_timeout_with_callback_and_timeout_and_arguments_0(callback, DEBOUNCE_MS)
    {
        state.debounce_handle.set(handle);
    }
}

// ---------------------------------------------------------------------------
// Event listener setup (split out to keep `setup` under 100 lines)
// ---------------------------------------------------------------------------

/// Attach the input, scroll, and keydown listeners to the editor textarea.
fn attach_editor_listeners(
    state: &Rc<EditorState>,
    parse_cb: &Closure<dyn Fn()>,
) -> Result<(), JsValue> {
    // Input listener: scroll sync + debounce parse-and-update
    {
        let s = Rc::clone(state);
        let cb = parse_cb
            .as_ref()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let input_cb: Closure<dyn Fn()> = Closure::new(move || {
            sync_scroll(&s);
            schedule_parse(&s, &cb);
        });
        state
            .editor
            .add_event_listener_with_callback("input", input_cb.as_ref().unchecked_ref())?;
        input_cb.forget();
    }

    // Scroll listener
    {
        let s = Rc::clone(state);
        let scroll_cb: Closure<dyn Fn()> = Closure::new(move || {
            sync_scroll(&s);
        });
        state
            .editor
            .add_event_listener_with_callback("scroll", scroll_cb.as_ref().unchecked_ref())?;
        scroll_cb.forget();
    }

    // Keydown listener — Tab inserts 2 spaces
    {
        let s = Rc::clone(state);
        let parse_fn = parse_cb
            .as_ref()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let keydown_cb: Closure<dyn Fn(KeyboardEvent)> = Closure::new(move |e: KeyboardEvent| {
            if e.key() == "Tab" {
                e.prevent_default();
                insert_tab(&s);
                sync_scroll(&s);
                schedule_parse(&s, &parse_fn);
            }
        });
        state
            .editor
            .add_event_listener_with_callback("keydown", keydown_cb.as_ref().unchecked_ref())?;
        keydown_cb.forget();
    }

    Ok(())
}

/// Insert 2 spaces at the current cursor position in the textarea.
#[allow(clippy::cast_possible_truncation)] // WASM is 32-bit; textarea indices fit in u32
fn insert_tab(state: &EditorState) {
    let value = state.editor.value();
    let start = state.editor.selection_start().ok().flatten().unwrap_or(0) as usize;
    let end = state.editor.selection_end().ok().flatten().unwrap_or(0) as usize;

    // Use js_sys::JsString for correct UTF-16 slicing (matches JS semantics)
    let js_val: js_sys::JsString = value.into();
    let before = js_val.slice(0, start as u32);
    let after = js_val.slice(end as u32, js_val.length());

    let two_spaces = js_sys::JsString::from("  ");
    let new_val = before.concat(&two_spaces).concat(&after);

    state.editor.set_value(&String::from(&new_val));

    let new_pos = (start + 2) as u32;
    let _ = state.editor.set_selection_start(Some(new_pos));
    let _ = state.editor.set_selection_end(Some(new_pos));
}

/// Attach the click listener to the "File an issue" link.
///
/// Builds a GitHub issue URL pre-filled with the current `AsciiDoc` source and
/// browser info so maintainers can reproduce rendering problems.
fn attach_issue_listener(state: &Rc<EditorState>, doc: &Document) -> Result<(), JsValue> {
    let Some(link) = doc.get_element_by_id("link-issue") else {
        return Ok(());
    };
    let s = Rc::clone(state);
    let link_el: HtmlElement = link.dyn_into()?;

    let issue_cb: Closure<dyn Fn(Event)> = Closure::new(move |e: Event| {
        const MAX_CHARS: usize = 2000;

        e.prevent_default();

        let source = s.editor.value();

        // Truncate to keep the URL within browser limits (~8 kB).
        let truncated_source = if source.chars().count() > MAX_CHARS {
            let trimmed: String = source.chars().take(MAX_CHARS).collect();
            format!("{trimmed}\n\n... (truncated)")
        } else {
            source
        };

        let user_agent = s.window.navigator().user_agent().unwrap_or_default();

        let body = format!(
            "## Description\n\n\
             <!-- Please describe what looks wrong in the preview -->\n\n\
             ## AsciiDoc source\n\n\
             ```asciidoc\n{truncated_source}\n```\n\n\
             ## Environment\n\n\
             - User Agent: `{user_agent}`"
        );

        let title = js_sys::encode_uri_component("Editor: preview rendering issue");
        let encoded_body = js_sys::encode_uri_component(&body);

        let url = format!(
            "https://github.com/nlopes/acdc/issues/new?title={}&body={}&labels=editor",
            String::from(title),
            String::from(encoded_body),
        );

        let _ = s.window.open_with_url_and_target(&url, "_blank");
    });

    link_el.add_event_listener_with_callback("click", issue_cb.as_ref().unchecked_ref())?;
    issue_cb.forget();
    Ok(())
}

/// Attach the click listener to the "Copy HTML" button.
fn attach_copy_listener(state: &Rc<EditorState>, doc: &Document) -> Result<(), JsValue> {
    let Some(btn) = doc.get_element_by_id("btn-copy") else {
        return Ok(());
    };
    let s = Rc::clone(state);
    let copy_btn: HtmlElement = btn.dyn_into()?;
    let copy_el = copy_btn.clone();

    let copy_cb: Closure<dyn Fn(Event)> = Closure::new(move |_: Event| {
        let html = s.preview.inner_html();
        let nav = s.window.navigator();
        let clipboard = nav.clipboard();
        let btn_ref = copy_el.clone();
        let promise = clipboard.write_text(&html);

        let ok_cb = Closure::once(move |_: JsValue| {
            let orig = btn_ref.text_content().unwrap_or_default();
            btn_ref.set_text_content(Some("Copied!"));

            let restore = Closure::once(move || {
                btn_ref.set_text_content(Some(&orig));
            });

            if let Some(w) = web_sys::window() {
                let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(
                    restore.as_ref().unchecked_ref(),
                    1500,
                );
            }
            restore.forget();
        });

        let _ = promise.then(&ok_cb);
        ok_cb.forget();
    });

    copy_btn.add_event_listener_with_callback("click", copy_cb.as_ref().unchecked_ref())?;
    copy_cb.forget();
    Ok(())
}

// ---------------------------------------------------------------------------
// Pane resize
// ---------------------------------------------------------------------------

/// Apply a pane ratio (percentage of total width for the editor pane).
fn apply_pane_ratio(state: &EditorState, ratio: f64) {
    let _ = state
        .editor_pane
        .style()
        .set_property("flex-basis", &format!("{ratio}%"));
}

/// Get the `localStorage` handle, if available.
fn storage(state: &EditorState) -> Option<web_sys::Storage> {
    state.window.local_storage().ok().flatten()
}

/// Read the saved pane ratio from `localStorage`, if any.
fn load_pane_ratio(state: &EditorState) -> Option<f64> {
    storage(state)?
        .get_item(PANE_RATIO_KEY)
        .ok()
        .flatten()?
        .parse::<f64>()
        .ok()
}

/// Compute the pane ratio (%) from a mouse X position, clamped to min-width.
fn ratio_from_client_x(state: &EditorState, client_x: f64) -> f64 {
    let container_w = f64::from(state.main_container.offset_width());
    let max_editor = container_w - MIN_PANE_WIDTH - 5.0; // 5px handle
    let editor_w = client_x.clamp(MIN_PANE_WIDTH, max_editor);
    (editor_w / container_w) * 100.0
}

/// Attach mousedown / mousemove / mouseup listeners for the resize handle.
fn attach_resize_listeners(state: &Rc<EditorState>) -> Result<(), JsValue> {
    let doc = state
        .window
        .document()
        .ok_or("no document for resize listeners")?;

    let dragging: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    // mousedown on handle — start drag
    {
        let s = Rc::clone(state);
        let drag = Rc::clone(&dragging);
        let cb: Closure<dyn Fn(MouseEvent)> = Closure::new(move |e: MouseEvent| {
            e.prevent_default();
            drag.set(true);
            let _ = s.body.class_list().add_1("resizing");
        });
        state
            .resize_handle
            .add_event_listener_with_callback("mousedown", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // mousemove on document — resize panes
    {
        let s = Rc::clone(state);
        let drag = Rc::clone(&dragging);
        let cb: Closure<dyn Fn(MouseEvent)> = Closure::new(move |e: MouseEvent| {
            if !drag.get() {
                return;
            }
            apply_pane_ratio(&s, ratio_from_client_x(&s, f64::from(e.client_x())));
        });
        doc.add_event_listener_with_callback("mousemove", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // mouseup on document — stop drag, persist
    {
        let s = Rc::clone(state);
        let drag = Rc::clone(&dragging);
        let cb: Closure<dyn Fn(MouseEvent)> = Closure::new(move |e: MouseEvent| {
            if !drag.get() {
                return;
            }
            drag.set(false);
            let _ = s.body.class_list().remove_1("resizing");
            let ratio = ratio_from_client_x(&s, f64::from(e.client_x()));
            if let Some(st) = storage(&s) {
                let _ = st.set_item(PANE_RATIO_KEY, &format!("{ratio:.2}"));
            }
        });
        doc.add_event_listener_with_callback("mouseup", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // dblclick on handle — reset to 50/50
    {
        let s = Rc::clone(state);
        let cb: Closure<dyn Fn(MouseEvent)> = Closure::new(move |_: MouseEvent| {
            apply_pane_ratio(&s, DEFAULT_PANE_RATIO);
            if let Some(st) = storage(&s) {
                let _ = st.remove_item(PANE_RATIO_KEY);
            }
        });
        state
            .resize_handle
            .add_event_listener_with_callback("dblclick", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Wire up all DOM event listeners for the editor page.
///
/// Called once from `init()` after the panic hook is installed.
pub(super) fn setup() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("no global window")?;
    let doc = window.document().ok_or("no document")?;

    let state = Rc::new(EditorState::from_document(&doc, window)?);

    // Set default content + initial render
    state.editor.set_value(DEFAULT_CONTENT);
    parse_and_update_both(&state);

    // Long-lived closure for debounced parse + update
    let parse_state = Rc::clone(&state);
    let parse_cb: Closure<dyn Fn()> = Closure::new(move || {
        parse_and_update_both(&parse_state);
    });

    // Restore persisted pane ratio, if any
    if let Some(ratio) = load_pane_ratio(&state) {
        apply_pane_ratio(&state, ratio);
    }

    if let Some(select) = &state.compatibility_mode {
        let mode_state = Rc::clone(&state);
        let mode_cb: Closure<dyn Fn()> = Closure::new(move || {
            parse_and_update_both(&mode_state);
        });
        select.add_event_listener_with_callback("change", mode_cb.as_ref().unchecked_ref())?;
        mode_cb.forget();
    }
    attach_editor_listeners(&state, &parse_cb)?;
    attach_resize_listeners(&state)?;
    attach_copy_listener(&state, &doc)?;
    attach_issue_listener(&state, &doc)?;

    // Click-to-expand on error or warning badge
    {
        let s = Rc::clone(&state);
        let badge_cb: Closure<dyn Fn()> = Closure::new(move || {
            let cl = s.parse_status.class_list();
            if cl.contains("parse-error") || cl.contains("parse-warning") {
                let _ = cl.toggle("expanded");
            }
        });
        state
            .parse_status
            .add_event_listener_with_callback("click", badge_cb.as_ref().unchecked_ref())?;
        badge_cb.forget();
    }

    // Keep the debounce closure alive for the lifetime of the page
    parse_cb.forget();

    set_parse_status(&state, &ParseStatus::Ok);

    // Populate build info in footer (if the element and git info exist)
    if let (Some(build_info), Some(sha), Some(short_sha)) = (
        doc.get_element_by_id("build-info"),
        option_env!("GIT_SHA"),
        option_env!("GIT_SHORT_SHA"),
    ) {
        build_info.set_inner_html(&format!(
            r#"| Built from commit <a href="https://github.com/nlopes/acdc/commit/{sha}" target="_blank" rel="noopener noreferrer">{short_sha}</a>."#,
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_report_distinguishes_clock_resolution_from_skipped_stages() {
        let timings = Timings {
            parse: Some(Duration::ZERO),
            ..Timings::default()
        };
        let report = timing_report(&timings);
        assert!(report.contains("Parse <b>≈0ms</b>"));
        assert!(report.contains("Highlight <b>—</b>"));
        assert!(report.contains("Render <b>—</b>"));
        assert!(report.contains("Total <b>≈0ms</b>"));
    }

    #[test]
    fn warnings_show_escaped_source_files_and_positions() {
        let html = render_warnings_list(&[
            EditorWarning {
                message: "Missing <target>".to_string(),
                advice: Some("Add an & anchor".to_string()),
                file: Some("chapters/π&<intro>.adoc".to_string()),
                line: Some(4),
                column: Some(9),
            },
            EditorWarning {
                message: "Entry warning".to_string(),
                advice: None,
                file: None,
                line: Some(5),
                column: Some(2),
            },
            EditorWarning {
                message: "File warning".to_string(),
                advice: None,
                file: Some("book.adoc".to_string()),
                line: None,
                column: None,
            },
        ]);
        assert!(html.contains("chapters/π&amp;&lt;intro&gt;.adoc:4:9</span>"));
        assert!(html.contains("Missing &lt;target&gt;"));
        assert!(html.contains("Add an &amp; anchor"));
        assert!(html.contains("L5:2</span>"));
        assert!(html.contains("book.adoc</span>"));
    }
}
