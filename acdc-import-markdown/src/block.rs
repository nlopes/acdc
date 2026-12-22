use std::{borrow::Cow, collections::HashSet, fmt::Write as _, ops::Range};

use acdc_converters_core::Diagnostics;
use acdc_parser::NestingLimits;
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, CowStr, Event, HeadingLevel, Tag, TagEnd,
};

use super::{
    Content, Renderer,
    html::NamedAnchors,
    inline::{heading_id, slug_char},
    plain_text,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Block {
    List,
    Paragraph,
    TightParagraph(usize),
    Other,
}

fn literal_block(markdown: &str, range: Range<usize>) -> CowStr<'_> {
    // The source range starts after the outer list or quote markers on the first
    // line. Remove that same prefix from subsequent lines.
    let (before, _) = markdown.split_at(range.start);
    let prefix = before.rsplit('\n').next().unwrap_or_default();
    let raw = markdown.get(range).unwrap_or_default();
    if !prefix.is_empty() && raw.contains('\n') {
        raw.replace(&format!("\n{prefix}"), "\n").into()
    } else {
        raw.into()
    }
}

pub(super) fn limit_nesting<'a>(
    markdown: &'a str,
    events: Vec<Event<'a>>,
    ranges: Vec<Range<usize>>,
    diagnostics: &mut Diagnostics<'_>,
) -> (Vec<Event<'a>>, Vec<Range<usize>>) {
    let separate = separate_lists(&events);
    let limit = NestingLimits::default().block;
    let mut section_level = 1;
    let mut depth = 0;
    let mut containers = Vec::new();
    let mut input = events.into_iter().zip(ranges).enumerate();
    let mut events = Vec::new();
    let mut ranges = Vec::new();
    while let Some((index, (event, range))) = input.next() {
        let cost = if let Event::Start(Tag::Heading { level, .. }) = &event {
            if containers.is_empty() {
                if (2..=section_level + 1).contains(&(*level as usize)) {
                    section_level = *level as usize;
                }
                0
            } else {
                // A discrete heading in a list item needs an open block.
                1 + usize::from(matches!(containers.last(), Some((_, _, TagEnd::List(_)))))
            }
        } else if matches!(event, Event::Start(Tag::BlockQuote(_) | Tag::List(_))) {
            1 + usize::from(separate.contains(&index))
        } else if matches!(event, Event::End(TagEnd::BlockQuote(_) | TagEnd::List(_))) {
            if let Some((_, previous, _)) = containers.pop() {
                depth = previous;
            }
            0
        } else {
            // The first paragraph is part of the list item itself.
            usize::from(
                matches!(
                    event,
                    Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::Table(_)) | Event::Rule
                ) || event == Event::Start(Tag::Paragraph)
                    && !matches!(events.last(), Some(Event::Start(Tag::Item))),
            )
        };
        let remaining = limit - (section_level - 1 + depth);
        // A listing needs one block. If no space remains, replace the
        // enclosing list or quote. Otherwise replace only the wrapped child.
        let fallback = if cost <= remaining {
            None
        } else if remaining == 0 {
            containers.pop()
        } else if let Event::Start(tag) = &event {
            Some((events.len(), depth, tag.to_end()))
        } else {
            None
        };
        if let Some((start, previous, end)) = fallback {
            diagnostics.warn_once_with_advice(
                "Deeply nested lists or block quotes were preserved as literal Markdown",
                "Reduce list or quote nesting to keep the formatting.",
            );
            depth = previous;
            let span = ranges.get(start).cloned().unwrap_or(range);
            events.truncate(start);
            ranges.truncate(start);
            input.find(|(_, (e, r))| *e == Event::End(end) && *r == span);
            events.extend([
                Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)),
                Event::Text(literal_block(markdown, span.clone())),
                Event::End(TagEnd::CodeBlock),
            ]);
            ranges.extend([span.clone(), span.clone(), span]);
            continue;
        }
        if let Event::Start(tag @ (Tag::List(_) | Tag::BlockQuote(_))) = &event {
            containers.push((events.len(), depth, tag.to_end()));
            depth += cost;
        }
        events.push(event);
        ranges.push(range);
    }
    (events, ranges)
}

