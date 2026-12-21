//! GFM §6.9. pulldown-cmark emits extended autolinks as ordinary text.
//! Only inspect text outside links, images, HTML and code.

use std::ops::Range;

use pulldown_cmark::{CowStr, Event, LinkType, Tag, TagEnd};

enum Kind {
    Web,
    Www,
    Email,
    Mailto,
    Xmpp,
}

struct Candidate<'a> {
    start: usize,
    label: &'a str,
    kind: Kind,
}

struct Marker {
    start: usize,
    end: usize,
    opening: usize,
}

fn strip_suffix_ignore_case<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let (before, end) = text.split_at_checked(text.len().checked_sub(suffix.len())?)?;
    end.eq_ignore_ascii_case(suffix).then_some(before)
}

// Unicode case folding also matched long s and the Kelvin sign in the
// importer's case-insensitive ASCII character classes.
fn domain_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '\u{017f}' | '\u{212a}')
}

fn local_char(c: char) -> bool {
    domain_char(c) || matches!(c, '.' | '+')
}

fn email(text: &str, at: usize) -> Option<Candidate<'_>> {
    let domain = text.get(at + 1..)?;
    let mut tail = domain.trim_start_matches(domain_char);
    if tail.len() == domain.len() {
        return None;
    }
    let mut dotted = false;
    while let Some(part) = tail.strip_prefix('.')
        && part.starts_with(domain_char)
    {
        dotted = true;
        tail = part.trim_start_matches(domain_char);
    }
    if !dotted {
        return None;
    }

    let prefix = text.get(..at)?.trim_end_matches(local_char);
    if prefix.len() == at {
        return None;
    }
    let (start, kind) = if let Some(before) = strip_suffix_ignore_case(prefix, "mailto:") {
        (before.len(), Kind::Mailto)
    } else if let Some(before) = strip_suffix_ignore_case(prefix, "xmpp:") {
        (before.len(), Kind::Xmpp)
    } else {
        (prefix.len(), Kind::Email)
    };
    Some(Candidate {
        start,
        label: text.get(start..text.len() - tail.len())?,
        kind,
    })
}

fn candidate<'a>(text: &'a str, offset: usize, markers: &[Marker]) -> Option<Candidate<'a>> {
    // Underscores can belong to either part of an address. Only the ones
    // parsed as delimiters bound the search on each side of the @.
    let address_at = |at: usize| {
        let index = markers.partition_point(|m| m.end <= offset + at);
        let (before, after) = markers.split_at(index);
        let start = before.last().map_or(0, |m| m.end.saturating_sub(offset));
        let end = after
            .first()
            .map_or(text.len(), |m| (m.start - offset).min(text.len()));
        let mut address = email(text.get(start..end)?, at - start)?;
        address.start += start;
        Some(address)
    };
    for (i, byte) in text.bytes().enumerate() {
        let (prefix, kind) = match byte {
            b'@' => {
                if let Some(address) = address_at(i) {
                    return Some(address);
                }
                continue;
            }
            b'.' => (strip_suffix_ignore_case(text.get(..i)?, "www"), Kind::Www),
            b':' if text.get(i..)?.starts_with("://") => {
                let before = text.get(..i)?;
                let prefix = strip_suffix_ignore_case(before, "http")
                    .or_else(|| strip_suffix_ignore_case(before, "https"))
                    .or_else(|| strip_suffix_ignore_case(before, "http\u{017f}"));
                (prefix, Kind::Web)
            }
            _ => continue,
        };
        let Some(prefix) = prefix else { continue };
        let start = prefix.len();
        let rest = text.get(start..)?;
        // An address can start before "www." in its local part, as in
        // dev.www.team@example.org. Stop at the first non-address character.
        if matches!(kind, Kind::Www) && !prefix.is_empty() {
            let after_local = rest.trim_start_matches(local_char);
            if after_local.starts_with('@')
                && let Some(address) = address_at(text.len() - after_local.len())
                && address.start < start
            {
                return Some(address);
            }
        }
        let mut label = rest.split(|c: char| c.is_whitespace() || c == '<').next()?;
        // A closing underscore can look like part of the domain. Keep
        // paired delimiters entirely inside the URL as URL characters.
        let position = offset + start;
        let first = markers.partition_point(|m| m.start < position);
        if let Some(close) = markers
            .iter()
            .skip(first)
            .take_while(|m| m.start < position + label.len())
            .find(|m| m.opening < position)
        {
            label = label.get(..close.start - position)?;
        }
        return Some(Candidate { start, label, kind });
    }
    None
}

