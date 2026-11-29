//! A Markdown file as the desktop shows it: a rendered page, in the same
//! style, that runs no script. Raw HTML in the note shows as text, links
//! keep only web, mail, and in-page targets, and a policy blocks script.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html::push_html};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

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
    let mut events: Vec<Event<'_>> = events.collect();
    let title = add_heading_ids(&mut events);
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

/// Gives each heading the anchor GitHub would, so a note's `#section`
/// links, and other notes' links into it, land there; answers the first
/// heading's text, the page's title.
fn add_heading_ids(events: &mut [Event<'_>]) -> Option<String> {
    let mut first = None;
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    for index in 0..events.len() {
        if !matches!(events[index], Event::Start(Tag::Heading { id: None, .. })) {
            continue;
        }
        let text = heading_text(&events[index + 1..]);
        let slug = slug(&text);
        first.get_or_insert(text);
        if slug.is_empty() {
            continue;
        }
        let count = seen.entry(slug.clone()).or_default();
        let mut id = match *count {
            0 => slug.clone(),
            count => format!("{slug}-{count}"),
        };
        while used.contains(&id) {
            *count += 1;
            id = format!("{slug}-{count}");
        }
        *count += 1;
        used.insert(id.clone());
        if let Event::Start(Tag::Heading { id: slot, .. }) = &mut events[index] {
            *slot = Some(id.into());
        }
    }
    first
}

/// The plain text of a heading, from the events after its start.
fn heading_text(events: &[Event<'_>]) -> String {
    let mut text = String::new();
    for event in events {
        match event {
            Event::End(TagEnd::Heading(_)) => break,
            Event::Text(part) | Event::Code(part) => text.push_str(part),
            _ => {}
        }
    }
    text
}

/// A heading's anchor as GitHub makes it: lowercase letters, digits, `-` and
/// `_`, with each space turned into `-`.
fn slug(text: &str) -> String {
    text.trim()
        .chars()
        .filter_map(|character| match character {
            ' ' => Some('-'),
            '-' | '_' => Some(character),
            character if character.is_alphanumeric() => Some(character),
            _ => None,
        })
        .flat_map(char::to_lowercase)
        .collect()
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