// A blank line before a continuation returns to the outermost list. Put a
// sublist in its own open block if the next block belongs to an inner item
// or is a sibling list. A start attribute also needs an attached block,
// otherwise it ends the parent list. Attached lists start at level one.
pub(super) fn separate_lists(events: &[Event<'_>]) -> HashSet<usize> {
    let mut starts = Vec::new();
    let mut separate = HashSet::new();
    for (i, event) in events.iter().enumerate() {
        if let Event::Start(Tag::List(number)) = event {
            if !starts.is_empty() && number.is_some_and(|n| n != 1) {
                separate.insert(i);
            }
            starts.push(i);
        } else if matches!(event, Event::End(TagEnd::List(_)))
            && let Some(start) = starts.pop()
            && !starts.is_empty()
            && let Some(next) = events.get(i + 1)
            && !matches!(next, Event::End(TagEnd::Item))
            && (starts.len() > 1 || matches!(next, Event::Start(Tag::List(_))))
        {
            separate.insert(start);
        }
    }
    separate
}

// A leading inline role and a final macro can look like block metadata.
fn push_paragraph(out: &mut String, text: &str) {
    for line in text.split_inclusive('\n') {
        if line.starts_with('[') && line.trim_end().ends_with(']') {
            out.push_str("pass:c[]");
        }
        out.push_str(line);
    }
}

impl Content {
    fn finish_tight_paragraph(&mut self) {
        if let Some(Block::TightParagraph(start)) = self.last {
            self.last = Some(Block::Paragraph);
            // Only inspect the continuation. Earlier blocks may contain real
            // metadata or literal source lines that must stay untouched.
            if self.text.get(start..).is_some_and(|s| s.contains('[')) {
                let text = self.text.split_off(start);
                push_paragraph(&mut self.text, &text);
            }
        }
    }
}

impl Renderer<'_, '_> {
    pub(super) fn block(&mut self, text: &str, kind: Block) {
        let (output, item) = match self.stack.last_mut() {
            Some(frame) => (&mut frame.content, frame.tag == Tag::Item),
            None => (&mut self.document, false),
        };
        output.finish_tight_paragraph();
        let previous = output.last.replace(kind);
        let separator = if item {
            match (output.text.is_empty(), kind) {
                (true, Block::Paragraph) => "",
                (true, Block::List) => "{empty}\n",
                (true, _) => "{empty}\n+\n",
                (false, Block::List) if previous == Some(Block::Paragraph) => "\n\n",
                (false, Block::List) => "\n",
                (false, _) if previous == Some(Block::List) => "\n\n+\n",
                (false, _) => "\n+\n",
            }
        } else if output.text.is_empty() {
            ""
        } else if previous == Some(Block::List) && kind == Block::List {
            // A blank line alone can merge two independent AsciiDoc lists.
            "\n\n//-\n\n"
        } else {
            "\n\n"
        };
        output.text.push_str(separator);
        if kind == Block::Paragraph && text.contains('[') {
            push_paragraph(&mut output.text, text);
        } else {
            output.text.push_str(text);
        }
    }

    // Reserve all linked heading IDs before an HTML anchor can claim one,
    // including the suffixes assigned to repeated headings.
    pub(super) fn assign_heading_ids(&mut self, events: &mut [Event<'_>], names: &NamedAnchors) {
        if self.fragments.is_empty() {
            return;
        }
        let mut aligned = Vec::new();
        let mut events = events.iter_mut();
        while let Some(event) = events.next() {
            let Event::Start(Tag::Heading { id, classes, .. }) = event else {
                continue;
            };
            let mut plain = String::new();
            let mut image_depth = 0;
            for child in events.by_ref() {
                if matches!(child, Event::End(TagEnd::Heading(_))) {
                    break;
                }
                if matches!(child, Event::Start(Tag::Image { .. })) {
                    image_depth += 1;
                } else if matches!(child, Event::End(TagEnd::Image)) {
                    image_depth -= 1;
                } else if image_depth == 0 {
                    plain_text(&mut plain, child);
                }
            }
            let base: String = plain
                .to_lowercase()
                .chars()
                .map(|c| if c == ' ' { '-' } else { c })
                .filter(|&c| slug_char(c))
                .collect();
            if classes.is_empty() {
                let slug = self.unique_slug(base);
                if self.fragments.contains(&slug) {
                    *id = Some(slug.into());
                }
            } else {
                aligned.push((id, base));
            }
        }
        // Give aligned HTML headings the remaining IDs, without redirecting
        // links to Markdown sections or explicit named anchors.
        for (id, base) in aligned {
            let slug = self.unique_slug(base);
            if self.fragments.contains(&slug) && !names.contains(&slug) {
                *id = Some(slug.into());
            }
        }
    }

    pub(super) fn heading(
        &mut self,
        level: HeadingLevel,
        id: Option<&str>,
        role: Option<&str>,
        text: &str,
    ) {
        let mut heading = String::new();
        if let Some(id) = id {
            let slug = heading_id(id);
            if slug.starts_with(|c: char| c.is_ascii_digit()) {
                let _ = writeln!(heading, "[#{slug}]");
            } else {
                let _ = writeln!(heading, "[[{slug}]]");
            }
        }
        // An aligned HTML heading does not open or close a Markdown section.
        let depth = level as usize;
        if let Some(role) = role {
            let _ = writeln!(heading, "[discrete.{role}]");
        } else if !self.stack.is_empty()
            || depth > self.section_level + 1
            || (level == HeadingLevel::H1 && !self.document.text.is_empty())
        {
            heading.push_str("[discrete]\n");
        } else {
            self.section_level = depth;
        }
        let marker = "=".repeat(depth);
        heading.push_str(&marker);
        heading.push(' ');
        if text.is_empty() {
            heading.push_str("{empty}");
        } else {
            heading.push_str(text);
            if text
                .strip_suffix(&marker)
                .is_some_and(|s| s.ends_with(char::is_whitespace))
            {
                heading.pop();
                heading.push_str("&#61;");
            }
        }
        // A continuation alone turns a heading into paragraph text. An
        // unwrapped H1 at the start of a document becomes the document title.
        if self.stack.last().is_some_and(|f| f.tag == Tag::Item)
            || role.is_some() && level == HeadingLevel::H1 && self.stack.is_empty()
        {
            self.block(&format!("--\n{heading}\n--"), Block::Other);
        } else {
            self.block(&heading, Block::Other);
        }
    }

    fn unique_slug(&mut self, base: String) -> String {
        let slug = if let Some(mut suffix) = self.next_suffix.get(&base).copied() {
            // A heading such as "Fixed-1" can already own the next suffix.
            loop {
                let candidate = format!("{base}-{suffix}");
                suffix += 1;
                if !self.next_suffix.contains_key(&candidate) {
                    self.next_suffix.insert(base, suffix);
                    break candidate;
                }
            }
        } else {
            base
        };
        self.next_suffix.insert(slug.clone(), 1);
        slug
    }

    pub(super) fn item(&mut self, mut content: Content) {
        content.finish_tight_paragraph();
        let text = &content.text;
        let task = content.task;
        let scope = self
            .stack
            .iter()
            .rposition(|frame| frame.separate_list)
            .unwrap_or(0);
        let mut lists = self.stack.iter().skip(scope).rev().filter_map(|frame| {
            if let Tag::List(start) = frame.tag {
                Some(start.is_some())
            } else {
                None
            }
        });
        let ordered = lists.next().unwrap_or(false);
        let depth = 1 + lists.filter(|&kind| kind == ordered).count();
        let marker = if ordered { "." } else { "*" };
        if ordered && task.is_some() {
            self.diagnostics.warn_once_with_advice(
                "Ordered task lists keep their check marks as text",
                "Use an unordered list for native AsciiDoc checkboxes.",
            );
        }
        let Some(frame) = self.stack.last_mut() else {
            return;
        };
        // A paragraph or a sublist can end in a continuation. In
        // draft mode the next item marker alone does not end that paragraph.
        let previous = frame.content.last;
        frame.content.last = content.last;
        let list = &mut frame.content.text;
        if !list.is_empty() {
            list.push_str(
                if matches!(previous, Some(Block::Paragraph | Block::List)) {
                    "\n\n"
                } else {
                    "\n"
                },
            );
        }
        list.push_str(&marker.repeat(depth));
        list.push(' ');
        if let Some(checked) = task {
            list.push_str(if checked { "[x] " } else { "[ ] " });
        }
        list.push_str(if text.is_empty() { "{empty}" } else { text });
    }

    pub(super) fn list(&mut self, start: Option<u64>, text: &str, separate: bool) {
        let body = if let Some(start) = start.filter(|&n| n != 1) {
            Cow::Owned(format!("[start={start}]\n{text}"))
        } else {
            Cow::Borrowed(text)
        };
        if separate {
            // Open blocks have a fixed delimiter. A compound block with a
            // longer fence can also contain a nested open block or a listing.
            let fence = if text.lines().any(|line| line == "--") {
                delimiter("", '=', text)
            } else {
                "--".to_owned()
            };
            self.block(&format!("{fence}\n{body}\n{fence}"), Block::Other);
        } else {
            self.block(&body, Block::List);
        }
    }

    pub(super) fn quote(&mut self, kind: Option<BlockQuoteKind>, text: &str) {
        let style = match kind {
            None => "[quote]",
            Some(BlockQuoteKind::Note) => "[NOTE]",
            Some(BlockQuoteKind::Tip) => "[TIP]",
            Some(BlockQuoteKind::Important) => "[IMPORTANT]",
            Some(BlockQuoteKind::Warning) => "[WARNING]",
            Some(BlockQuoteKind::Caution) => "[CAUTION]",
        };
        let fence = delimiter("", if kind.is_none() { '_' } else { '=' }, text);
        self.block(&format!("{style}\n{fence}\n{text}\n{fence}"), Block::Other);
    }

    pub(super) fn listing(&mut self, kind: &CodeBlockKind<'_>, text: &str) {
        let language = match kind {
            CodeBlockKind::Fenced(info) => info.split_whitespace().next(),
            CodeBlockKind::Indented => None,
        };
        let style = match language {
            Some(lang)
                if lang
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_+#.;,".contains(c)) =>
            {
                if lang.contains(',') {
                    format!("[source,\"{lang}\"]\n")
                } else {
                    format!("[source,{lang}]\n")
                }
            }
            Some(_) => {
                self.diagnostics
                    .warn("Code block language could not be represented in AsciiDoc");
                String::new()
            }
            None => String::new(),
        };
        self.verbatim(&style, '-', text);
    }

    pub(super) fn verbatim(&mut self, style: &str, marker: char, text: &str) {
        let fence = delimiter("", marker, text);
        let body = text.strip_suffix('\n').unwrap_or(text);
        // A browser drops the first line feed directly inside <pre>.
        // Use the ordinary source block's <code> wrapper in that case.
        let mut block = if style.is_empty() && marker == '-' && body.starts_with('\n') {
            String::from("[source,text]\n")
        } else {
            String::from(style)
        };
        // Character references preserve trailing whitespace and literal
        // escapes that the preprocessor would consume before substitutions.
        let preserve =
            body.starts_with('\n') || body.ends_with('\n') || body.lines().any(needs_entities);
        if preserve {
            block.push_str("[subs=\"specialchars,replacements\"]\n");
        } else if body.split('<').skip(1).any(|s| {
            s.strip_prefix("!--")
                .unwrap_or(s)
                .starts_with(|c: char| c == '.' || c.is_ascii_digit())
        }) {
            // Both <1> and <!--1--> can be interpreted as callouts.
            block.push_str("[subs=\"specialchars\"]\n");
        }
        let _ = writeln!(block, "{fence}");
        if !body.is_empty() {
            let contents = body.trim_matches('\n');
            let leading = body.len() - body.trim_start_matches('\n').len();
            block.push_str(&"&#10;".repeat(leading));
            for (i, line) in contents.split('\n').enumerate() {
                if i > 0 {
                    block.push('\n');
                }
                if preserve {
                    write_literal_line(&mut block, line);
                } else {
                    if directive(line) {
                        block.push('\\');
                    }
                    block.push_str(line);
                }
            }
            block.push_str(&"&#10;".repeat(body.len() - contents.len() - leading));
            block.push('\n');
        }
        block.push_str(&fence);
        self.block(&block, Block::Other);
    }

    pub(super) fn table(&mut self, columns: &[Alignment], text: &str) {
        let columns = columns
            .iter()
            .map(|alignment| match alignment {
                Alignment::None => "1",
                Alignment::Left => "<1",
                Alignment::Center => "^1",
                Alignment::Right => ">1",
            })
            .collect::<Vec<_>>()
            .join(",");
        self.block(&table_block(&columns, "header", text), Block::Other);
    }
}

pub(super) fn directive(line: &str) -> bool {
    ["include::", "ifdef::", "ifndef::", "ifeval::", "endif::"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn needs_entities(line: &str) -> bool {
    if line.ends_with([' ', '\t']) || line.strip_prefix('\\').is_some_and(directive) {
        return true;
    }
    directive(line) && !complete_directive(line)
}

// Only a complete directive consumes a leading backslash.
pub(super) fn complete_directive(line: &str) -> bool {
    let Some((name, body)) = line.split_once("::") else {
        return false;
    };
    let Some((target, _)) = body.strip_suffix(']').and_then(|s| s.split_once('[')) else {
        return false;
    };
    if name == "include" {
        !target.is_empty() && target.trim() == target
    } else {
        !target.contains(char::is_whitespace)
    }
}

pub(super) fn table_block(columns: &str, option: &str, text: &str) -> String {
    let fence = delimiter("|", '=', text);
    format!("[cols=\"{columns}\",options=\"{option}\"]\n{fence}\n{text}\n{fence}")
}

fn delimiter(prefix: &str, marker: char, text: &str) -> String {
    let width = text
        .lines()
        .map(str::trim_end)
        .filter_map(|line| line.strip_prefix(prefix))
        .filter(|line| line.trim_matches(marker).is_empty())
        .map(str::len)
        .max()
        .unwrap_or(0);
    let markers = marker.to_string().repeat((4 - prefix.len()).max(width + 1));
    format!("{prefix}{markers}")
}

// Replacements also enable typography. Quote the characters that
// could start replacements so code such as "(C)" stays literal.
fn write_literal_line(out: &mut String, line: &str) {
    let plain = line.trim_end_matches([' ', '\t']);
    for (i, c) in line.char_indices() {
        if i >= plain.len()
            || i == 0 && directive(line)
            || "&\\'".contains(c)
            || line.get(i..).is_some_and(|tail| {
                ["(C)", "(R)", "(TM)", "--", "...", "->", "=>", "<-", "<="]
                    .iter()
                    .any(|prefix| tail.starts_with(prefix))
            })
        {
            let _ = write!(out, "&#{:02};", u32::from(c));
        } else {
            out.push(c);
        }
    }
}