fn web_link<'a>(prefix: &str, candidate: &'a str) -> Option<&'a str> {
    if !prefix.is_empty()
        && !prefix.ends_with(char::is_whitespace)
        && !prefix.ends_with(['*', '_', '~', '('])
    {
        return None;
    }
    let rest = candidate
        .split_once("://")
        .map_or(candidate, |(_, host)| host);
    let domain = rest
        .split(|c: char| !c.is_alphanumeric() && !".-_".contains(c))
        .next()?
        .trim_end_matches('.');
    let mut parts = domain.rsplit('.');
    if parts.next()?.contains('_')
        || parts.next()?.contains('_')
        || domain.split('.').any(str::is_empty)
    {
        return None;
    }
    let mut link = candidate;
    let mut extra = link
        .matches(')')
        .count()
        .saturating_sub(link.matches('(').count());
    loop {
        link = link.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~']);
        if extra > 0
            && let Some(shorter) = link.strip_suffix(')')
        {
            extra -= 1;
            link = shorter;
        } else if let Some((before, entity)) =
            link.strip_suffix(';').and_then(|s| s.rsplit_once('&'))
            && !entity.is_empty()
            && entity.chars().all(char::is_alphanumeric)
        {
            link = before;
        } else {
            return Some(link);
        }
    }
}

fn scan<'a>(text: &'a str, offset: usize, markers: &[Marker], links: &mut Vec<Candidate<'a>>) {
    let mut start = 0;
    let mut scan = 0;
    while let Some(found) = candidate(text.split_at(scan).1, offset + scan, markers) {
        let at = scan + found.start;
        let mut label = found.label;
        scan = at + label.len();
        // An XMPP resource can overlap the next address. Skip that
        // address as a whole instead of linking a suffix of it.
        let Some(prefix) = text.get(start..at) else {
            continue;
        };
        let tail = text.split_at(scan).1;
        // Do not link the suffix of an escaped address. CommonMark already
        // emitted a Link event for valid angle brackets.
        if prefix.ends_with('\\')
            || prefix.trim_end().ends_with('<') && tail.trim_start().starts_with('>')
        {
            continue;
        }
        if matches!(found.kind, Kind::Web | Kind::Www) {
            let Some(url) = web_link(prefix, label) else {
                continue;
            };
            label = url;
        } else if label.ends_with(['-', '_']) {
            continue;
        } else if matches!(found.kind, Kind::Xmpp)
            && let Some(resource) = tail.strip_prefix('/')
        {
            let after = resource
                .trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '@' | '.'));
            label = text.get(at..text.len() - after.len()).unwrap_or(label);
        }
        links.push(Candidate {
            start: offset + at,
            label,
            kind: found.kind,
        });
        start = at + label.len();
    }
}

impl<'a> Candidate<'a> {
    fn emit(&self, out: &mut Vec<Event<'a>>, in_cell: bool) {
        // Keep byte offsets in the original source through scanning. Only
        // the table parser consumes the backslash before a pipe in a URL.
        let label: CowStr<'a> = if in_cell && self.label.contains(r"\|") {
            self.label.replace(r"\|", "|").into()
        } else {
            self.label.into()
        };
        let (link_type, dest_url) = match self.kind {
            Kind::Email => (LinkType::Email, label.clone()),
            Kind::Www => (LinkType::Autolink, format!("http://{label}").into()),
            Kind::Web | Kind::Mailto | Kind::Xmpp => (LinkType::Autolink, label.clone()),
        };
        out.extend([
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title: "".into(),
                id: "".into(),
            }),
            Event::Text(label),
            Event::End(TagEnd::Link),
        ]);
    }
}

