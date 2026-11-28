//! A Markdown file as the desktop shows it: a rendered page, in the same
//! style, that runs no script. Raw HTML in the note shows as text, links
//! keep only web, mail, and in-page targets, and a policy blocks script.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html::push_html};
use std::path::Path;

const STYLE: &str = include_str!("../../../../sheprd-gpui/src/browser/markdown.css");

/// What a rendered note may load: its own styles, and pictures from its
/// folder (the tab's origin), the web, or inline.
pub(super) const POLICY: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' https: data:";

/// Whether `path` names a Markdown file by its extension.
pub(super) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

/// A note as a complete HTML page.
pub(super) fn page(source: &str, file_name: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES;
    let mut title = None;
    let mut in_heading = false;
    let events = Parser::new_ext(source, options).map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Link {
            link_type,
            dest_url: safe_target(dest_url),
            title,
            id,
        }),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Image {
            link_type,
            dest_url: safe_target(dest_url),
            title,
            id,
        }),
        event => event,
    });
    let events: Vec<Event<'_>> = events
        .inspect(|event| match event {
            Event::Start(Tag::Heading { .. }) if title.is_none() => in_heading = true,
            Event::End(TagEnd::Heading(_)) => in_heading = false,
            Event::Text(text) if in_heading => {
                title.get_or_insert_with(String::new).push_str(text);
            }
            _ => {}
        })
        .collect();
    let mut body = String::with_capacity(source.len() + source.len() / 2);
    push_html(&mut body, events.into_iter());
    let title = title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or(file_name);
    format!(
        // i18n: data
        "<!doctype html>\n<html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title><style>{STYLE}</style></head>\
         <body><main class=\"markdown\">\n{body}</main></body></html>\n",
        title = escape(title),
    )
}

/// Relative targets, in-page anchors, and web and mail addresses stay;
/// any other scheme, such as `javascript:`, loses its target.
fn safe_target(target: pulldown_cmark::CowStr<'_>) -> pulldown_cmark::CowStr<'_> {
    let lower = target.trim_start().to_ascii_lowercase();
    let scheme = lower
        .split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| !scheme.contains(['/', '?', '#']));
    match scheme {
        None | Some("http" | "https" | "mailto") => target,
        Some(_) => "#".into(),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