fn marker<'a>(event: &Event<'_>, source: &'a str, span: &Range<usize>) -> Option<&'a str> {
    let raw = source.get(span.clone())?;
    if raw.starts_with('<') {
        return None;
    }
    let width = if matches!(
        event,
        Event::Start(Tag::Emphasis) | Event::End(TagEnd::Emphasis)
    ) {
        1
    } else if matches!(
        event,
        Event::Start(Tag::Strong) | Event::End(TagEnd::Strong)
    ) {
        2
    } else if matches!(
        event,
        Event::Start(Tag::Strikethrough) | Event::End(TagEnd::Strikethrough)
    ) {
        if raw.starts_with("~~") { 2 } else { 1 }
    } else {
        return None;
    };
    raw.get(..width)
}

// Scan the original spelling, including gaps left by backslash escapes.
// Formatting punctuation can be part of a URL, but code and links cannot.
fn find_links<'a>(
    source: &'a str,
    events: &[Event<'_>],
    ranges: &[Range<usize>],
) -> Vec<Candidate<'a>> {
    let mut links = Vec::new();
    let mut markers = Vec::new();
    let mut excluded = 0;
    let mut run: Option<Range<usize>> = None;
    for (event, range) in events.iter().zip(ranges) {
        if let Some(mark) = marker(event, source, range) {
            if mark.starts_with('_') {
                let start = if matches!(event, Event::Start(_)) {
                    range.start
                } else {
                    range.end - mark.len()
                };
                markers.push(Marker {
                    start,
                    end: start + mark.len(),
                    opening: range.start,
                });
            }
            continue;
        }
        if excluded == 0 && matches!(event, Event::Text(_)) {
            run.get_or_insert_with(|| range.clone()).end = range.end;
            continue;
        }
        if let Some(span) = run.take()
            && let Some(text) = source.get(span.clone())
        {
            scan(text, span.start, &markers, &mut links);
        }
        markers.clear();
        if matches!(
            event,
            Event::Start(Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::HtmlBlock)
        ) {
            excluded += 1;
        } else if matches!(
            event,
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock | TagEnd::HtmlBlock)
        ) {
            excluded -= 1;
        }
    }
    links
}

// Keep the parser's decoded text everywhere outside a recognized address.
pub(super) fn expand<'a>(
    source: &'a str,
    events: Vec<Event<'a>>,
    ranges: Vec<Range<usize>>,
) -> Vec<Event<'a>> {
    let links = find_links(source, &events, &ranges);
    if links.is_empty() {
        return events;
    }
    let mut out = Vec::with_capacity(events.len());
    let covered = |pos| {
        let index = links.partition_point(|link| link.start + link.label.len() <= pos);
        links.get(index).is_some_and(|link| link.start <= pos)
    };
    let mut pending = links.iter().peekable();
    let mut consumed = 0;
    let mut in_cell = false;
    for (event, range) in events.into_iter().zip(ranges) {
        if event == Event::Start(Tag::TableCell) {
            in_cell = true;
        } else if event == Event::End(TagEnd::TableCell) {
            in_cell = false;
        }
        if !matches!(event, Event::Text(_)) {
            // Both markers have the whole span's range. If a URL consumes
            // just one of them, the other is now literal punctuation.
            if let Some(mark) = marker(&event, source, &range) {
                let open = covered(range.start);
                let close = covered(range.end - 1);
                if open || close {
                    let inside = if matches!(event, Event::Start(_)) {
                        open
                    } else {
                        close
                    };
                    if !inside {
                        out.push(Event::Text(mark.into()));
                    }
                    continue;
                }
            }
            out.push(event);
            continue;
        }
        let mut start = range.start.max(consumed);
        while let Some(link) = pending.next_if(|link| link.start < range.end) {
            if let Some(before) = source.get(start..link.start).filter(|s| !s.is_empty()) {
                out.push(Event::Text(before.into()));
            }
            consumed = link.start + link.label.len();
            start = consumed;
            link.emit(&mut out, in_cell);
        }
        if start == range.start {
            out.push(event);
        } else if let Some(after) = source.get(start..range.end).filter(|s| !s.is_empty()) {
            out.push(Event::Text(after.into()));
        }
    }
    out
}
