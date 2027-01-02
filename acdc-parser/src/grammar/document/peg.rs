// The `peg` macro adds 5 hidden parameters to every rule function, so even
// rules with just 3 explicit params exceed clippy's 7-argument threshold.
#![allow(clippy::too_many_arguments)]

use crate::{
    Anchor, Audio, Author, Block, BlockMetadata, CalloutListItem, Comment, CommentKind,
    CompatibilityMode, DescriptionListItem, DiscreteHeading, DocumentAttribute, DocumentAttributes,
    Error, Header, Image, InlineNode, ListItem, ListItemCheckedStatus, Location, PageBreak,
    Paragraph, Plain, Section, Source, TableOfContents, ThematicBreak, TitleSlot, Video, Warning,
    WarningKind,
    document_attribute::{
        AttributeDeclaration, RawAttributeValue, join_wrapped_value, starts_like_entry_name,
    },
    grammar::{
        ParserState,
        attributes::{
            BlockAttributeMode, block_attribute_list_allowed, resolve_block_anchor_reftext,
            style_overrides_block_form,
        },
        document::{
            author::{derive_author_attrs, register_author_attrs},
            construction::{
                AcceptedBlock, ConstructionMode, DelimitedConstruction, QuoteConstruction,
                commit_content,
            },
            coordinator::{BlockParent, BlockStep, BlockStepKind, DocumentPrefix, NestedPrefix},
            delimited::{DelimitedKind, DelimitedParams, block_content, build_delimited_block},
            doctype::{is_book_doctype, is_manpage_doctype},
            header::{
                DocumentTitle, ParsedHeader, at_document_level, header_span, merge_header_metadata,
                parse_document_title,
            },
            lines::Prose,
            lists::{
                AttachmentStart, CalloutContext, CalloutItem, CalloutItemHead, CalloutListScope,
                Continuation, DescriptionItemHead, DescriptionItemSource, DescriptionListScope,
                DescriptionStep, DescriptionTermSource, ListBoundary, ListEntry, ListItemHead,
                ListItemScope, ListItems, ListKind, ListMarker, ListPhase, ListStep, ListStepKind,
                OrdinaryListKind, OrdinaryListLayout, build_callout_list, build_description_list,
                build_ordinary_list, calculate_item_end, find_dlist_marker, is_list,
                list_paragraph_style, record_embedded_list,
            },
            manpage::{
                ManpageNameSection, derive_manpage_header_attrs, derive_name_section_attrs,
                prepare_manpage_name_attributes,
            },
            metadata::{
                AttributeBlockForm, AttributeOrAnchorLine, BlockMetadataLine, HeadingMetadata,
                MetadataComment, ParsedAttributeList, RawAttributeList, TitleSource,
                assign_block_caption, expand_media_target, finish_block_parsing_metadata,
                media_attributes_ahead, merge_macro_metadata, metadata_comment,
                order_block_prefix_events, parse_block_attribute_list, preview_heading,
                push_metadata_anchor, resolve_block_content_attributes, resolve_title,
                route_block_positions, route_media_attributes, select_heading_style,
                thematic_break_anchors,
            },
            paragraph::{
                ParagraphEnd, ParagraphParams, build_paragraph, paragraph_style,
                paragraph_text_end, plain_line, short_paragraph,
            },
            quotes::{QuoteAttribution, QuoteParams, QuoteSource, build_quote},
            references::{ParsedSectionHeader, heading_reference_text, register_section_header},
            revision::process_revision_line,
            sections::{
                HeadingLine, HeadingTitle, apply_leveloffset, attach_heading_anchor,
                expected_child_level, parse_heading_title, warn_for_skipped_level,
            },
            source::{SourceLine, ordinary_kind},
            table::{
                InitialAttributes, PreparedTableCellParagraph, TableClosing, TableParseParams,
                construction::TableConstruction, parse_table_block_impl,
            },
        },
        helpers::{
            BlockParsingMetadata, PositionWithOffset, atx_marker_width, image_data_uri,
            is_valid_bibliography_id, restore_url_path, title_looks_like_description_list,
        },
        inline_preprocessing,
        inline_preprocessor::InlinePreprocessorParserState,
        inline_processing::process_inlines,
        setext,
        state::{BlockContext, DetachedListMetadata, UntitledHeaderEntries},
    },
    model::{ListLevel, SectionKind, SectionLevel, Substitution, section},
    storage::Direct,
};
use std::{borrow::Cow, cell::Cell, ops::Range, rc::Rc};

peg::parser! {
    pub(crate) grammar document_parser(state: &mut ParserState<'input>) for str {

        // Each action gets the byte range of its preceding sequence.
        // Resolve line and column positions only when a node needs a location.
        inject span_start(_input, l, _r) -> usize { l }
        inject span_end(_input, _l, r) -> usize { r }

        #[no_eof]
        pub(in crate::grammar::document) rule document_prefix() -> Result<DocumentPrefix<'input>, Error>
        = eol()* start:position()
          comments:(comment:leading_comment() eol()* { comment })*
          header:header() prepare_manpage_front_matter()
          attributes:header_attribute_snapshot() body_offset:position!()
        {
            Ok(DocumentPrefix {
                start,
                header: header?,
                attributes,
                comments: comments.into_iter().collect::<Result<_, _>>()?,
                body_offset,
            })
        }

        // Jump to an accepted boundary without rescanning or copying its prefix.
        rule resume_at(offset: usize)
        = #{|input, _| {
            if input.is_char_boundary(offset) {
                peg::RuleResult::Matched(offset, ())
            } else {
                peg::RuleResult::Failed
            }
        }}

        // Inactive source handling can collect the complete body directly.
        // Reuse ordinary construction without moving each accepted block
        // through the ordered driver's larger construction-request enum.
        pub(in crate::grammar::document) rule remaining_blocks(offset: usize) -> Result<(Vec<Block<'input>>, usize), Error>
        = resume_at(offset) blocks:blocks(0, None, None) end:position!() block_gap()
        { blocks.map(|blocks| (blocks, end)) }

        pub(in crate::grammar::document) rule document_body(offset: usize, builder: &Direct<'input>) -> Result<(Vec<Block<'input>>, usize), Error>
        = resume_at(offset) blocks:document_blocks(builder, 0, None, None) end:position!() block_gap()
        { blocks.map(|blocks| (blocks, end)) }

        // Only a complete block commits. Embedded grammars use blocks() with
        // their own source coordinates, and never write to this builder.
        rule document_blocks(builder: &Direct<'input>, offset: usize, level: Option<SectionLevel>, kind: Option<SectionKind>) -> Result<Vec<Block<'input>>, Error>
        = parent:({ builder.enter() })
          (!trailing_block_metadata_match() b:block(offset, level, kind, Some(builder))
              { builder.accept(b, state.options.unknown_block_macro_warnings); })*
          trailing:trailing_block_metadata(offset)?
        { builder.leave(parent, trailing.transpose()) }

        // Write the result only in the terminal action of an accepted branch.
        // This public no_eof rule has no later match that can fail. Handlers run
        // in the coordinator after success, outside all PEG actions.
        #[no_eof]
        pub(in crate::grammar::document) rule next_block(offset: usize, base_offset: usize, parent: BlockParent, mode: ConstructionMode, output: &mut BlockStep<'input>) -> Result<(), Error>
        = resume_at(offset) result:(
            !trailing_block_metadata_match()
              block:(
                ordered_construction(mode) block:recognized_block(base_offset, parent.level, parent.kind, mode) { block }
                / recursive_construction(mode) block:block(base_offset, parent.level, parent.kind, None) { block.map(BlockStepKind::Block) }
              )
              end:position!()
            { block.map(|kind| { *output = BlockStep { kind, end }; }) }
            / block_gap() &same_or_higher_level_section(base_offset, parent.level)
            { *output = BlockStep::end(Vec::new(), offset); Ok(()) }
            / trailing:trailing_block_metadata(base_offset)? end:position!() block_gap() ![_]
            { trailing.transpose().map(|blocks| { *output = BlockStep::end(blocks.unwrap_or_default(), end); }) }
        ) { result }

        // Read-only line probes share the actual block recognizers. The source
        // driver uses them to collect one unit, then constructs that unit once.
        pub(in crate::grammar::document) rule source_line() -> SourceLine<'input>
        = (eol() / blank_line() eol()?) { SourceLine::Blank }
        / document_attribute_match() (eol() / ![_]) { SourceLine::Attribute }
        / comment_line_prefix() source_line_tail() { SourceLine::Comment }
        / &atx_heading_match() source_line_tail() { SourceLine::Heading }
        / open:block_open() (eol() / ![_]) { SourceLine::Delimited { delimiter: open.1, kind: Some(open.0), table: false, comment: matches!(open.0, DelimitedKind::Comment) } }
        / delimiter:table_delimiter() (eol() / ![_]) { SourceLine::Delimited { delimiter, kind: None, table: true, comment: false } }
        / (attribute_or_anchor_line_match() / title_line_match()) { SourceLine::Metadata }
        / extension_macro_source() (eol() / ![_]) { SourceLine::Macro }
        / (media_block_ahead_true() / toc_block_ahead()) source_line_tail() { SourceLine::Macro }
        / whitespace()* marker:unordered_list_marker() whitespace() text:$([^'\n']*) (eol() / ![_]) { SourceLine::List { kind: ordinary_kind(false), marker, empty: text.trim().is_empty() } }
        / whitespace()* marker:ordered_list_marker() whitespace() text:$([^'\n']*) (eol() / ![_]) { SourceLine::List { kind: ordinary_kind(true), marker, empty: text.trim().is_empty() } }
        / marker:callout_list_marker() whitespace() text:$([^'\n']*) (eol() / ![_]) { SourceLine::List { kind: ListKind::Callout, marker, empty: text.trim().is_empty() } }
        / term:description_list_term_source() &(whitespace() / eol() / ![_]) text:$([^'\n']*) (eol() / ![_]) { SourceLine::List { kind: ListKind::Description, marker: term.delimiter, empty: text.trim().is_empty() } }
        / list_continuation_line() { SourceLine::Continuation }
        / ">" &(whitespace() / eol() / ![_]) source_line_tail() { SourceLine::Markdown }
        / "\"" source_line_tail() { SourceLine::Quoted }
        / source_line_tail() { SourceLine::Text }

        // A reader entry immediately after one of these blocks starts a new
        // block. Probe complete lines so a marker prefix cannot end a paragraph.
        pub(crate) rule reader_block()
        = (media_block_ahead_true() / toc_block_ahead() / thematic_break_marker()
          / page_break_marker()) whitespace()*

        pub(crate) rule reader_list() -> (u8, usize)
        = whitespace()* marker:raw_unordered_list_marker() whitespace() source_line_tail()
          { (if marker == "-" { b'-' } else { b'*' }, marker.len()) }
        / whitespace()* marker:raw_ordered_list_marker() whitespace() source_line_tail()
          { if marker.starts_with('.') { (b'.', marker.len()) } else { (b'1', 1) } }
        / at_callout_list_item() source_line_tail() { (b'<', 1) }

        #[no_eof]
        pub(in crate::grammar::document) rule embedded_list_marker(offset: usize)
        = !at_ordinary_parent_item(offset) !at_description_parent_item(offset) attached_list_marker()

        pub(crate) rule reader_description_list() -> bool
        = description_list_term_source() &(whitespace() / eol() / ![_]) text:$(source_line_tail())
          { text.trim().is_empty() }

        rule source_line_tail() = [^'\n']* (eol() / ![_])

        pub(in crate::grammar::document) rule source_block_close(expected: &str, table: bool)
        = ({? table.then_some(()).ok_or("ordinary delimiter") })
          delimiter:table_delimiter() (eol() / ![_])
          {? (delimiter == expected).then_some(()).ok_or("different table delimiter") }
        / block_close_delim(expected) (eol() / ![_])

        pub(in crate::grammar::document) rule source_paragraph_boundary(offset: usize, boundary: ParagraphEnd<'input>)
        = &(eol() / ![_] / paragraph_line_boundary(offset, boundary)) source_line_tail()

        #[no_eof]
        pub(in crate::grammar::document) rule source_principal_line(offset: usize, kind: ListKind<'input>, marker: &str) -> usize
        = (
            !description_kind(kind) folded_list_prefix(offset, matches!(kind, ListKind::Callout)) list_line_text()
            / unordered_kind(kind) ordinary_list_principal_line(offset, ListMarker::Unordered(marker))
            / ordered_kind(kind) ordinary_list_principal_line(offset, ListMarker::Ordered(marker))
            / callout_kind(kind) callout_list_principal_line(offset)
            / description_kind(kind) description_list_principal_line(offset) [^'\n']+
          ) (eol() / ![_]) { span_end }

        pub(in crate::grammar::document) rule source_setext_underline(width: usize, start: usize)
        = setext_underline(width, start, Some(&[])) (eol() / ![_])

        pub(in crate::grammar::document) rule source_document_underline(width: usize)
        = document_title_underline(width) (eol() / ![_])

        pub(in crate::grammar::document) rule source_document_title()
        = &atx_heading_prefix() document_title_token() whitespace() source_line_tail()

        pub(in crate::grammar::document) rule source_quoted_paragraph()
        = quoted_paragraph_params(0, 0, ParagraphEnd::Normal) (eol() / ![_])

        rule ordered_construction(mode: ConstructionMode)
        = #{|_, position| if matches!(mode, ConstructionMode::Ordered) {
            peg::RuleResult::Matched(position, ())
        } else {
            peg::RuleResult::Failed
        }}

        rule recursive_construction(mode: ConstructionMode)
        = #{|_, position| if matches!(mode, ConstructionMode::Recursive) {
            peg::RuleResult::Matched(position, ())
        } else {
            peg::RuleResult::Failed
        }}

        // Locate a section boundary after the last accepted child, using the
        // same level and metadata rules as block recognition.
        #[no_eof]
        pub(in crate::grammar::document) rule content_section_boundary(offset: usize, parent: Option<SectionLevel>) -> usize
        = block_gap() start:position!() &same_or_higher_level_section(offset, parent) { offset + start }

        pub(in crate::grammar::document) rule block_sequence_end(offset: usize)
        = resume_at(offset) block_gap()

        // Header entries among the first block's metadata are applied by the body.
        // Defer the snapshot until those entries have been processed.
        rule header_attribute_snapshot() -> Option<DocumentAttributes<'input>>

        = {
            if state.untitled_header_entries.is_some() {
                None
            } else {
                crate::document_attribute::normalize_toc_attributes(Rc::make_mut(&mut state.document_attributes));
                Some(DocumentAttributes::clone(&state.document_attributes))
            }
        }

        rule prepare_manpage_front_matter()
        = manpage_name_section_required() section:&manpage_name_section() {
            prepare_manpage_name_attributes(state, Some(section));
        }
        / {
            prepare_manpage_name_attributes(state, None);
        }

        rule manpage_name_section_required()
        = {?
            if is_manpage_doctype(&state.document_attributes)
                && !(state.document_attributes.text("manname").is_some()
                    && state.document_attributes.text("manpurpose").is_some())
            {
                Ok(())
            } else {
                Err("manpage name section is not required")
            }
        }

        // The first manpage section supplies header attributes. Inspect it without
        // consuming it so the regular block grammar still builds the AST.
        rule manpage_name_section() -> ManpageNameSection<'input>
        = eol()*
          metadata_attributes:(attribute:manpage_name_metadata() eol()* { attribute })*
          title:manpage_level_one_title()
          eol()*
          lines:manpage_name_body_line()+
        {?
            derive_name_section_attrs(lines)
                .map(|attributes| ManpageNameSection {
                    title,
                    attributes,
                    metadata_attributes: metadata_attributes.into_iter().flatten().collect(),
                })
                .ok_or("non-conforming manpage name section body")
        }

        rule manpage_level_one_title() -> &'input str
        = level:section_level(0) whitespace()+ title:$([^'\n']+) (eol() / ![_]) {?
            (level.1 == 1)
                .then_some(title.trim())
                .ok_or("not a level-one manpage name section")
        }
        / start:position!() title:setext_title_text() eol()
          level:setext_section_level(title, start, None, Some(&[])) {?
            (level == 1 && !title_looks_like_description_list(title))
                .then_some(title.trim())
                .ok_or("not a level-one Setext manpage name section")
        }

        rule manpage_name_metadata() -> Option<AttributeDeclaration<'input>>
        = manpage_comment_block() { None }
        / "//" !"/" [^'\n']* (eol() / ![_]) { None }
        / "[[" (!"]]" [^'\n'])+ "]]" (eol() / ![_]) { None }
        / !empty_list_separator() block_attribute_start()
          open_square_bracket() attribute_list_content(BlockAttributeMode::Block) (eol() / ![_]) { None }
        / "." ![' ' | '\t' | '\n' | '\r' | '.'] [^'\n']* (eol() / ![_]) { None }
        / attribute:document_attribute_match() (eol() / ![_]) { Some(attribute) }

        rule manpage_comment_block()
        = delimiter:$(['/']*<4,>) eol()
          (!manpage_comment_delimiter(delimiter) [^'\n']* eol())*
          manpage_comment_delimiter(delimiter)

        rule manpage_comment_delimiter(delimiter: &str)
        = candidate:$(['/']*<4,>) (eol() / ![_]) {?
            (candidate == delimiter)
                .then_some(())
                .ok_or("not the matching comment delimiter")
        }

        rule manpage_name_body_line() -> Option<&'input str>
        = "//" !"/" [^'\n']* (eol() / ![_]) { None }
        / line:$([^'\n']+) (eol() / ![_]) { Some(line) }

        // After the document title, the first empty line ends the header in
        // both modes. Before the title, Asciidoctor mode ignores empty lines
        // between attribute entries, comments and block metadata, so a document
        // without a title keeps every leading attribute entry in its header,
        // including the entries among the first block's metadata.
        // Draft mode follows the language docs: the first empty line ends the
        // header, with or without a title. Empty lines inside an atomic comment
        // block do not end the surrounding header.
        pub(in crate::grammar::document) rule header() -> Result<ParsedHeader<'input>, Error>
            = start:position!()
            leading_end:header_leading_lines()
            metadata:header_metadata()
            titled:(
                title_authors:title_authors()
                (eol() (document_attribute() / header_comment()))*
                end:position!()
                // At the start of the body there is no preceding list to separate.
                (!asciidoctor_mode() eol() empty_byline_metadata())?
                (eol() blank_line())*
                { (title_authors, end) }
            )?
            entries:untitled_header_entries(titled.is_none())
            (eol()*<,2> / ![_])
        {
            if let Some(((DocumentTitle { title, subtitle, anchor }, authors), end)) = titled {
                let mut metadata = metadata?;
                if metadata.heading_anchor().is_none() {
                    attach_heading_anchor(&mut metadata, anchor);
                }
                crate::grammar::reference_text::resolve_metadata(state, &mut metadata)?;
                let location = header_span(state, start, end);
                let mut header = Header {
                    metadata,
                    title,
                    subtitle,
                    authors,
                    location,
                };

                derive_author_attrs(
                    state.arena,
                    &mut header,
                    Rc::make_mut(&mut state.document_attributes),
                    &state.options,
                );

                // Derive manpage attributes from header if doctype=manpage
                // This must happen during parsing so {mantitle} etc. work in body
                if is_manpage_doctype(&state.document_attributes) {
                    let warning = derive_manpage_header_attrs(
                        Some(&header),
                        Rc::make_mut(&mut state.document_attributes),
                        state.options.strict,
                        state.current_file.as_deref().map(std::path::PathBuf::as_path),
                    )?;
                    if let Some(warning) = warning {
                        state.add_warning(Warning::new(
                            warning,
                            Some(state.create_error_source_location(header.location.clone())),
                        ));
                    }
                }

                Ok(ParsedHeader { header: Some(header), untitled_location: None })
            } else {
                tracing::debug!("No document title found in the document header.");
                let end = entries.as_ref().map(|entries| entries.range.end).or(leading_end);
                let untitled_location = end.map(|end| header_span(state, start, end));
                state.untitled_header_entries = entries;
                Ok(ParsedHeader { header: None, untitled_location })
            }
        }

        // Attribute entries and comments at the start of the header. Returns the
        // end of the last line. Trailing empty lines are left for the caller.
        rule header_leading_lines() -> Option<usize>
        = ends:(header_leading_gap() end:header_leading_line() { end })* { ends.last().copied() }

        rule header_leading_gap()
        = (asciidoctor_mode() eol()*)?

        // Once an attribute entry matches, the rest of the line always matches,
        // so backtracking cannot apply the entry twice.
        rule header_leading_line() -> usize
        = (document_attribute() / header_comment()) end:position!() (eol() / ![_]) adjacent_comments()? { end }

        rule asciidoctor_mode()
        = {?
            (state.options.compatibility_mode == crate::CompatibilityMode::Asciidoctor)
                .then_some(())
                .ok_or("draft mode")
        }

        // In Asciidoctor mode, a document without a title also reads the
        // attribute entries among the first block's anchors, attribute lists
        // and block titles into its header, like Asciidoctor. The metadata
        // still belongs to the first block. This only finds the entries: the
        // body applies them in source order, so an attribute list before an
        // entry still sees the earlier value.
        rule untitled_header_entries(untitled: bool) -> Option<UntitledHeaderEntries<'input>>
        = untitled_header(untitled) asciidoctor_mode()
          entries:&(eol()* &block_metadata_line_match() entries:untitled_metadata_line()* { entries })
        {
            let mut entries = entries.into_iter().flatten();
            entries.next().map(|first| {
                let last = entries.last().unwrap_or_else(|| first.clone());
                UntitledHeaderEntries {
                    range: first.start..last.end,
                    last_start: last.start,
                    attributes: None,
                }
            })
        }
        / { None }

        rule untitled_header(untitled: bool)
        = {? untitled.then_some(()).ok_or("titled document") }

        // One line of the first block's metadata, matched like
        // `block_metadata_lines` without applying it. Returns an attribute
        // entry's range.
        rule untitled_metadata_line() -> Option<Range<usize>>
        = line:(
            start:position!() document_attribute_match() end:position!() &(eol() / ![_]) { Some(start..end) }
            / (attribute_or_anchor_line_match() / title_line_match()) { None }
            / metadata_comment_match() { None }
          ) eol()* { line }

        // An entry the header of a document without a title reads, applied as
        // a header attribute. See `untitled_header_entries`.
        rule untitled_header_entry(offset: usize)
        = start:position!() untitled_header_entry_at(start + offset)
          att:document_attribute_match() end:position!()
        {
            let location = state.create_block_location(start, end, offset);
            state.apply_untitled_header_entry(&att, location);
        }

        rule untitled_header_entry_at(offset: usize)
        = {?
            state.is_untitled_header_entry(offset)
                .then_some(())
                .ok_or("not an untitled header entry")
        }

        /// Parse block metadata lines (anchors and attributes) that can appear before a document title.
        /// Only consumes metadata if followed by a document title to avoid stealing attributes
        /// meant for the first block when there's no document title.
        ///
        /// Attribute entries and comments can sit between those lines in either
        /// order. Asciidoctor mode also accepts empty lines between them; in Draft
        /// mode an empty line ends the header. A side-effect-free lookahead checks
        /// for the title first, so attribute entries are applied once, in source
        /// order, and only as header attributes.
        rule header_metadata() -> Result<BlockMetadata<'input>, Error>
            = &metadata_before_title()
              lines:(
                  header_empty_line() { None }
                  / document_attribute() (eol() / ![_]) { None }
                  / header_comment() (eol() / ![_]) { None }
                  / line:header_metadata_line() { Some(line) }
              )*
              &document_title_match()
            {
                merge_header_metadata(state, lines.into_iter().flatten())
            }
            / { Ok(BlockMetadata::default()) }

        rule header_metadata_line() -> AttributeOrAnchorLine<'input>
            = anchor:anchor(0) { AttributeOrAnchorLine::Anchor(anchor) }
            / attr:attributes_line() { AttributeOrAnchorLine::Attributes(Box::new(attr)) }

        rule header_empty_line()
            = asciidoctor_mode() eol()

        #[no_eof]
        pub(in crate::grammar::document) rule metadata_before_title()
            = lines:header_metadata_line_match()* start:position!() document_title_match() {?
                at_document_level(state, start, &lines).then_some(()).ok_or("body heading")
            }

        // Match a line above the document title without applying it.
        pub(crate) rule header_metadata_line_match() -> HeadingMetadata<'input>
            = entry:document_attribute_match() (eol() / ![_]) { HeadingMetadata::Entry(entry) }
            / &['['] raw:$(attribute_or_anchor_line_match()) { HeadingMetadata::Attributes(raw.trim_end_matches('\n')) }
            / (header_empty_line() / comment() (eol() / ![_])
                / comment_block_match() (eol() / ![_]))
              { HeadingMetadata::Other }

        // SDR-12 permits only comments between implicit header lines. Leave
        // Draft entries for header() and apply Asciidoctor entries outside
        // the optional matches so backtracking cannot assign them twice.
        rule byline_gap()
        = (eol() (asciidoctor_mode() document_attribute() / header_comment()))*

        rule title_authors() -> (DocumentTitle<'input>, Vec<Author<'input>>)
        = title:document_title()
          byline_gap()
          authors:(eol() authors:authors_and_revision() { authors })?
          &(eol() / ![_])
        {
            tracing::debug!("Found title and authors in the document header.");
            (title, authors.unwrap_or_default())
        }

        pub(in crate::grammar::document) rule document_title() -> DocumentTitle<'input>
        = start:position!() raw:(document_title_atx() / document_title_setext()) {?
            if !at_document_level(state, start, &[]) {
                return Err("shifted heading");
            }
            parse_document_title(state, raw.0, raw.1).map_err(|_| "could not process document title")
        }

        // Match a document title without processing its inlines. Lookaheads use
        // this because inline processing registers footnotes and other state.
        rule document_title_match()
        = &atx_heading_prefix() document_title_token() whitespace()
        / title:setext_title_text() eol() underline:$("="+) &(eol() / ![_]) {?
            setext::is_document_title(state.options.compatibility_mode, title, underline)
                .then_some(())
                .ok_or("not a setext document title")
        }

        /// ATX-style document title: `= Title` or `# Title`
        rule document_title_atx() -> (usize, &'input str)
        = &atx_heading_prefix() marker:$(document_title_token()) whitespace() start:position!() title:atx_title(marker, 0) {
            (start, title)
        }

        rule setext_title_text() -> &'input str
        = !block_metadata_line_match() title:#{|input, start| {
            let tail = &input[start..];
            let len = tail.find('\n').unwrap_or(tail.len());
            if len == 0 {
                peg::RuleResult::Failed
            } else {
                peg::RuleResult::Matched(start + len, &tail[..len])
            }
        }} {?
            setext::is_title(title).then_some(title).ok_or("not a Setext title")
        }

        /// Setext-style document title: Title underlined with `=` characters
        ///
        /// ```text
        /// Document Title
        /// ==============
        /// ```
        ///
        /// The underline must be within one character of the title width.
        /// Recognized in Asciidoctor mode.
        rule document_title_underline(title_width: usize)
        = underline:$("="+) &(eol() / ![_]) {?
            if !setext::is_enabled(state.options.compatibility_mode) {
                Err("setext mode not enabled")
            } else if !setext::width_ok(title_width, underline.chars().count()) {
                Err("underline width out of tolerance")
            } else {
                Ok(())
            }
        }

        rule document_title_setext() -> (usize, &'input str)
        = start:position!() title:setext_title_text() eol()
          document_title_underline(setext::source_title_width(title, state.raw_cell_separator)) {
            tracing::debug!("Processing setext document title");
            (start, title)
        }

        rule document_title_token() = "=" / "#"

        rule authors_and_revision() -> Vec<Author<'input>>
        = authors:author_line()
          byline_gap()
          (eol() revision_pre_substitution())?
          { authors }

        // Inline conditionals can emit blanks after line normalization.
        // Keep the emitted line through include processing so it separates
        // the header from the body even at the end of an included file.
        rule blank_line()
            = (asciidoctor_mode() [' ' | '\t' | '\r' | '\x0b' | '\x0c' | '\0']+ / whitespace()+)
              &(eol() / ![_])

        rule block_gap()
            = (eol() / blank_line())*

        // SDR-12 reserves block metadata for the first body block in either slot.
        rule implicit_header_line()
            = !blank_line()
              (asciidoctor_mode() / !(block_metadata_line_match() / empty_byline_metadata()))

        // The list separator also accepts whitespace inside the brackets.
        // Only the exact empty list is valid Draft block metadata.
        rule empty_byline_metadata()
            = "[]" &(eol() eol())

        pub(crate) rule author_line() -> Vec<Author<'input>>
            = implicit_header_line() !document_attribute_match() !comment()
              start:position!() author_line:$([^'\n']+) end:position!() {?
                let substituted_cow = state.document_attributes.substitute_attributes(author_line.trim());
                // Intern any owned substitution result so the downstream
                // `authors()` parse can yield `Author<'input>` that outlives
                // this action block.
                let substituted: &'input str = match substituted_cow {
                    Cow::Borrowed(s) => s,
                    Cow::Owned(s) => state.intern_str(&s),
                };
                tracing::debug!("Processing author line with substitution");

                let mut temp_state =
                    ParserState::for_inline_parsing(substituted, state, state.inline_ctx);

                // `asciidoctor` always consumes the line after the title as the author
                // line; when it doesn't parse as structured "firstname [middle] [last]
                // [<email>]" authors (e.g. it contains parentheses, commas, or an
                // "Author:" prefix), the whole line becomes a single author's full name.
                let authors = if let Ok(authors) = document_parser::authors(substituted, &mut temp_state) {
                    tracing::debug!("Parsed authors from line");
                    authors
                } else {
                    tracing::debug!("Author line did not parse structurally; using whole line as a single author");
                    let location = state.create_error_source_location(state.create_location(start, end));
                    state.add_warning(Warning::new(
                        WarningKind::NonStandardAuthorLine { line: substituted.to_string() },
                        Some(location),
                    ));
                    vec![Author::parsed(state.arena, substituted, None, None)]
                };
                // Following entries may reference author metadata, but cannot
                // change the substitutions already applied to this author line.
                register_author_attrs(&authors, Rc::make_mut(&mut state.document_attributes));
                Ok(authors)
            }

        pub(in crate::grammar::document) rule authors() -> Vec<Author<'input>>
            = authors:(author() ++ (";" whitespace()*)) {
                authors
            }

        /// Parse an author in various formats:
        /// - "First Middle Last <email>"
        /// - "First Last <email>"
        /// - "First <email>"
        /// - "First Last"
        pub(in crate::grammar::document) rule author() -> Author<'input>
            = name:author_name() email:author_email()? {
                let mut author = name;
                if let Some(email_addr) = email {
                    author.email = Some(email_addr.into());
                }
                author
            }

        /// Parse author name in format: "First [Middle] Last" or just "First"
        rule author_name() -> Author<'input>
        = first:name_part() whitespace()+ middle:name_part() whitespace()+ last:$(name_part() ++ whitespace()) {
            Author::parsed(state.arena, first, Some(middle), Some(last))
        }
        / first:name_part() whitespace()+ last:name_part() {
            Author::parsed(state.arena, first, None, Some(last))
        }
        / first:name_part() {
            Author::parsed(state.arena, first, None, None)
        }

        /// Parse email address in format: " <email@domain>"
        rule author_email() -> &'input str
            = whitespace()* "<" email:$([^'>']*) ">" { email }

        rule name_part() -> &'input str
            = name:$([c if c.is_alphanumeric() || c == '.' || c == '-' || c == '\'']+ ("_" [c if c.is_alphanumeric() || c == '.' || c == '-' || c == '\'']+)*) {
                name
            }

        pub(crate) rule revision_pre_substitution() -> ()
            = implicit_header_line()
              line:$([^'\n']+) {?
                let ignored = process_revision_line(state, line, span_start).ok_or("revision line")?;
                let revision_location = state.create_block_location(span_start, span_end, 0);
                if ignored.number {
                    state.add_generic_warning_at(
                        "Revision number found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location.clone(),
                    );
                }
                if ignored.date {
                    state.add_generic_warning_at(
                        "Revision date found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location.clone(),
                    );
                }
                if ignored.remark {
                    state.add_generic_warning_at(
                        "Revision remark found in revision line but ignoring due to being set through attribute entries.".to_string(),
                        revision_location,
                    );
                }
                Ok(())
            }

        rule document_attribute() -> ()
        = start:position!() att:document_attribute_match() end:position!() (&eol() / ![_])
        {
            tracing::debug!("Found document attribute in the document header");
            let location = state.create_block_location(start, end, 0);
            state.apply_document_attribute(&att, true, location);
        }

        pub(in crate::grammar::document) rule blocks(offset: usize, parent_section_level: Option<SectionLevel>, direct_parent_section_kind: Option<SectionKind>) -> Result<Vec<Block<'input>>, Error>
        = blocks:(!trailing_block_metadata_match() block:block(offset, parent_section_level, direct_parent_section_kind, None) { block })*
          trailing:trailing_block_metadata(offset)?
        {
            let mut blocks = blocks.into_iter().collect::<Result<Vec<_>, Error>>()?;
            if let Some(trailing) = trailing {
                blocks.extend(trailing?);
            }
            Ok(order_block_prefix_events(blocks))
        }

        pub(in crate::grammar::document) rule compound_blocks(offset: usize, parent_section_level: Option<SectionLevel>) -> Result<Vec<Block<'input>>, Error>
        = content:blocks(offset, parent_section_level, None) block_gap() { content }

        rule trailing_block_metadata_match()
        = block_gap() &("[" / ".") block_metadata_sequence_match() ![_]

        // Unused block metadata has no inline effects; document attributes still take effect.
        rule trailing_block_metadata(offset: usize) -> Result<Vec<Block<'input>>, Error>
        = &trailing_block_metadata_match() block_gap() events:(
            untitled_header_entry(offset) (eol() / ![_]) eol()* { None }
            / event:document_attribute_block(offset) (eol() / ![_]) eol()* { Some(event) }
            / comment:metadata_comment_line(offset) eol()* { Some(metadata_comment(state, comment)) }
            / (attribute_or_anchor_line_match() / title_line_match()) eol()* { None }
        )+
        {
            events.into_iter().flatten().collect()
        }

        pub(in crate::grammar::document) rule nested_document_blocks(offset: usize, initial_attributes: &mut InitialAttributes<'input>) -> Result<Vec<Block<'input>>, Error>
        = prefix:nested_document_prefix(offset, initial_attributes)
          body:blocks(offset, None, None)
        {
            let mut blocks = prefix?.blocks;
            let body = body?;
            if blocks.is_empty() {
                Ok(order_block_prefix_events(body))
            } else {
                blocks.extend(body);
                Ok(order_block_prefix_events(blocks))
            }
        }

        #[no_eof]
        pub(in crate::grammar::document) rule nested_document_prefix(offset: usize, initial_attributes: &mut InitialAttributes<'input>) -> Result<NestedPrefix<'input>, Error>
        = eol()*
          header:(
              comment:comment_line_block(offset) eol()* { comment }
              / attribute:document_attribute_block(offset) (eol() / ![_]) { attribute }
          )*
          header:normalize_nested_header(header, initial_attributes)
          body_offset:position!()
        {
            header.map(|blocks| NestedPrefix { blocks, body_offset })
        }

        rule normalize_nested_header(header: Vec<Result<Block<'input>, Error>>, initial_attributes: &mut InitialAttributes<'input>) -> Result<Vec<Block<'input>>, Error>
        = { crate::grammar::document::table::normalize_nested_header(state, header, initial_attributes) }

        /// Parse normal cell paragraphs; only blank lines separate them.
        pub(in crate::grammar::document) rule blocks_for_table_cell(offset: usize, prepared: &mut Option<Vec<PreparedTableCellParagraph<'input>>>) -> Result<Vec<Block<'input>>, Error>
        = eol()*
        first:cell_paragraph(offset, prepared)?
        rest:cell_paragraph(offset, prepared)*
        {
            // Most cells contain one paragraph. Avoid the spare block slots
            // of a growing Vec in each cell, including the first row.
            let mut blocks = Vec::with_capacity(usize::from(first.is_some()) + rest.len());
            for block in first.into_iter().chain(rest) {
                blocks.push(block?);
            }
            Ok(blocks)
        }

        rule cell_comment()
        = adjacent_comment_start() [^'\n']+ (eol() / ![_]) eol()*

        rule cell_paragraph(offset: usize, prepared: &mut Option<Vec<PreparedTableCellParagraph<'input>>>) -> Result<Block<'input>, Error>
        = start:position!()
            content:$(([^'\n']+ / !(eol()*<2,> / eol()* ![_]) [_])+)
            end:position!()
            eol()* cell_comment()*
            {
                // Block-looking lines are text in normal cells. Keep inline
                // substitutions without invoking document block recognition.
                if prepared.is_some() {
                    let mut paragraph = PreparedTableCellParagraph::new(state, start, end, offset, content)?;
                    let parsed = paragraph.parse(state);
                    if let Some(prepared) = prepared {
                        if let Ok(block) = &parsed {
                            paragraph.retain_simple_content(block);
                        }
                        prepared.push(paragraph);
                    }
                    parsed
                } else {
                    let content = process_inlines(
                        state,
                        &BlockParsingMetadata::new(state.options.compatibility_mode),
                        start,
                        end,
                        offset,
                        content,
                    )?;
                    Ok(Block::Paragraph(Paragraph::new(
                        content,
                        state.create_block_location(start, end, offset),
                    )))
                }
            }

        rule enter_block(offset: usize) -> crate::grammar::state::BlockDepth<'input>
        = &[_] pos:position!() {?
            if state.block_nesting_error.is_some() {
                return Err("block nesting limit");
            }
            state.enter_block(offset + pos).map_err(|error| {
                state.block_nesting_error = Some(Box::new(error));
                "block nesting limit"
            })
        }

        // Ordinary children return blocks directly instead of copying them
        // through the ordered driver's deferred-construction representation.
        // Both dispatchers use the same syntax recognizers and node builders.
        rule block(offset: usize, parent_section_level: Option<SectionLevel>, direct_parent_section_kind: Option<SectionKind>, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = block_gap() detached_comment_metadata(offset)? !same_or_higher_level_section(offset, parent_section_level)
          depth:enter_block(offset) block:(
            builder:direct_storage(direct) paragraph:plain_block(builder, offset) { Ok(Block::Paragraph(paragraph)) }
            / comment_line_block(offset)
            / document_attribute_block(offset)
            / heading(offset, parent_section_level, direct_parent_section_kind, ConstructionMode::Recursive, direct)
            / block_generic(offset, parent_section_level, direct)
          ) { drop(depth); block }

        // The enclosing block has checked section boundaries and nesting.
        // Fall back before committing if the source cannot be indexed.
        rule plain_block(builder: &Direct<'input>, offset: usize) -> Paragraph<'input>
        = #{|input, start| {
            if offset == 0 && state.options.extensions.is_none()
                && let Some((line, tokens)) = plain_line(&input[start..], state)
            {
                let end = start + line.len();
                let mut paragraph = Paragraph::new(Vec::new(), state.create_block_location(start, end, 0));
                paragraph.source_text = Some(line);
                if builder.short(&paragraph, tokens) {
                    return peg::RuleResult::Matched(end, paragraph);
                }
            }
            peg::RuleResult::Failed
        }}

        rule recognized_block(offset: usize, parent_section_level: Option<SectionLevel>, direct_parent_section_kind: Option<SectionKind>, mode: ConstructionMode) -> Result<BlockStepKind<'input>, Error>
        = block_gap() detached_comment_metadata(offset)?
        // First check: if we're at a same-or-higher-level section, fail the entire block
        // This prevents section content from consuming sibling/parent sections as paragraphs
        !same_or_higher_level_section(offset, parent_section_level)
        block:(
            value:comment_line_block(offset) { value.map(BlockStepKind::Block) } /
            value:document_attribute_block(offset) { value.map(BlockStepKind::Block) } /
            heading:heading(offset, parent_section_level, direct_parent_section_kind, mode, None) { heading.map(BlockStepKind::Block) } /
            (
                start:position!()
                block_metadata:(bm:block_metadata(offset, parent_section_level) {?
                    bm.map_err(|_| {
                        tracing::error!("error parsing block metadata in block_generic");
                        "block metadata parse error"
                    })
                })
                block:(
                    ordered_construction(mode) params:generic_delimited_params(start, offset) { Ok(BlockStepKind::Delimited(DelimitedConstruction { metadata: BlockParsingMetadata::default(), params })) }
                    / ordered_construction(mode) params:table_params(start, offset) { Ok(BlockStepKind::Table(TableConstruction { metadata: BlockParsingMetadata::default(), params })) }
                    / verbatim:styled_verbatim_paragraph(start, offset, &block_metadata) { verbatim.map(BlockStepKind::Block) }
            / recovered:excessive_list_item(start, offset, &block_metadata) { recovered.map(BlockStepKind::Block) }
                    / extension:extension_macro(start, offset, &block_metadata) { extension.map(BlockStepKind::Block) }
                    / image:image(start, offset, &block_metadata) { image.map(BlockStepKind::Block) }
                    / audio:audio(start, offset, &block_metadata) { audio.map(BlockStepKind::Block) }
                    / video:video(start, offset, &block_metadata) { video.map(BlockStepKind::Block) }
                    / toc:toc(start, offset, &block_metadata) { toc.map(BlockStepKind::Block) }
                    / thematic_break:thematic_break(start, offset, &block_metadata) { thematic_break.map(BlockStepKind::Block) }
                    / page_break:page_break(start, offset, &block_metadata) { page_break.map(BlockStepKind::Block) }
                    / ordered_construction(mode) body_offset:position!() kind:committed_list_kind(offset, &block_metadata, true) { Ok(BlockStepKind::List(ListEntry { start, body_offset, metadata: None, kind })) }
                    / ordered_construction(mode) params:standalone_quote_params(start, offset, &block_metadata) { Ok(BlockStepKind::Quote(QuoteConstruction { metadata: BlockParsingMetadata::default(), params })) }
                    / paragraph:paragraph(start, offset, &block_metadata) { paragraph.map(BlockStepKind::Block) }
                ) {
                    block.map(|content| commit_content(state, block_metadata, content))
                }
            )
        )
        { block }

        /// Single-line comment that becomes a block in the AST.
        /// Line comments begin with `//` (but not `///` or `////` which are block comment delimiters).
        rule comment_line_block(offset: usize) -> Result<Block<'input>, Error>
        = comment_line_prefix() content:$([^'\n']*) end:position!() (eol() / ![_])
        {
            // `end` is captured before consuming the trailing newline so the
            // comment's location doesn't include it.
            Ok(Block::Comment(Comment {
                kind: CommentKind::Line,
                prefix_events: None,
                content: content.into(),
                location: state.create_location(span_start + offset, end + offset),
            }))
        }

        rule comment_line_prefix()
        = "//" !"/"

        rule leading_comment() -> Result<Block<'input>, Error>
        = comment_line_block(0)
        / start:position!() block:comment_block(start, 0, &BlockParsingMetadata::new(state.options.compatibility_mode)) { block }

        // Consume a block comment as a whole so its contents cannot become
        // header attributes, author information or revision information.
        rule header_comment()
        = comment()
        / start:position!() result:comment_block(start, 0, &BlockParsingMetadata::new(state.options.compatibility_mode)) {?
            result.map(|_| ()).map_err(|_| "invalid header comment")
        }

        /// Like `comment_line_block` but leaves the trailing newline unconsumed
        /// (lookahead instead of consume). Used in list continuations so that a
        /// `+` continuation following the comment can still match, since
        /// continuation markers expect a leading newline before the `+`.
        rule comment_line_block_keep_eol(offset: usize) -> Result<Block<'input>, Error>
        = comment_line_prefix() content:$([^'\n']*) end:position!() &(eol() / ![_])
        {
            Ok(Block::Comment(Comment {
                kind: CommentKind::Line,
                prefix_events: None,
                content: content.into(),
                location: state.create_location(span_start + offset, end + offset),
            }))
        }

        // Check if the upcoming content is a section at same or higher level (which
        // should not be parsed as content)
        //
        // This rule skips optional metadata (anchors, attributes, etc.) before checking
        // the section level, so that `[[anchor]]\n== Section` is correctly identified as
        // a sibling section.
        //
        // Checks both ATX-style (= or #) and setext-style (underlined) sections.
        rule same_or_higher_level_section(offset: usize, parent_section_level: Option<SectionLevel>) -> ()
        // Standalone document attributes must take effect before comparing section levels.
        = check_section_blocks() !document_attribute_match()
          parent:({? parent_section_level.ok_or("no parent section") })
          metadata:block_metadata_item_match()* start:position!()
          base:(marker:section_marker() &whitespace() { marker.1 } / &setext_section_lookahead(offset))
          {?
              let preview = preview_heading(state, &metadata, false);
              let level = apply_leveloffset(state, base, start + offset, Some(preview.offset));
              (!preview.style.discrete && level < parent).then_some(()).ok_or("heading belongs to its parent")
          }

        // A delimiter after a term starts a block unless the preceding
        // continuation already ended at an underlined heading.
        rule setext_section_lookahead(offset: usize) -> SectionLevel
        = start:position!() detached:detached_block_start(offset)? title:setext_title_text() eol()
          base:setext_section_base(title, offset + start, Some(&[]))
        {?
            (detached.is_some() || !title_looks_like_description_list(title))
                .then_some(base).ok_or("description list")
        }

        // Marker-only lines can close inline formatting. Require a separator and
        // title before recognizing a heading or consuming heading metadata.
        rule atx_heading_prefix()
        = #{|input, start| {
            match atx_marker_width(&input[start..]) {
                Some(width) => peg::RuleResult::Matched(start + width, ()),
                None => peg::RuleResult::Failed,
            }
        }}

        // Recognize heading syntax before metadata can register title macros.
        rule atx_heading_match()
        = block_metadata_sequence_match() atx_heading_prefix()

        // Resolve the metadata once. Trying a discrete heading first and
        // backtracking to a section would apply a relative offset twice.
        rule heading(offset: usize, parent: Option<SectionLevel>, kind: Option<SectionKind>, mode: ConstructionMode, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = start:position!()
          &(check_section_blocks() heading_match(offset, parent)
            / &['[' | '.'] &heading_match(offset, None) discrete_heading_metadata())
          metadata:(bm:heading_metadata(offset, parent) {? bm.map_err(|_| "heading metadata") })
          block:(
              discrete_heading(metadata.discrete) heading:discrete_header(start, offset, &metadata) { heading }
              / check_section_blocks() section:section(start, offset, parent, kind, mode, direct, metadata) { section }
          ) { block }

        rule heading_match(offset: usize, parent: Option<SectionLevel>)
        = atx_heading_match()
        / asciidoctor_mode() (!check_line_is_description_list(offset) / detached_block_start(offset))
          setext_section_match(offset, parent)

        // Only a discrete heading can bypass the parent and compound block
        // checks. Its style can follow a dot title or an attribute entry.
        rule discrete_heading_metadata()
        = lines:block_metadata_item_match()+ discrete_heading_style(&lines)

        rule discrete_heading_style(lines: &[HeadingMetadata<'input>])
        = {? (!lines.is_empty() && preview_heading(state, lines, false).style.discrete)
            .then_some(()).ok_or("not a discrete heading") }

        rule discrete_heading(discrete: bool)
        = {? discrete.then_some(()).ok_or("not a discrete heading") }

        rule heading_line(offset: usize, metadata: &BlockParsingMetadata<'input>, parent: Option<SectionLevel>) -> HeadingLine<'input>
        = start:position!() marker:section_level(offset) end:position!() whitespace()
          title:section_title(offset, metadata, marker.0) title_end:position!() &(eol() / ![_])
          { HeadingLine { title, level: marker.1, marker: start..end, title_end } }
        / start:position!() title:setext_title_text() title_end:position!() eol()
          level:setext_section_level(title, offset + start, parent, None)
          {
              HeadingLine {
                  title: parse_heading_title(state, metadata, title, start, offset),
                  level,
                  marker: start..title_end,
                  title_end,
              }
          }

        rule discrete_header(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = line:heading_line(offset, block_metadata, None)
        {
            let HeadingTitle { title, natural, anchor } = line.title?;
            let level = line.level;
            let location = state.create_block_location(start, span_end, offset);

            // `float` is a legacy alias for the `discrete` block style (older
            // AsciiDoc called these "floating titles"). Surface its use so authors
            // can migrate to `discrete`. Only the style form reaches this rule.
            if block_metadata.metadata.style.as_deref() == Some("float") {
                let warning_location = state.create_error_source_location(
                    state.create_block_location(start, span_end, offset),
                );
                state.add_warning(Warning::new(
                    WarningKind::LegacyFloatDiscreteHeading,
                    Some(warning_location),
                ));
            }

            let id_settings =
                section::SectionIdSettings::from_attributes(state.arena, &state.document_attributes);
            let reference_text =
                heading_reference_text(state, &block_metadata.metadata, anchor.as_ref(), natural);
            let mut metadata = block_metadata.metadata.clone();
            attach_heading_anchor(&mut metadata, anchor);
            let mut heading = DiscreteHeading::parsed(
                metadata,
                title,
                level,
                id_settings,
                location,
            );
            heading.reference_text = Some(reference_text);
            Ok(Block::DiscreteHeading(Box::new(heading)))
        }

        rule document_attribute_block(offset: usize) -> Result<Block<'input>, Error>
        = start:position!() att:document_attribute_match() end:position!()
          detached_metadata_after_entry(start + offset, offset)?
        {
            let location = state.create_block_location(start, end, offset);
            let event = state
                .apply_document_attribute(&att, false, location.clone())
                .unwrap_or_else(|| DocumentAttribute::rejected(att.attribute_name(), location));
            Ok(Block::DocumentAttribute(event))
        }

        rule section(start: usize, offset: usize, parent_section_level: Option<SectionLevel>, direct_parent_section_kind: Option<SectionKind>, mode: ConstructionMode, direct: Option<&Direct<'input>>, block_metadata: BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = line:heading_line(offset, &block_metadata, parent_section_level)
        section_header:({
            let location = state.create_block_location(line.marker.start, line.title_end, offset);
            Ok::<ParsedSectionHeader<'input>, Error>(register_section_header(
                state,
                &block_metadata,
                line.title?,
                line.level,
                location,
                direct_parent_section_kind,
            ))
        })
        content:section_content(mode, direct, offset, Some(expected_child_level(
            line.level,
            SectionKind::from_style(block_metadata.metadata.style.as_deref()),
            is_book_doctype(&state.document_attributes),
        )), Some(SectionKind::from_style(block_metadata.metadata.style.as_deref())))?
        {
            let ParsedSectionHeader { title, anchor, numbering, reference_text, id_settings, heading_location } = section_header?;
            tracing::debug!(offset, "parsing section block");

            let level = line.level;
            if let Some(parent_level) = parent_section_level {
                if level < parent_level || level > 5 {
                    return Err(Error(crate::error::Detail::NestedSectionLevelMismatch(
                        Box::new(state.create_error_source_location(state.create_block_location(line.marker.start, line.marker.end, offset))),
                        level + 1,
                        parent_level + 1,
                    )));
                }
                if level > parent_level {
                    let heading = state.create_block_location(line.marker.start, line.marker.end, offset);
                    warn_for_skipped_level(state, mode, parent_level, level, heading);
                }
            }

            let location = state.create_block_location(start + offset, state.visible_end(span_end + offset), 0);

            // Classify the section before the post-parse numbering pass applies
            // special-section rules to the complete section tree.
            let kind = SectionKind::from_style(block_metadata.metadata.style.as_deref());

            let mut metadata = block_metadata.metadata;
            attach_heading_anchor(&mut metadata, anchor);
            let mut section = Section::parsed(
                metadata,
                title,
                level,
                content.unwrap_or(Ok(Vec::new()))?,
                kind,
                numbering,
                location,
            );
            section.reference_text = Some(reference_text);
            section.set_id_settings(id_settings);
            section.heading_location = heading_location;
            Ok(Block::Section(Box::new(section)))
        }

        // A matched heading already passed the metadata check. Only the
        // lookahead must decide whether an equals underline starts the body.
        rule setext_underline(title_width: usize, start: usize, metadata: Option<&[HeadingMetadata<'input>]>) -> SectionLevel
        = underline:$(['-' | '~' | '^' | '+']+) &(eol() / ![_])
        {?
            if !setext::is_enabled(state.options.compatibility_mode)
                || !setext::width_ok(title_width, underline.len())
            {
                return Err("not a Setext underline");
            }
            setext::underline_level(underline).ok_or("mixed Setext underline")
        }
        / document_title_underline(title_width) {?
            metadata.is_none_or(|lines| !at_document_level(state, start, lines))
                .then_some(0).ok_or("document title")
        }

        rule setext_section_base(title: &str, start: usize, metadata: Option<&[HeadingMetadata<'input>]>) -> SectionLevel
        = setext_underline(setext::source_title_width(title, state.raw_cell_separator), start, metadata)

        rule setext_section_level(title: &str, start: usize, parent: Option<SectionLevel>, metadata: Option<&[HeadingMetadata<'input>]>) -> SectionLevel
        = base:setext_section_base(title, start, metadata) {?
            let level = apply_leveloffset(state, base, start, None);
            parent.is_none_or(|expected| level >= expected)
                .then_some(level).ok_or("section level mismatch with parent")
        }

        rule setext_section_match(offset: usize, parent_section_level: Option<SectionLevel>)
        = metadata:block_metadata_item_match()*
          start:position!()
          &(title:setext_title_text() eol()
            setext_section_level(title, offset + start, parent_section_level, Some(&metadata)))
          !(discrete_heading_style(&metadata) discrete_setext_block())

        rule alternate_list_marker()
        = whitespace()* ("•" / ['a'..='z' | 'A'..='Z'] "."
            / ['I' | 'V' | 'X' | 'i' | 'v' | 'x']+ ")") whitespace()

        // Asciidoctor checks blocks before discrete headings. Reserve its
        // alternate list markers and fence forms even when the ordinary
        // block parser keeps them as text, so the next delimiter survives.
        rule discrete_setext_block()
        = at_list_item_start() / at_callout_list_item() / alternate_list_marker()
        / whitespace()* [^' ' | '\t' | '\n']
          (!(description_list_marker() &(whitespace() / eol() / ![_])) [^'\n'])*
          description_list_marker() &(whitespace() / eol() / ![_])
        / media_block_ahead_true() / toc_block_ahead() / extension_macro_source()
        / "```" !"`" / block_open() &(eol() / ![_])

        rule block_metadata(offset: usize, parent_section_level: Option<SectionLevel>) -> Result<BlockParsingMetadata<'input>, Error>
        = metadata:block_metadata_with_title(offset, parent_section_level, true) { metadata }

        // Headings display their own text, so ignore macros in preceding dot-titles.
        rule heading_metadata(offset: usize, parent_section_level: Option<SectionLevel>) -> Result<BlockParsingMetadata<'input>, Error>
        = metadata:block_metadata_with_title(offset, parent_section_level, false) { metadata }

        rule block_metadata_with_title(offset: usize, parent_section_level: Option<SectionLevel>, parse_title: bool) -> Result<BlockParsingMetadata<'input>, Error>
        // Media macros and Markdown fences can supply their own attributes.
        // Other blocks without a metadata prefix use the document defaults directly.
        = !block_metadata_line_match() !media_block_ahead_true() !markdown_code_delimiter() {
            let mut metadata = BlockParsingMetadata::new(state.options.compatibility_mode);
            if let Some(context) = crate::extensions::SourceContext::capture(state) {
                metadata.metadata.source_context = Some(context);
            }
            metadata.parent_section_level = parent_section_level;
            metadata.hardbreaks = state.hardbreaks && metadata.substitutions.enabled(Substitution::PostReplacements);
            Ok(metadata)
        }
        / meta_start:position!() lines:block_metadata_lines(offset)
          result:resolve_block_metadata(offset, parent_section_level, parse_title, meta_start, lines) { result }

        rule resolve_block_metadata(offset: usize, parent_section_level: Option<SectionLevel>, parse_title: bool, meta_start: usize, lines: Vec<(BlockMetadataLine<'input>, usize)>) -> Result<BlockParsingMetadata<'input>, Error>
        = block_start:position!() media_ahead:media_block_ahead() form:attribute_block_form(offset)
        {
            let mut attributes = ParsedAttributeList::default();
            let meta_end = lines.last().map_or(meta_start, |(_, end)| *end);

            for (line, _) in lines {
                match line {
                    BlockMetadataLine::Anchor(value) => push_metadata_anchor(state, &mut attributes.metadata, value)?,
                    BlockMetadataLine::Attributes(raw) => {
                        let parsed = parse_block_attribute_list(
                            state, raw.source, raw.start, BlockAttributeMode::Block, offset,
                        )?;
                        if !parse_title && parsed.clears_heading_style {
                            attributes.metadata.first_source = None;
                        }
                        attributes.merge(parsed, state.options.compatibility_mode);
                    },
                    BlockMetadataLine::DocumentAttribute(declaration, location) => {
                        if state.is_untitled_header_entry(location.absolute_start) {
                            state.apply_untitled_header_entry(&declaration, location);
                        } else if let Some(event) = state.apply_document_attribute(
                            &declaration,
                            false,
                            location,
                        ) {
                            attributes.metadata.push_prefix_event(Block::DocumentAttribute(event));
                        }
                    },
                    BlockMetadataLine::Comment(comment) => {
                        let comment = metadata_comment(state, comment)?;
                        attributes.metadata.push_prefix_event(comment);
                    },
                    BlockMetadataLine::Title { source, start, end } => {
                        attributes.title = Some(TitleSource::Dot { source, start, end });
                    }
                }
            }
            let media_ahead = media_ahead && !style_overrides_block_form(state.options.compatibility_mode, attributes.metadata.style.as_deref());
            let media_attributes = if media_ahead {
                media_attributes_ahead(state, block_start, offset).map(|raw| -> Result<_, Error> {
                    let parsed = parse_block_attribute_list(
                        state, raw.source, raw.start, BlockAttributeMode::Macro, offset,
                    )?;
                    attributes.title = parsed.title.or_else(|| attributes.title.take());
                    Ok(Box::new(parsed.metadata))
                }).transpose()?
            } else { None };
            if parse_title {
                if !media_ahead {
                    route_block_positions(state, &mut attributes, form);
                }
            } else {
                let style = attributes.metadata.style.as_ref().map(|style| state.intern_text(style));
                attributes.metadata.style = select_heading_style(
                    attributes.metadata.first_source.as_ref().map(|source| source.source),
                    style,
                    state.options.compatibility_mode,
                ).map(Into::into);
            }
            let image_ahead = media_ahead && state.source_tail(block_start + offset).is_some_and(|tail| tail.starts_with("image::"));
            let style_alt = attributes.take_style_alt(state, form);
            let image_alt = resolve_block_content_attributes(state, &mut attributes, media_attributes.as_deref(), image_ahead)?;
            attributes.metadata.alt_source = style_alt;
            // Titles use the completed metadata attributes, including entries
            // after the title line. Only the last authored title is displayed.
            let title = if let Some(source) = attributes.title.take().filter(|_| parse_title) {
                match resolve_title(state, source, offset) {
                    Ok(title) => title,
                    Err(error) => {
                        state.add_warning(crate::Warning::new(
                            crate::WarningKind::ContentRecovery {
                                message: format!("failed to parse block title, skipping: {error:?}").into(),
                            },
                            error.location().cloned(),
                        ));
                        TitleSlot::default()
                    }
                }
            } else {
                TitleSlot::default()
            };
            if meta_start != meta_end {
                attributes.metadata.location = Some(state.create_block_location(meta_start, meta_end, offset));
            }
            let mut result = finish_block_parsing_metadata(
                state,
                attributes,
                title,
                parent_section_level,
            )?;
            result.media_attributes = media_attributes;
            result.image_alt = image_alt;
            Ok(result)
        }

        // Comments carry metadata forward only after an authored metadata line.
        rule block_metadata_lines(offset: usize) -> Vec<(BlockMetadataLine<'input>, usize)>
        = &block_metadata_line_match() lines:(
            line:(
                line:block_metadata_line(offset) end:position!() adjacent_comments()? { (line, end) }
                / comment:metadata_comment_line(offset) end:position!() { (BlockMetadataLine::Comment(comment), end) }
            ) eol()* { line }
        )* { lines }
        / { Vec::new() }

        rule block_metadata_line(offset: usize) -> BlockMetadataLine<'input>
        = &['['] anchor:anchor(offset) { BlockMetadataLine::Anchor(anchor) }
        / &['['] attr:raw_attributes_line() { BlockMetadataLine::Attributes(attr) }
        / &[':'] doc_attr:document_attribute_line(offset) { BlockMetadataLine::DocumentAttribute(doc_attr.0, doc_attr.1) }
        / &['.'] title:title_line() { title }

        rule metadata_comment_line(offset: usize) -> MetadataComment<'input>
        = start:position!() "//" !"/" content:$([^'\n']*) end:position!() (eol() / ![_]) {
            MetadataComment::Line(Comment { kind: CommentKind::Line, prefix_events: None, content: content.into(), location: state.create_location(start + offset, end + offset) })
        }
        / start:position!() params:comment_block_params(start, offset) { MetadataComment::Delimited(params) }

        rule block_metadata_sequence_match()
        = block_metadata_item_match()*

        rule block_metadata_item_match() -> HeadingMetadata<'input>
        = entry:block_metadata_line_match() eol()* (metadata_comment_match() eol()*)* { entry }

        rule metadata_comment_match()
        = comment_line()
        / comment_block_match()

        // A delimited comment block, through its closing delimiter when present.
        rule comment_block_match()
        = delimiter:comment_delimiter() (eol() / ![_])
          until_block_close(delimiter) (eol() &block_close_delim(delimiter))? block_close_delim(delimiter)?

        // Reuse block-start rules before selected attributes can register inline content.
        rule attribute_block_form(offset: usize) -> AttributeBlockForm<'input>
        = form:&(open:block_open() (eol() / ![_]) { AttributeBlockForm::Delimited(open.0, open.2) }) { form }
        / &(table_delimiter() (eol() / ![_])) { AttributeBlockForm::Table }
        / &(media_block_ahead_true() / at_list_item_start() / at_callout_list_item()
            / check_line_is_description_list(offset) / toc_block_ahead() / ("<<<" &eol()*<2,2>) / "> "
            / thematic_break_marker()) { AttributeBlockForm::NonParagraph }
        / { AttributeBlockForm::Paragraph }

        // A space immediately after image:: or audio:: starts a description,
        // while video targets use their own less restrictive playlist syntax.
        rule media_block_ahead_true()
        = ("image::" (#{image_data_uri} {} / source_match())
          / "audio::" source_match()
          / "video::" [^'[' | '\n' | '\r']+)
          "[" attribute_list_content(BlockAttributeMode::Macro) block_macro_end()

        rule toc_block_ahead()
        = "toc::" "[" attribute_list_content(BlockAttributeMode::Macro) block_macro_end()

        rule block_macro_end()
        = [' ' | '\t' | '\r']* &(eol() / ![_])

        // Match metadata in lookahead without expanding attributes or titles.
        rule block_metadata_line_match() -> HeadingMetadata<'input>
        = &['['] raw:$(attribute_or_anchor_line_match()) { HeadingMetadata::Attributes(raw.trim_end_matches('\n')) }
        / &[':'] entry:document_attribute_match() (eol() / ![_]) { HeadingMetadata::Entry(entry) }
        / &['.'] title_line_match() { HeadingMetadata::Other }

        rule title_line_text()
        = ![' ' | '\t' | '\n' | '\r' | '.'] [^'\n']+

        rule title_line_match()
        = period() title_line_text() (eol() / ![_])

        rule title_line() -> BlockMetadataLine<'input>
        = period() start:position!() title:$(title_line_text()) end:position!() eol()
        {
            tracing::debug!(start, end, "Found title line in block metadata");
            BlockMetadataLine::Title { source: title, start, end }
        }

        // A document attribute line in block metadata context
        // This allows document attributes to be set between block attributes and the block content
        // Uses the same parsing logic as document attributes in the header
        rule document_attribute_line(offset: usize) -> (AttributeDeclaration<'input>, Location)
        = start:position!() attr:document_attribute_match() end:position!() eol()
        {
            tracing::debug!("Found document attribute in block metadata");
            (attr, state.create_block_location(start, end, offset))
        }

        rule check_section_blocks()
        = {? (state.block_context == BlockContext::Document).then_some(()).ok_or("section blocks are not allowed in compound content") }

        rule section_marker() -> (&'input str, SectionLevel)
        = level:$(("=" / "#")*<1,6>)
        {
            (level, SectionLevel::try_from(level.len()).unwrap_or(1) - 1)
        }

        rule section_level(offset: usize) -> (&'input str, SectionLevel)
        = marker:section_marker() {
            (marker.0, apply_leveloffset(state, marker.1, span_start + offset, None))
        }

        rule at_line_start(offset: usize)
        = pos:position!()
        {?
            let absolute_pos = pos + offset;
            let at_line_start = absolute_pos == 0 || {
                let prev_byte_pos = absolute_pos.saturating_sub(1);
                state.source_byte(prev_byte_pos).is_some_and(|b| b == b'\n')
            };

            if !at_line_start {
                return Err("expected line start");
            }

            Ok(())
        }

        // A matching closing marker must follow horizontal whitespace and a
        // nonempty title. Only Asciidoctor mode strips it before the anchor check.
        rule atx_title(marker: &str, offset: usize) -> &'input str
        = title:$([^'\n']*) {
            if !(marker.contains('#') && marker.contains('='))
                && let Some(prefix) = title.strip_suffix(marker)
            {
                let text = prefix.trim_end_matches([' ', '\t']);
                if !text.is_empty() && text.len() < prefix.len() {
                    let mode = state.options.compatibility_mode;
                    let location = state.create_block_location(span_end - marker.len(), span_end, offset);
                    state.add_warning(Warning::new(
                        WarningKind::DeprecatedHeadingMarker { mode },
                        Some(state.create_error_source_location(location)),
                    ));
                    if mode == CompatibilityMode::Asciidoctor {
                        return text;
                    }
                }
            }
            title
        }

        // An anchor that ends the line becomes the heading's ID.
        rule section_title(offset: usize, block_metadata: &BlockParsingMetadata<'input>, marker: &str) -> Result<HeadingTitle<'input>, Error>
        = title:atx_title(marker, offset)
        {
            tracing::debug!(title_start = span_start, title_end = span_end, "Found section title");
            parse_heading_title(state, block_metadata, title, span_start, offset)
        }

        rule direct_storage<'a>(direct: Option<&'a Direct<'input>>) -> &'a Direct<'input>
        = #{|_, pos| match direct {
            Some(builder) => peg::RuleResult::Matched(pos, builder),
            None => peg::RuleResult::Failed,
        }}

        rule section_content(mode: ConstructionMode, direct: Option<&Direct<'input>>, offset: usize, parent_section_level: Option<SectionLevel>, direct_parent_section_kind: Option<SectionKind>) -> Result<Vec<Block<'input>>, Error>
        = builder:direct_storage(direct) blocks:document_blocks(builder, offset, parent_section_level, direct_parent_section_kind) { blocks }
        / recursive_construction(mode) blocks:blocks(offset, parent_section_level, direct_parent_section_kind) { blocks }
        / { Ok(vec![]) }

        rule block_generic(offset: usize, parent_section_level: Option<SectionLevel>, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = start:position!()
          block_metadata:(metadata:block_metadata(offset, parent_section_level) {?
            metadata.map_err(|_| {
                tracing::error!("error parsing block metadata in block_generic");
                "block metadata parse error"
            })
          })
          accepted:(
            params:generic_delimited_params(start, offset) { AcceptedBlock::Delimited(params) }
            / block:(
                table_block(start, offset, &block_metadata, direct)
                / styled_verbatim_paragraph(start, offset, &block_metadata)
                / excessive_list_item(start, offset, &block_metadata)
                / extension_macro(start, offset, &block_metadata)
                / image(start, offset, &block_metadata)
                / audio(start, offset, &block_metadata)
                / video(start, offset, &block_metadata)
                / toc(start, offset, &block_metadata)
                / thematic_break(start, offset, &block_metadata)
                / page_break(start, offset, &block_metadata)
                / list(start, offset, &block_metadata, direct)
                / params:standalone_quote_params(start, offset, &block_metadata) { build_quote(state, &block_metadata, &params) }
                / paragraph_with_list_boundary(start, offset, &block_metadata, ParagraphEnd::Normal, direct)
            ) { AcceptedBlock::Ready(block) }
          ) {
            let mut block = match accepted {
                AcceptedBlock::Delimited(params) => build_delimited_block(state, block_metadata, &params)?,
                AcceptedBlock::Ready(block) => block?,
            };
            assign_block_caption(state, &mut block);
            Ok(block)
          }

        // Block parsing for continuation context - lists inside continuations cannot consume
        // further continuations (those belong to the parent item that started the continuation)
        // Comments before attached content do not consume its continuation.
        // Keep comment-only and next-item cases on the existing path.
        rule block_in_continuation(offset: usize, parent_section_level: Option<SectionLevel>, parent_marker: Option<ListMarker<'input>>, prefix: AttachmentStart) -> Result<Block<'input>, Error>
        = depth:enter_block(offset) value:recognized_block_in_continuation(offset, parent_section_level, parent_marker, ConstructionMode::Recursive, prefix)
        { drop(depth); value.and_then(|value| value.into_ready(state)) }

        rule recognized_block_in_continuation(offset: usize, parent_section_level: Option<SectionLevel>, parent_marker: Option<ListMarker<'input>>, mode: ConstructionMode, prefix: AttachmentStart) -> Result<BlockStepKind<'input>, Error>
        = &initial_list_title(offset)
          block:styled_title_paragraph(offset, parent_section_level, parent_marker) { block }
        / block:returned_plus(offset, parent_section_level, parent_marker, prefix) { block.map(BlockStepKind::Block) }
        / continuation_comments() !(list_continuation_metadata() eol()* list_continuation_line()) !eol() !at_list_item_start()
          !at_callout_list_item() !check_line_is_description_list(offset)
          !list_continuation_line()
          block:recognized_continuation_block(offset, parent_section_level, parent_marker, mode, AttachmentStart::AfterComment) { block }
        / block:recognized_continuation_block(offset, parent_section_level, parent_marker, mode, prefix) { block }

        // The first adjacent paragraph reads a dot-title as text. Resolve
        // its attributes without consuming the title as block metadata.
        rule initial_list_title(offset: usize)
        = &"[" pos:position!() scope:list_item_scope(offset)
          ({? (scope.continuation == Continuation::Direct
              && state.list_boundary == Some(ListBoundary::FirstLine(pos + offset)))
            .then_some(()).ok_or("not the first paragraph") })
          ordinary_item_attributes(offset) (list_continuation_line() adjacent_list_attributes()?)? title_line_match()

        rule list_title_attributes(offset: usize) -> Vec<(BlockMetadataLine<'input>, usize)>
        = lines:(&"[" line:block_metadata_line(offset) end:position!() adjacent_comments()? { (line, end) })+
          { lines }

        rule styled_title_paragraph(offset: usize, level: Option<SectionLevel>, parent: Option<ListMarker<'input>>) -> Result<BlockStepKind<'input>, Error>
        = start:position!()
          before:list_title_attributes(offset)
          after:(list_continuation_line() more:list_title_attributes(offset)? { more.unwrap_or_default() })?
          active:({ after.is_some() })
          lines:({ let mut lines = before; lines.extend(after.into_iter().flatten()); lines })
          title_end:&(title_line_match()+ end:position!() { end })
          indented:({ active && matches!(state.source_byte(title_end + offset), Some(b' ' | b'\t')) })
          boundary:({ if indented { ParagraphEnd::Normal } else { ParagraphEnd::attached(parent) } })
          metadata:(bm:resolve_block_metadata(offset, level, true, start, lines) {? bm.map_err(|_| "list attributes") })
          block:paragraph_body(start, offset, &metadata, boundary, None, None, !active)
          {
              let content = BlockStepKind::Block(block?);
              let next = span_end + offset + 1;
              state.list_boundary = if active && title_end >= span_end {
                  Some(ListBoundary::PendingAttachment(next))
              } else {
                  ListBoundary::after_attachment(&content, indented,
                      style_overrides_block_form(state.options.compatibility_mode, metadata.metadata.style.as_deref()), next)
              };
              Ok(commit_content(state, metadata, content))
          }

        // A nested list leaves the plus in the parent item's text. When
        // metadata gives that plus its own paragraph, retain its anchors.
        // Leave the marker available to attach a following block.
        rule returned_plus(offset: usize, level: Option<SectionLevel>, parent: Option<ListMarker<'input>>, prefix: AttachmentStart) -> Result<Block<'input>, Error>
        = &("[" / "." / "+") ({? (matches!(parent, Some(ListMarker::Ordered(_) | ListMarker::Unordered(_) | ListMarker::Callout))
                || matches!(prefix, AttachmentStart::Adjacent | AttachmentStart::Returned) && matches!(parent, Some(ListMarker::Description(_))))
                .then_some(()).ok_or("list item") })
          returned_plus_ahead(offset, prefix)
          start:position!() metadata:(
              &returned_ancestor_metadata(offset) metadata:metadata_across_plus(offset, level, true) { metadata }
              / block_metadata(offset, level)
          ) plus:position!()
          style:({ metadata.as_ref().ok().and_then(|m| m.metadata.style.as_deref()) })
          indented:(&("+" eol() whitespace()) { true } / { false })
          separated:({ state.list_boundary == Some(ListBoundary::AfterBlank(plus + offset)) })
          boundary:({ ParagraphEnd::for_attachment(state.options.compatibility_mode, !separated, parent, style, indented) })
          repeated:(&("+" eol() list_continuation_line()) { true } / { false })
          verbatim:({ style_overrides_block_form(state.options.compatibility_mode, style) })
          literal_after_gap:(&("+" eol() eol()+ &whitespace() !attached_list_marker() !at_callout_list_item())
              { verbatim } / { false })
          next_attributes:(&("+" eol() continuation_attribute_lines(offset) list_continuation_line()
              (detached_list_block() / comment_line()+ ![_])) { !verbatim }
              / &("+" eol() adjacent_list_attributes()
              (eol()+ &whitespace() / eol() adjacent_list_attributes()?)?
              !eol() !comment_line() !list_continuation_line() !list_block_delimiter() !attached_list_marker()
              !at_callout_list_item() !atx_heading_prefix() &[_]) { !verbatim } / { false })
          split:(&("+" eol() (eol() !unused_continuation_attributes(offset) continuation_attribute_lines(offset)?
                / continuation_attribute_lines(offset) eol()) list_continuation_line()) { true } / { false })
          content:(
              ({? (repeated && plus == start).then_some(()).ok_or("repeated returned plus") }) "+" { "+" }
              / ({? split.then_some(()).ok_or("separate returned paragraphs") }) "+"
              (&(eol() eol()) / {? (!verbatim).then_some(()).ok_or("verbatim attributes") }) { "+" }
              / ({? (literal_after_gap || next_attributes).then_some(()).ok_or("separate paragraph") }) "+" { "+" }
              / ({? verbatim.then_some(()).ok_or("verbatim style") })
              text:returned_verbatim(offset, parent) { text }
              / ({? (indented || separated).then_some(()).ok_or("attached paragraph") })
                text:$("+" (eol() !paragraph_line_boundary(offset, boundary) [^'\n']+)+) { text }
              / &("+" eol() comment_line()* !paragraph_line_boundary(offset, boundary)
                   (!attached_list_marker() / {? paragraph_style(state.options.compatibility_mode, style)
                        .then_some(()).ok_or("paragraph style") }) !eol() [_])
              text:$("+" (eol() !paragraph_line_boundary(offset, boundary) [^'\n']+)+) { text }
              / "+" eol() comment_line()+ adjacent_list_attributes() &eol() { "+" }
              / "+" eol() eol() unused_continuation_attributes(offset) { "+" }
              / "+" eol() eol() detached_list_block() { "+" }
              / "+" &(eol() adjacent_list_attributes() list_continuation_line()? list_block_delimiter() repeated_list_scope(offset)) { "+" }
              / "+" &(eol() eol()+ !parent_list_item(offset) attached_list_marker()) { "+" }
              / "+" &(eol() trailing_block_metadata_match()) { "+" }
              / &"+" { "+" }
          )
          gap:(({? split.then_some(()).ok_or("no returned plus") }) eol() &eol())?
          {
              if repeated {
                  Continuation::record_plus(state, state.list_scope_offset(offset), content);
              }
              let next = span_end + offset + 1;
              state.list_boundary = if gap.is_some() && !verbatim {
                state.list_item_scope.filter(|scope| scope.continuation != Continuation::Repeated)
                    .map(|_| ListBoundary::AfterBlank(next))
              } else if split || literal_after_gap || next_attributes || repeated && plus == start {
                  Some(ListBoundary::Returned(next))
              } else {
                  ListBoundary::returned(state, content, next)
              };
              build_paragraph(state, &metadata?, ParagraphParams {
                  start, content_start: plus, end: plus + content.len(), offset, content, admonition: None,
              })
          }

        // The returned plus starts a verbatim paragraph. An active
        // continuation can bring a whole fenced or indented block with it.
        rule returned_verbatim(offset: usize, parent: Option<ListMarker<'input>>) -> &'input str
        = &("+" eol() list_attribute_line()* whitespace()) text:verbatim_paragraph_content(offset, None, false) { text }
        / &("+" eol() list_attribute_line()* list_block_delimiter())
          text:verbatim_paragraph_content(offset, parent, false) { text }
        / text:$("+" (eol() !list_continuation_line() !list_block_delimiter()
              !attached_list_boundary(offset, parent) !at_callout_parent_item(offset) [^'\n']+)+) { text }

        // After a nested definition, a blank can return a continuation to
        // its parent. The next plus is text with both sets of attributes.
        rule returned_ancestor_metadata(offset: usize)
        = &"[" pos:position!() scope:list_item_scope(offset)
          ({? (scope.continuation == Continuation::Embedded && state.list_boundary != Some(ListBoundary::Returned(pos + offset)))
              .then_some(()).ok_or("no embedded list") })
          continuation_attribute_lines(offset) eol()+ "+" eol() continuation_attribute_lines(offset) &list_continuation_line()

        rule returned_plus_ahead(offset: usize, prefix: AttachmentStart)
        = pos:position!() &("+" eol()
            (!list_continuation_line() / scope:list_item_scope(offset) {?
                (scope.continuation == Continuation::Embedded).then_some(()).ok_or("no embedded list")
            })
            !detached_after_repeated_plus(offset)
            (eol()+ &(attached_list_marker() / whitespace())
              / eol() (&unused_continuation_attributes(offset)
                  / &(list_continuation_line() (list_block_delimiter() / parent_list_item(offset) repeated_list_scope(offset)))
                  / !dropped_list_continuation(offset)))?
            !eol() !parent_list_item(offset)
            (!at_callout_list_item() / {? (state.pending_callouts.is_empty()
                || state.list_boundary == Some(ListBoundary::AfterBlank(pos + offset)))
                .then_some(()).ok_or("callout list") })
            (!trailing_block_metadata_match() / description_parent(offset) !ordinary_parent(offset) !callout_parent(offset)) [_])
          scope:list_item_scope(offset) {?
              (matches!(state.list_boundary, Some(ListBoundary::Returned(next) | ListBoundary::AfterBlank(next)) if next == pos + offset)
                || matches!(state.list_boundary, Some(ListBoundary::Attached(next) | ListBoundary::Indented(next) | ListBoundary::Verbatim(next)) if next == pos + offset)
                    && scope.continuation.retains_plus())
                  .then_some(()).ok_or("no returned paragraph")
          }
        / &returned_ancestor_metadata(offset)
        / &"[" ({? (prefix == AttachmentStart::Returned).then_some(()).ok_or("no returned definition") })
          &(list_continuation_metadata() eol()* list_continuation_line() !eol() !parent_list_item(offset) [_])
        / &("[" / ".") pos:position!() scope:list_item_scope(offset)
          ({? scope.continuation.retains_plus().then_some(()).ok_or("no nested list") })
          &(continuation_attribute_lines(offset)
            (eol() {? (state.list_boundary == Some(ListBoundary::Returned(pos + offset))
                || scope.continuation == Continuation::AfterChild && prefix == AttachmentStart::AllowChild)
                .then_some(()).ok_or("adjacent metadata") })? "+" eol()
            !detached_after_repeated_plus(offset)
            !(({? (scope.continuation == Continuation::Repeated).then_some(()).ok_or("active continuation") })
                list_continuation_line())
            !(eol() eol()+ !whitespace() !attached_list_marker())
            !(eol()* (at_ordinary_parent_item(offset) / at_callout_parent_item(offset))))

        rule continuation_comments()
        = eol()* (
            comment_line()+
            / delimiter:comment_delimiter() eol()
              until_block_close(delimiter) eol()? block_close_delim(delimiter) eol()?
        )

        // Metadata on both sides of the continuation belongs to one block.
        // Resolve styles and references once, with the block form in view.
        rule continuation_metadata(offset: usize, parent_section_level: Option<SectionLevel>, leading: bool) -> Result<BlockParsingMetadata<'input>, Error>
        = ({? leading.then_some(()).ok_or("attributes before plus") })
          metadata:metadata_across_plus(offset, parent_section_level, false) { metadata }
        / block_metadata(offset, parent_section_level)

        rule metadata_across_plus(offset: usize, parent_section_level: Option<SectionLevel>, returned: bool) -> Result<BlockParsingMetadata<'input>, Error>
        = start:position!()
          before:block_metadata_lines(offset)
          (pos:position!() "+" eol() &list_continuation_line() scope:list_item_scope(offset) {?
              (before.last().is_some_and(|(_, end)| *end < pos)
                && scope.open.nested(CalloutListScope::at(state, offset).is_some()))
                  .then_some(()).ok_or("no detached child continuation")
          })?
          active_continuation() repeated_continuations() gap:position!()
          attribute_continuation_gap(offset) after:block_metadata_lines(offset)
          repeated:(pos:position!() eol()* "+" eol() !list_continuation_line()
              ({? (!returned && pos > gap).then_some(()).ok_or("consecutive or returned plus") })
              attribute_continuation_gap(offset) more:block_metadata_lines(offset) { more })*
          // A run before paragraph text leaves its last plus in that paragraph.
          (&(list_continuation_line()+ !list_continuation_metadata() !eol() !list_block_delimiter() [_])
            repeated_continuations())?
          lines:({ let mut lines = before; lines.extend(after); lines.extend(repeated.into_iter().flatten()); lines })
          quote:(&(quote_delimiter() (eol() / ![_])))?
          result:resolve_block_metadata(offset, parent_section_level, true, start, lines) {
              let mut metadata = result?;
              if quote.is_some() && metadata.metadata.style.as_deref() == Some("comment") {
                  metadata.metadata.style = None;
              }
              Ok(metadata)
          }

        rule recognized_continuation_block(offset: usize, parent_section_level: Option<SectionLevel>, parent_marker: Option<ListMarker<'input>>, mode: ConstructionMode, prefix: AttachmentStart) -> Result<BlockStepKind<'input>, Error>
        = !trailing_block_metadata_match() start:position!()
        leading_attributes:(&continued_metadata(offset) { true } / { false })
        block_metadata:(bm:continuation_metadata(offset, parent_section_level, leading_attributes) {?
            bm.map_err(|_| {
                tracing::error!("error parsing block metadata in block_in_continuation");
                "block metadata parse error"
            })
        })
        indented:#{|input, body| peg::RuleResult::Matched(body,
            ListBoundary::indented(state.list_boundary, start + offset, &input[start..body], &input[body..], prefix == AttachmentStart::AfterComment)
        )}
        // A child can attach styled text, but a fence returns to the item
        // that started the indented continuation.
        indented_child:({ state.list_boundary == Some(ListBoundary::IndentedChild(start + offset))
            && state.list_item_scope.is_some_and(|scope| scope.indented.is_some()) })
        body:position!()
        boundary:({ ParagraphEnd::for_attachment(state.options.compatibility_mode,
            matches!(prefix, AttachmentStart::AllowChild | AttachmentStart::Returned) || body > start && (prefix == AttachmentStart::Adjacent
                || state.list_boundary == Some(ListBoundary::Indented(start + offset))), parent_marker,
            block_metadata.metadata.style.as_deref(), indented) })
        block:(
            // A `//` line comment or `////` block comment in a continuation
            // produces a comment node (which renders to nothing), matching
            // asciidoctor. Absorb optional leading blank lines: a trailing `+`
            // leaves a blank-line newline before the comment, while an immediate
            // comment sits directly at the delimiter. Without this, the `+` would
            // backtrack and leak a stray `+` paragraph. Must precede `paragraph`,
            // which would otherwise gobble the `//` line.
            comment:(eol()* comment_start:position!() c:(
                comment_line_block_keep_eol(offset)
                / comment_block(comment_start, offset, &block_metadata)
            ) { c }) { comment.map(BlockStepKind::Block) }
            / ordered_construction(mode) params:generic_delimited_params(start, offset) { Ok(BlockStepKind::Delimited(DelimitedConstruction { metadata: BlockParsingMetadata::default(), params })) }
            / ordered_construction(mode) params:table_params(start, offset) { Ok(BlockStepKind::Table(TableConstruction { metadata: BlockParsingMetadata::default(), params })) }
            / recursive_construction(mode) delimited_block:delimited_block(start, offset, &block_metadata) { delimited_block.map(BlockStepKind::Block) }
            / ( !structural_block_boundaries(&block_metadata)
                / ({? ((leading_attributes || state.list_boundary == Some(ListBoundary::FirstLine(start + offset)))
                    && paragraph_style(state.options.compatibility_mode, block_metadata.metadata.style.as_deref()))
                    .then_some(()).ok_or("styled list paragraph") })
                  !attached_list_marker() !at_callout_list_item()
                  ( !media_block_ahead_true() / {? (state.list_boundary == Some(ListBoundary::FirstLine(start + offset))).then_some(()).ok_or("later media block") } )
              )
              paragraph:paragraph_body(start, offset, &block_metadata, boundary, None, None, !indented || indented_child)
              { paragraph.map(BlockStepKind::Block) }
            / recovered:excessive_list_item(start, offset, &block_metadata) { recovered.map(BlockStepKind::Block) }
            / extension:extension_macro(start, offset, &block_metadata) { extension.map(BlockStepKind::Block) }
            / image:image(start, offset, &block_metadata) { image.map(BlockStepKind::Block) }
            / audio:audio(start, offset, &block_metadata) { audio.map(BlockStepKind::Block) }
            / video:video(start, offset, &block_metadata) { video.map(BlockStepKind::Block) }
            / toc:toc(start, offset, &block_metadata) { toc.map(BlockStepKind::Block) }
            / !(list_continuation_allowed(body > start) at_list_item_start())
              thematic_break:thematic_break(start, offset, &block_metadata) { thematic_break.map(BlockStepKind::Block) }
            / page_break:page_break(start, offset, &block_metadata) { page_break.map(BlockStepKind::Block) }
            // Lists in continuation context cannot consume further continuations
            / ( ({? indented.then_some(()).ok_or("unindented list") })
                &(at_list_item_start() / at_callout_list_item() / check_line_is_description_list(offset)) body:position!() {
                        state.list_boundary = Some(if state.list_boundary == Some(ListBoundary::IndentedChild(start + offset)) {
                            ListBoundary::IndentedChild(body + offset)
                        } else {
                            ListBoundary::Indented(body + offset)
                        });
                })? child:(
                  ordered_construction(mode) body_offset:position!() kind:committed_list_kind(offset, &block_metadata, false) { Ok(BlockStepKind::List(ListEntry { start, body_offset, metadata: None, kind })) }
                  / recursive_construction(mode) list:list_with_continuation(start, offset, &block_metadata, false, None) { list.map(BlockStepKind::Block) }
              ) { child }
            / ordered_construction(mode) params:attached_quote_params(start, offset, &block_metadata, boundary) { Ok(BlockStepKind::Quote(QuoteConstruction { metadata: BlockParsingMetadata::default(), params })) }
            / recursive_construction(mode) params:attached_quote_params(start, offset, &block_metadata, boundary) { build_quote(state, &block_metadata, &params).map(BlockStepKind::Block) }
            / !(eol()+ attached_list_marker())
              paragraph:paragraph_with_list_boundary(start, offset, &block_metadata, boundary, None) { paragraph.map(BlockStepKind::Block) }
        ) {
            if let Ok(ref content) = block
                && let Some(boundary) = ListBoundary::after_attachment(content, indented,
                    style_overrides_block_form(state.options.compatibility_mode, block_metadata.metadata.style.as_deref()),
                    span_end + offset + 1) {
                state.list_boundary = Some(if prefix == AttachmentStart::Returned {
                    ListBoundary::Returned(span_end + offset + 1)
                } else if indented_child {
                    ListBoundary::IndentedChild(span_end + offset + 1)
                } else {
                    boundary
                });
            }
            block.map(|content| commit_content(state, block_metadata, content))
        }

        rule delimited_block(
            start: usize,
            offset: usize,
            block_metadata: &BlockParsingMetadata<'input>,
        ) -> Result<Block<'input>, Error>
        = generic_delimited_block(start, offset, block_metadata)
        / table_block(start, offset, block_metadata, None)

        // Every non-table delimited block shares one open/content/optional-close
        // skeleton. `block_open` recognizes which kind a delimiter introduces and
        // `build_delimited_block` constructs the right block — the same split tables
        // use (`*_table_block` rules + `parse_table_block_impl`). The optional close
        // and the `(eol() / ![_])` after the open delimiter let an opener that runs
        // to end of input still produce a block, closed at EOF (asciidoctor's
        // recovery; `build_delimited_block` emits the unterminated warning).
        rule generic_delimited_block(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
            = params:generic_delimited_params(start, offset)
        {
            build_delimited_block(state, block_metadata.clone(), &params)
        }

        rule generic_delimited_params(start: usize, offset: usize) -> DelimitedParams<'input>
            = open_start:position!() open:block_open() (eol() / ![_])
              content_start:position!()
              source_text:$(until_block_close(open.1) (eol() &block_close_delim(open.1))?) body_end:position!()
              close:(close_start:position!() close_delim:block_close_delim(open.1) { (close_start, close_delim) })?
        {
            let content = if close.is_some() {
                source_text.strip_suffix('\n').unwrap_or(source_text)
            } else {
                source_text
            };
            let content_end = body_end - (source_text.len() - content.len());
            DelimitedParams {
                kind: open.0, open_delim: open.1, content, source_text,
                open_start, start, content_start, content_end, end: span_end, offset, close,
            }
        }

        // Recognize a non-table delimited-block opening delimiter, returning its
        // kind, the literal delimiter, and (for a Markdown ``` fence) an optional
        // language. Listing (`-`×4+) is tried before open (`--`) so `----` is a
        // listing, not a too-short open block.
        rule block_open() -> (DelimitedKind, &'input str, Option<&'input str>)
            = d:comment_delimiter()  { (DelimitedKind::Comment, d, None) }
            / d:example_delimiter()  { (DelimitedKind::Example, d, None) }
            / d:listing_delimiter()  { (DelimitedKind::Listing, d, None) }
            / d:literal_delimiter()  { (DelimitedKind::Literal, d, None) }
            / d:open_delimiter()     { (DelimitedKind::Open, d, None) }
            / d:sidebar_delimiter()  { (DelimitedKind::Sidebar, d, None) }
            / d:pass_delimiter()     { (DelimitedKind::Passthrough, d, None) }
            / d:quote_delimiter()    { (DelimitedKind::Quote, d, None) }
            / d:markdown_code_delimiter() lang:markdown_language()? { (DelimitedKind::Listing, d, lang) }

        rule until_block_close(expected: &str) -> &'input str
            = #{|input, start| {
                let content = block_content(&input[start..], expected);
                peg::RuleResult::Matched(start + content.len(), content)
            }}

        // Match a complete delimiter line equal to `expected`.
        // Separate alternatives prevent mixed delimiter characters from matching.
        rule block_close_delim(expected: &str) -> &'input str
            = delim:$("="+ / "/"+ / "-"+ / "."+ / "*"+ / "_"+ / "+"+ / "~"+ / "`"+)
              &(eol() / ![_])
              {? if delim == expected { Ok(delim) } else { Err("delimiter mismatch") } }

        // A `////` comment block specifically. The generic `delimited_block` covers
        // this in normal flow, but a list/description-list continuation needs to
        // match *only* a comment block (to absorb it after a `+`), so this gated
        // entry point reuses the shared skeleton and builder.
        rule comment_block(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
            = params:comment_block_params(start, offset) { build_delimited_block(state, block_metadata.clone(), &params) }

        rule comment_block_params(start: usize, offset: usize) -> DelimitedParams<'input>
            = open_start:position!() open_delim:comment_delimiter() (eol() / ![_])
              content_start:position!()
              source_text:$(until_block_close(open_delim) (eol() &block_close_delim(open_delim))?) body_end:position!()
              close:(close_start:position!() close_delim:block_close_delim(open_delim) { (close_start, close_delim) })?
        {
            let content = if close.is_some() {
                source_text.strip_suffix('\n').unwrap_or(source_text)
            } else {
                source_text
            };
            let content_end = body_end - (source_text.len() - content.len());
            DelimitedParams {
                kind: DelimitedKind::Comment, open_delim, content, source_text,
                open_start, start, content_start, content_end, end: span_end, offset, close,
            }
        }

        // Delimiter recognition rules
        rule comment_delimiter() -> &'input str = delim:$("/"*<4,>) { delim }
        rule example_delimiter() -> &'input str = delim:$("="*<4,>) { delim }
        rule listing_delimiter() -> &'input str = delim:$("-"*<4,>) { delim }
        rule literal_delimiter() -> &'input str = delim:$("."*<4,>) { delim }
        rule open_delimiter() -> &'input str = delim:$("-"*<2,2> / "~"*<4,>) { delim }
        rule sidebar_delimiter() -> &'input str = delim:$("*"*<4,>) { delim }
        rule table_delimiter() -> &'input str = delim:$((['|' | ',' | ':' | '!'] "="*<3,>)) { delim }

        rule pass_delimiter() -> &'input str = delim:$("+"*<4,>) { delim }
        rule markdown_code_delimiter() -> &'input str = delim:$("`"*<3,>) { delim }
        rule quote_delimiter() -> &'input str = delim:$("_"*<4,>) { delim }

        // A table closes only on an exact delimiter on its own line.
        // Different lengths and delimiter-looking cell text remain in its body.
        rule matching_table_delimiter(open_delim: &str) -> &'input str
        = delim:table_delimiter() &(eol() / ![_]) {?
            (delim == open_delim).then_some(delim).ok_or("matching table delimiter")
        }

        rule until_table_delimiter(open_delim: &str) -> &'input str
        = &matching_table_delimiter(open_delim) { "" }
        / content:$((!(eol() matching_table_delimiter(open_delim)) [_])*) { content }

        rule markdown_language() -> &'input str
        = lang:$((['a'..='z'] / ['A'..='Z'] / ['0'..='9'] / "_" / "+" / "-")+) { lang }

        rule table_block(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = params:table_params(start, offset) { parse_table_block_impl(&params, state, block_metadata, direct) }

        // A matching delimiter closes even an empty table. Without one the
        // body runs to EOF, including when the opener itself is the last line.
        rule table_params(start: usize, offset: usize) -> TableParseParams<'input>
        = table_start:position!() open_delim:table_delimiter() (eol() / ![_])
          content_start:position!() content:until_table_delimiter(open_delim)
          closing:(eol()? close_start:position!() close_delim:matching_table_delimiter(open_delim) {
              TableClosing::Terminated { close_delim, close_start }
          })?
        {
            TableParseParams {
                start, offset, table_start, content_start, end: span_end, open_delim, content,
                default_separator: &open_delim[..1], closing: closing.unwrap_or(TableClosing::Unterminated),
            }
        }

        rule toc(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = &toc_block_ahead() "toc::" attributes:macro_attributes() end:position!()
          block_macro_end()
        {
            let metadata_from_attributes = attributes.metadata;
            let mut metadata = block_metadata.metadata.clone();
            merge_macro_metadata(&mut metadata, &metadata_from_attributes, state.options.compatibility_mode);
            metadata.move_positional_attributes_to_attributes();
            tracing::debug!("Found Table of Contents block");
            Ok(Block::TableOfContents(TableOfContents {
                metadata,
                location: state.create_location(start+offset, end+offset),
            }))
        }

        rule structural_block_boundaries(block_metadata: &BlockParsingMetadata<'input>)
        = {?
            if style_overrides_block_form(state.options.compatibility_mode, block_metadata.metadata.style.as_deref()) {
                Err("verbatim paragraph style")
            } else {
                Ok(())
            }
        }

        // Select the media title before parsing macros in a preceding dot-title.
        rule media_block_ahead() -> bool
        = &media_block_ahead_true() { true }
        / { false }

        rule source_match()
        = ("https" / "http" / "ftp" / "irc") "://" url_path_match()
        / "mailto:" email_address()
        / path_match()

        // Disabled extensions must not update PEG's expected-token diagnostics.
        rule extensions_enabled()
        = #{|_, position| if state.options.extensions.is_some() {
            peg::RuleResult::Matched(position, ())
        } else {
            peg::RuleResult::Failed
        }}

        rule registered_macro_name() -> &'input str
        = extensions_enabled() name:$(['a'..='z' | 'A'..='Z']['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']*) "::" {?
            let context = match state.block_context {
                BlockContext::Document => crate::extensions::MacroContext::Document,
                BlockContext::Compound => crate::extensions::MacroContext::Compound,
            };
            if state.options.extensions.as_ref().and_then(|registry| registry.find(name)).is_some_and(|(_, descriptor)| descriptor.contexts.contains(&context)) {
                Ok(name)
            } else { Err("registered block macro") }
        }

        // Like asciidoctor, a target has no whitespace and the line ends at
        // the closing bracket; anything else stays ordinary content.
        rule extension_macro_source() -> (&'input str, &'input str, &'input str, usize)
        = name:registered_macro_name() target:$([^'[' | ' ' | '\t' | '\n' | '\r']*)
          "[" arguments:attribute_list_content(BlockAttributeMode::Macro) end:position!() block_macro_end()
        { (name, target, arguments, end) }

        rule extension_macro(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = source:extension_macro_source() {
            let (name, target, arguments, end) = source;
            crate::extensions::recognize(state, name, target, arguments, block_metadata.metadata.clone(), block_metadata.title.clone(), state.create_block_location(start, end, offset))
        }

        rule image_source(offset: usize) -> (Source<'input>, bool)
        = start:position!() target:#{image_data_uri} {?
            expand_media_target(state, target, start + offset).map_err(|_| "failed to parse image data URI")
        }
        / source(offset)

        rule image(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = structural_block_boundaries(block_metadata)
          &media_block_ahead_true() "image::" media:image_source(offset) attributes:cached_macro_attributes(block_metadata) end:position!()
          block_macro_end()
        {
            let metadata_from_attributes = attributes.metadata;
            let title = block_metadata.title.clone();
            let mut metadata = block_metadata.metadata.clone();
            let (source, drop_line) = media;
            if drop_line {
                metadata.drop_line = true;
            }
            route_media_attributes(&mut metadata, &metadata_from_attributes, state.options.compatibility_mode, false);
            let alt = block_metadata.image_alt.clone();
            metadata.alt_source = None;
            metadata.attributes.remove("alt");
            metadata.move_positional_attributes_to_attributes();
            Ok(Block::Image(Box::new(Image {
                title,
                alt,
                source,
                metadata,
                location: state.create_block_location(start, end, offset),

            })))
        }

        rule audio(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = &media_block_ahead_true() "audio::" media:source(offset) attributes:cached_macro_attributes(block_metadata) end:position!()
          block_macro_end()
        {
            let metadata_from_attributes = attributes.metadata;
            let title = block_metadata.title.clone();
            let mut metadata = block_metadata.metadata.clone();
            let (source, drop_line) = media;
            if drop_line {
                metadata.drop_line = true;
            }
            merge_macro_metadata(&mut metadata, &metadata_from_attributes, state.options.compatibility_mode);
            metadata.first_source = None;
            metadata.move_positional_attributes_to_attributes();
            Ok(Block::Audio(Box::new(Audio {
                title,
                source,
                metadata,
                location: state.create_block_location(start, end, offset),
            })))
        }

        // Preserve commas until the converter interprets a provider's playlist syntax.
        rule video(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = &media_block_ahead_true() "video::" target_start:position!() target:$([^'[' | '\n' | '\r']+) attributes:cached_macro_attributes(block_metadata) end:position!()
          block_macro_end()
        {
            let media = expand_media_target(state, target, target_start + offset)?;
            let metadata_from_attributes = attributes.metadata;
            let title = block_metadata.title.clone();
            let mut metadata = block_metadata.metadata.clone();
            let (source, drop_line) = media;
            if drop_line {
                metadata.drop_line = true;
            }
            route_media_attributes(&mut metadata, &metadata_from_attributes, state.options.compatibility_mode, true);
            metadata.move_positional_attributes_to_attributes();
            Ok(Block::Video(Box::new(Video {
                title,
                source,
                metadata,
                location: state.create_block_location(start, end, offset),
            })))
        }

        rule thematic_break_marker()
        = ("'''"
               // Below are the markdown-style thematic breaks
               / "---"
               / "- - -"
               / "***"
               / "* * *"
            ) &(whitespace()* (eol() / ![_]))

        rule thematic_break(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
            = thematic_break_marker()
        {
            tracing::debug!("Found thematic break block");
            Ok(Block::ThematicBreak(ThematicBreak {
                anchors: thematic_break_anchors(&block_metadata.metadata),
                title: block_metadata.title.clone(),
                location: state.create_block_location(start, span_end, offset),
            }))
        }

        rule page_break_marker()
            = "<<<" "<"* &(whitespace()* (eol() / ![_]))

        rule page_break(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
            = page_break_marker()
        {
            tracing::debug!("Found page break block");
            let mut metadata = block_metadata.metadata.clone();
            metadata.move_positional_attributes_to_attributes();

            Ok(Block::PageBreak(PageBreak {
                title: block_metadata.title.clone(),
                metadata,
                location: state.create_block_location(start, span_end, offset),
            }))
        }

        rule list(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = list_with_continuation(start, offset, block_metadata, true, direct)

        // Reject disabled alternatives before they can register inline macros;
        // PEG backtracking does not undo those registrations.
        rule list_continuation_allowed(allow: bool)
        = {? allow.then_some(()).ok_or("continuation belongs to parent") }

        // Parameterized list rule - allow_continuation controls whether list items can consume
        // explicit continuations. Set to false when parsing lists inside continuation blocks
        // to prevent nested lists from consuming parent-level continuations.
        //
        // A list attached to an item with `+` ends at an item of an enclosing
        // list of the other type, as a nested list does.
        rule list_with_continuation(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, allow_continuation: bool, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = excessive_list_item(start, offset, block_metadata)
        / callout_list(start, offset, block_metadata)
        / scope:list_item_scope(offset) list:(
            list:unordered_list(start, offset, block_metadata, scope.ordered, allow_continuation, false, direct) { list }
            / list:ordered_list(start, offset, block_metadata, scope.unordered, allow_continuation, false, direct) { list }
          ) { list }
        / description_list(start, offset, block_metadata)


        rule unordered_kind(kind: ListKind<'input>) -> OrdinaryListKind<'input>
        = {? if let ListKind::Unordered(kind) = kind { Ok(kind) } else { Err("not unordered") } }

        rule ordered_kind(kind: ListKind<'input>) -> OrdinaryListKind<'input>
        = {? if let ListKind::Ordered(kind) = kind { Ok(kind) } else { Err("not ordered") } }

        rule callout_kind(kind: ListKind<'input>)
        = {? matches!(kind, ListKind::Callout).then_some(()).ok_or("not callout") }

        rule description_kind(kind: ListKind<'input>)
        = {? matches!(kind, ListKind::Description).then_some(()).ok_or("not description") }

        rule nested_same(kind: OrdinaryListKind<'input>) -> &'input str
        = {? kind.parent_same.ok_or("no same-type parent") }

        rule native_list_entry(offset: usize, entry: &ListEntry<'input>, parent_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = depth:enter_block(offset) list:native_list_body(offset, entry, parent_metadata)
          { drop(depth); list }

        rule native_list_body(offset: usize, entry: &ListEntry<'input>, parent_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = kind:unordered_kind(entry.kind) parent:nested_same(kind)
          list:unordered_list_nested(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata), parent, kind.parent_other, kind.has_own_metadata) { list }
        / kind:unordered_kind(entry.kind) parent_is_none(kind.parent_same)
          list:unordered_list(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata), kind.parent_other, kind.allow_continuation, !kind.has_own_metadata, None) { list }
        / kind:ordered_kind(entry.kind) parent:nested_same(kind)
          list:ordered_list_nested(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata), parent, kind.parent_other, kind.has_own_metadata) { list }
        / kind:ordered_kind(entry.kind) parent_is_none(kind.parent_same)
          list:ordered_list(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata), kind.parent_other, kind.allow_continuation, !kind.has_own_metadata, None) { list }
        / callout_kind(entry.kind) list:callout_list(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata)) { list }
        / description_kind(entry.kind) list:description_list(entry.start, offset, entry.metadata.as_deref().unwrap_or(parent_metadata)) { list }

        rule description_list_ahead(offset: usize)
        = !at_list_item_start() !at_callout_list_item() !at_description_parent_item(offset)
          check_line_is_description_list(offset)

        rule nested_kind_allowed(kind: ListKind<'input>, metadata: &BlockParsingMetadata<'input>)
        = callout_kind(kind) structural_block_boundaries(metadata)
        / !callout_kind(kind)

        rule unordered_child_kind(offset: usize, current_marker: &'input str, parent_ordered_marker: Option<&'input str>, own: bool) -> ListKind<'input>
        = !at_open_ordered_marker(offset)
          &(whitespace()* ordered_list_marker() whitespace())
        { ListKind::Ordered(OrdinaryListKind { parent_other: Some(current_marker), parent_same: None, allow_continuation: false, has_own_metadata: own }) }
        / &at_nested_unordered_marker(offset, current_marker)
        { ListKind::Unordered(OrdinaryListKind { parent_other: parent_ordered_marker, parent_same: Some(current_marker), allow_continuation: false, has_own_metadata: own }) }
        / nested_callout_start(offset) { ListKind::Callout }
        / &description_list_ahead(offset) { ListKind::Description }

        rule unordered_child_entry_with_metadata(offset: usize, metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_ordered_marker: Option<&'input str>) -> ListEntry<'input>
        = &(child_attributes(offset) nested_child_marker(offset, ListMarker::Unordered(current_marker)))
          start:position!() own:parsed_nested_list_metadata(offset, metadata.parent_section_level)
          kind:unordered_child_kind(offset, current_marker, parent_ordered_marker, true) nested_kind_allowed(kind, &own)
        { ListEntry { start, body_offset: span_end, metadata: Some(Box::new(own)), kind } }

        rule unordered_child_entry(offset: usize, metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_ordered_marker: Option<&'input str>) -> ListEntry<'input>
        = !detached_block_start(offset) start:position!() kind:unordered_child_kind(offset, current_marker, parent_ordered_marker, false)
          content_metadata:(
              callout_kind(kind) child:nested_list_content_metadata(metadata) { Some(Box::new(child)) }
              / description_kind(kind) child:nested_list_content_metadata(metadata) { Some(Box::new(child)) }
              / { None }
          )
        { ListEntry { start, body_offset: start, metadata: content_metadata, kind } }

        rule ordered_child_kind(offset: usize, current_marker: &'input str, parent_unordered_marker: Option<&'input str>, own: bool) -> ListKind<'input>
        = !at_open_unordered_marker(offset)
          &(whitespace()* unordered_list_marker() whitespace())
        { ListKind::Unordered(OrdinaryListKind { parent_other: Some(current_marker), parent_same: None, allow_continuation: false, has_own_metadata: own }) }
        / &at_nested_ordered_marker(offset, current_marker)
        { ListKind::Ordered(OrdinaryListKind { parent_other: parent_unordered_marker, parent_same: Some(current_marker), allow_continuation: false, has_own_metadata: own }) }
        / nested_callout_start(offset) { ListKind::Callout }
        / &description_list_ahead(offset) { ListKind::Description }

        rule ordered_child_entry_with_metadata(offset: usize, metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_unordered_marker: Option<&'input str>) -> ListEntry<'input>
        = &(child_attributes(offset) nested_child_marker(offset, ListMarker::Ordered(current_marker)))
          start:position!() own:parsed_nested_list_metadata(offset, metadata.parent_section_level)
          kind:ordered_child_kind(offset, current_marker, parent_unordered_marker, true) nested_kind_allowed(kind, &own)
        { ListEntry { start, body_offset: span_end, metadata: Some(Box::new(own)), kind } }

        rule ordered_child_entry(offset: usize, metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_unordered_marker: Option<&'input str>) -> ListEntry<'input>
        = !detached_block_start(offset) start:position!() kind:ordered_child_kind(offset, current_marker, parent_unordered_marker, false)
          content_metadata:(
              callout_kind(kind) child:nested_list_content_metadata(metadata) { Some(Box::new(child)) }
              / description_kind(kind) child:nested_list_content_metadata(metadata) { Some(Box::new(child)) }
              / { None }
          )
        { ListEntry { start, body_offset: start, metadata: content_metadata, kind } }


        rule committed_list_kind(offset: usize, metadata: &BlockParsingMetadata<'input>, allow: bool) -> ListKind<'input>
        = at_callout_list_item() structural_block_boundaries(metadata) callout_list_marker() { ListKind::Callout }
        / ordinary_list_kind(offset, allow)
        / description_list_ahead(offset) description_list_term_source() { ListKind::Description }

        #[no_eof]
        pub(in crate::grammar::document) rule first_callout_list_item(offset: usize, base: usize, metadata: &BlockParsingMetadata<'input>) -> (CalloutItemHead<'input>, CalloutContext<'input>, usize)
        = resume_at(offset) at_callout_list_item() structural_block_boundaries(metadata)
          scope:enter_callout_list(base) head:callout_list_head(base, metadata) end:position!()
        { (head, scope, end) }

        #[no_eof]
        pub(in crate::grammar::document) rule next_callout_list_item(offset: usize, base: usize, metadata: &BlockParsingMetadata<'input>) -> (Option<CalloutItemHead<'input>>, usize)
        = resume_at(offset) callout_trailing_attributes(base)?
          head:(callout_item_gap(base) head:callout_list_head(base, metadata) { head })? end:position!()
        { (head, end) }

        #[no_eof]
        pub(in crate::grammar::document) rule first_description_list_item(offset: usize, base: usize, metadata: &BlockParsingMetadata<'input>) -> (DescriptionItemHead<'input>, Option<DescriptionListScope<'input>>, usize)
        = resume_at(offset) description_list_ahead(base) parent:enter_description_list(base)
          head:(description_list_head(base, metadata) / expected!("description list term")) end:position!() { (head, parent, end) }

        #[no_eof]
        pub(in crate::grammar::document) rule next_description_list_item(offset: usize, base: usize, metadata: &BlockParsingMetadata<'input>, parent: Option<DescriptionListScope<'input>>) -> (Option<DescriptionItemHead<'input>>, usize)
        = resume_at(offset) description_item_end(base) head:(description_list_additional_prefix(base, parent) head:description_list_head(base, metadata) { head })? end:position!()
        { (head, end) }

        rule continuing_description(actual: bool)
        = {? actual.then_some(()).ok_or("no active description continuation group") }

        #[no_eof]
        pub(in crate::grammar::document) rule description_list_next(offset: usize, base: usize, metadata: &BlockParsingMetadata<'input>, delimiter: &'input str, continuing: bool) -> DescriptionStep<'input>
        = resume_at(offset) value:(
            eol() block:continued_definition(base) end:position!()
            { DescriptionStep { child: Some(block.map(BlockStepKind::Block)), end, continuing: true, warn_on_error: false } }
            / prefix:(continuing_description(continuing) prefix:description_continuation_prefix(base) { prefix }
                / eol() prefix:description_continuation_prefix(base) { prefix }
                / eol() definition_attachment_metadata(base) { AttachmentStart::Adjacent })
              block:recognized_block_in_continuation(base, metadata.parent_section_level, Some(ListMarker::Description(delimiter)), ConstructionMode::Ordered, prefix)
              end:position!() { DescriptionStep { child: Some(block), end, continuing: true, warn_on_error: false } }
            / eol() entry:description_auto_entry(base, metadata) end:position!()
              { DescriptionStep { child: Some(Ok(BlockStepKind::List(entry))), end, continuing: false, warn_on_error: true } }
            / { DescriptionStep { child: None, end: offset, continuing: false, warn_on_error: false } }
        ) { value }

        rule ordinary_list_kind(offset: usize, allow: bool) -> ListKind<'input>
        = scope:list_item_scope(offset) kind:(
            whitespace()* unordered_list_marker() &whitespace()
            { ListKind::Unordered(OrdinaryListKind { parent_other: scope.ordered, parent_same: None, allow_continuation: allow, has_own_metadata: true }) }
            / whitespace()* ordered_list_marker() &whitespace()
            { ListKind::Ordered(OrdinaryListKind { parent_other: scope.unordered, parent_same: None, allow_continuation: allow, has_own_metadata: true }) }
          ) { kind }

        rule list_phase(actual: ListPhase, expected: ListPhase)
        = {? (actual == expected).then_some(()).ok_or("different list phase") }

        #[no_eof]
        pub(in crate::grammar::document) rule first_ordinary_list_item(offset: usize, base: usize, kind: ListKind<'input>, metadata: &BlockParsingMetadata<'input>) -> (ListItemHead<'input>, Option<ListItemScope<'input>>, usize)
        = resume_at(offset) result:(
            kind:unordered_kind(kind) prefix:unordered_list_prefix(base) empty_start:position!()
            head:unordered_list_head(base, metadata, prefix.0, prefix.1, empty_start)
            end:position!() { (head, prefix.2, end) }
            / kind:ordered_kind(kind) prefix:ordered_list_prefix(base) empty_start:position!()
            head:ordered_list_head(base, metadata, prefix.0, prefix.1, empty_start)
            end:position!() { (head, prefix.2, end) }
        ) { result }

        #[no_eof]
        pub(in crate::grammar::document) rule list_next(offset: usize, base: usize, kind: ListKind<'input>, base_marker: &'input str, marker: &'input str, metadata: &BlockParsingMetadata<'input>, phase: ListPhase) -> ListStep<'input>
        = resume_at(offset) value:(
            list_phase(phase, ListPhase::AfterPrincipal)
            entry:(
                kind:unordered_kind(kind) entry:unordered_child_after_principal(base, metadata, marker, kind.parent_other) { entry }
                / kind:ordered_kind(kind) entry:ordered_child_after_principal(base, metadata, marker, kind.parent_other) { entry }
                / callout_kind(kind) entry:callout_child_after_principal(base, metadata) { entry }
            ) end:position!() { ListStep { kind: ListStepKind::List(entry), end } }
            / (list_phase(phase, ListPhase::Attachments) / list_phase(phase, ListPhase::AfterChild)) !at_list_separator(base)
              value:(
                  parent:(kind:unordered_kind(kind) { (Some(ListMarker::Unordered(marker)), kind.allow_continuation) }
                      / kind:ordered_kind(kind) { (Some(ListMarker::Ordered(marker)), kind.allow_continuation) }
                      / callout_kind(kind) nested:callout_has_parent(base)? { (Some(ListMarker::Callout), nested.is_none()) })
                  prefix:(list_continuation_immediate_prefix(base)
                    / list_continuation_allowed(parent.1) prefix:list_continuation_ancestor_prefix(base, phase == ListPhase::AfterChild) { prefix })
                  block:recognized_block_in_continuation(base, metadata.parent_section_level, parent.0, ConstructionMode::Ordered, prefix)
                  end:position!() { ListStep { kind: ListStepKind::block(block), end } }
                  / !separate_list_metadata() entry:(
                      kind:unordered_kind(kind) entry:unordered_child_after_principal(base, metadata, marker, kind.parent_other) { entry }
                      / kind:ordered_kind(kind) entry:ordered_child_after_principal(base, metadata, marker, kind.parent_other) { entry }
                      / callout_kind(kind) entry:callout_child_after_principal(base, metadata) { entry }
                  ) end:position!() { ListStep { kind: ListStepKind::List(entry), end } }
              ) { value }
            / list_phase(phase, ListPhase::Sibling) head:(
                kind:unordered_kind(kind)
                (parent:nested_same(kind) unordered_list_nested_rest_prefix(base, parent, base_marker)
                    / parent_is_none(kind.parent_same) unordered_list_rest_prefix(base, kind.parent_other, base_marker))
                item_start:position!() whitespace()* marker:unordered_list_marker()
                head:unordered_list_head(base, metadata, marker, item_start, item_start) { head }
                / kind:ordered_kind(kind)
                (parent:nested_same(kind) ordered_list_nested_rest_prefix(base, parent, base_marker)
                    / parent_is_none(kind.parent_same) ordered_list_rest_prefix(base, kind.parent_other, base_marker))
                item_start:position!() whitespace()* marker:ordered_list_marker()
                head:ordered_list_head(base, metadata, marker, item_start, item_start) { head }
            ) end:position!() { ListStep { kind: ListStepKind::Continue(Some(head)), end } }
            / list_phase(phase, ListPhase::Sibling) !callout_kind(kind)
              list_end_attributes(base) end:position!()
              { ListStep { kind: ListStepKind::Continue(None), end } }
            / { ListStep { kind: ListStepKind::Continue(None), end: offset } }
        ) { value }

        #[no_eof]
        pub(in crate::grammar::document) rule list_item_end(offset: usize, base: usize, allow: bool) -> usize
        = resume_at(offset)
          (list_continuation_allowed(allow) list_dangling_continuation(base) / dangling_item_attributes(base))?
          parent_item_continuation(base)? end:position!() { end }

        rule raw_unordered_list_marker() -> &'input str = $("*"+ / "-")

        rule raw_ordered_list_marker() -> &'input str = $(digits()? "."+)

        rule unordered_list_marker() -> &'input str
        = marker:raw_unordered_list_marker() {?
            ListLevel::try_from(ListItem::parse_depth_from_marker(marker).unwrap_or(1))
                .map(|_| marker).map_err(|_| "supported list depth")
        }

        rule ordered_list_marker() -> &'input str
        = marker:raw_ordered_list_marker() {?
            ListLevel::try_from(ListItem::parse_depth_from_marker(marker).unwrap_or(1))
                .map(|_| marker).map_err(|_| "supported list depth")
        }

        rule excessive_list_marker()
        = whitespace()* marker:(raw_unordered_list_marker() / raw_ordered_list_marker()) &whitespace() {?
            (ListItem::parse_depth_from_marker(marker).unwrap_or(1) > usize::from(ListLevel::MAX))
                .then_some(()).ok_or("excessive list depth")
        }

        rule excessive_list_item(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = &excessive_list_marker() content:$([^'\n']+) {
            let location = state.create_block_location(span_start, span_end, offset);
            state.add_warning(Warning::new(
                WarningKind::ContentRecovery {
                    message: "list marker depth exceeds 255; preserving item as literal text".into(),
                },
                Some(state.create_error_source_location(location.clone())),
            ));
            Ok(Block::Paragraph(Paragraph {
                metadata: block_metadata.metadata.clone(),
                title: block_metadata.title.clone(),
                content: vec![InlineNode::Plain(Plain { content: content.into(), location, escaped: false })].into(),
                location: state.create_block_location(start, span_end, offset),
                source_text: Some(content),
            }))
        }

        rule description_list_marker() -> &'input str = $("::::" / ":::" / "::" / ";;")

        rule callout_list_marker() -> &'input str = $("<" (digits() / ".") ">")

        // A child can end a continuation before its parent checks for
        // another nested list. Leave the next block and its attributes intact.
        rule detached_block_start(offset: usize) -> ()
        = start:position!() {?
            (!state.detached_list_metadata.range.is_empty()
                && state.detached_list_metadata.range.end == start + offset)
                .then_some(()).ok_or("inside list")
        }

        rule nested_callout_start(offset: usize)
        = at_callout_list_item() !at_callout_parent_item(offset) !detached_block_start(offset)

        // This restricted form excludes titles and document attributes, which
        // asciidoctor does not assign to an automatically nested list.
        rule nested_list_metadata(offset: usize, parent_section_level: Option<SectionLevel>) -> Result<BlockParsingMetadata<'input>, Error>
        = &"[" !detached_block_start(offset)
          meta_start:position!() lines:(line:(
              anchor:anchor(offset) { AttributeOrAnchorLine::Anchor(anchor) }
              / attr:attributes_line_at(offset) { AttributeOrAnchorLine::Attributes(Box::new(attr)) }
          ) end:position!() comment_line()* eol()* { (line, end) })+
        {
            let mut attributes = ParsedAttributeList::default();
            let meta_end = lines.last().map_or(meta_start, |(_, end)| *end);
            for (line, _) in lines {
                match line {
                    AttributeOrAnchorLine::Anchor(anchor) => push_metadata_anchor(state, &mut attributes.metadata, anchor)?,
                    AttributeOrAnchorLine::Attributes(parsed) => {
                        attributes.merge(*parsed, state.options.compatibility_mode);
                    }
                }
            }
            attributes.metadata.location = Some(state.create_block_location(meta_start, meta_end, offset));
            finish_block_parsing_metadata(
                state,
                attributes,
                TitleSlot::default(),
                parent_section_level,
            )
        }

        rule parsed_nested_list_metadata(offset: usize, parent_section_level: Option<SectionLevel>) -> BlockParsingMetadata<'input>
        = metadata:nested_list_metadata(offset, parent_section_level) {?
            metadata.map_err(|_| {
                tracing::error!("error parsing nested list metadata");
                "nested list metadata parse error"
            })
        }

        rule block_attribute_start()
        = !double_open_square_bracket()
        / &("[[" !"[") {?
            (state.options.compatibility_mode == crate::CompatibilityMode::Draft)
                .then_some(()).ok_or("draft anchor shorthand")
        }

        rule attributes_line_match()
        = !empty_list_separator() block_attribute_start()
          open_square_bracket() attribute_list_content(BlockAttributeMode::Block) (eol() / ![_])

        rule anchor_line_match()
        = double_open_square_bracket() [^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+
          (comma() block_anchor_reftext_match() / double_close_square_bracket()) (eol() / ![_])

        rule block_anchor_reftext_match()
        = text:$([^'\n' | '\r']+) {?
            text.strip_suffix("]]")
                .and_then(|source| resolve_block_anchor_reftext(source, &state.document_attributes, state.options.compatibility_mode))
                .map(|_| ())
                .ok_or("block anchor reference text")
        }

        rule attribute_or_anchor_line_match()
        = anchor_line_match() / attributes_line_match()

        // A blank before another metadata line starts a new block.
        rule separate_list_metadata()
        = eol() comment_line()* adjacent_list_attributes() eol()+ list_attribute_line()

        // A comment followed by a blank ends the group. Top-level items
        // still allow blank lines between uninterrupted child attributes.
        rule child_attributes(offset: usize)
        = &"[" !interrupted_definition_metadata(offset) (
            (attribute_or_anchor_line_match() comment_line()*)+ (eol()+ !at_callout_list_item())? !attribute_or_anchor_line_match()
            / !description_parent(offset) scope:list_item_scope(offset)
              ({? (!scope.open.nested(false)).then_some(()).ok_or("separate metadata") })
              (attribute_or_anchor_line_match() eol()*)+
          )

        rule nested_child_after_metadata(offset: usize, current: ListMarker<'_>)
        = child_attributes(offset) nested_child_marker(offset, current)

        rule nested_child_marker(offset: usize, current: ListMarker<'_>)
        = (
            candidate:ordinary_list_marker() scope:list_item_scope(offset) {?
                (!scope.open.contains(candidate) && !current.same_ordinary_list(candidate))
                    .then_some(()).ok_or("nested list item")
            }
            / !at_callout_parent_item(offset) at_callout_list_item()
            / !at_list_item_start() !at_callout_list_item() check_line_is_description_list(offset)
        )

        // Helper rule to check if we're at the start of a new list item (lookahead)
        rule at_list_item_start() = excessive_list_marker() / whitespace()* (unordered_list_marker() / ordered_list_marker()) whitespace()

        rule enter_ordinary_list(offset: usize, start: usize, marker: ListMarker<'input>) -> Option<ListItemScope<'input>>
        = { ListItemScope::enter(state, offset, start, marker) }

        rule list_item_scope(offset: usize) -> ListItemScope<'input>
        = { state.list_item_scope.filter(|scope| scope.offset == state.list_scope_offset(offset)).unwrap_or_default() }

        rule ordinary_list_marker() -> ListMarker<'input>
        = whitespace()* marker:unordered_list_marker() whitespace() { ListMarker::Unordered(marker) }
        / whitespace()* marker:ordered_list_marker() whitespace() { ListMarker::Ordered(marker) }

        // An item whose marker matches an ordinary list open at this offset.
        rule at_ordinary_parent_item(offset: usize)
        = candidate:ordinary_list_marker() scope:list_item_scope(offset) {?
            scope.open.contains(candidate).then_some(()).ok_or("not an ordinary parent item")
        }

        // An item of an open list of the other type, for a list nested across types.
        rule at_open_ordered_marker(offset: usize)
        = &(whitespace()* ordered_list_marker() whitespace()) at_ordinary_parent_item(offset)

        rule at_open_unordered_marker(offset: usize)
        = &(whitespace()* unordered_list_marker() whitespace()) at_ordinary_parent_item(offset)

        // As in Asciidoctor, an item continues the list whose marker it matches.
        // An item that matches an enclosing list ends the list marked
        // `base_marker`; any other marker starts a list nested in its item.
        rule at_enclosing_unordered_marker(offset: usize, base_marker: &str)
        = whitespace()* marker:unordered_list_marker() whitespace() scope:list_item_scope(offset) {?
            let candidate = ListMarker::Unordered(marker);
            (scope.open.contains(candidate) && !ListMarker::Unordered(base_marker).same_ordinary_list(candidate))
                .then_some(()).ok_or("not an enclosing list item")
        }

        rule at_enclosing_ordered_marker(offset: usize, base_marker: &str)
        = whitespace()* marker:ordered_list_marker() whitespace() scope:list_item_scope(offset) {?
            let candidate = ListMarker::Ordered(marker);
            (scope.open.contains(candidate) && !ListMarker::Ordered(base_marker).same_ordinary_list(candidate))
                .then_some(()).ok_or("not an enclosing list item")
        }

        rule at_nested_unordered_marker(offset: usize, base_marker: &str)
        = whitespace()* marker:unordered_list_marker() whitespace() scope:list_item_scope(offset) {?
            let candidate = ListMarker::Unordered(marker);
            (!scope.open.contains(candidate) && !ListMarker::Unordered(base_marker).same_ordinary_list(candidate))
                .then_some(()).ok_or("not a nested list item")
        }

        rule at_nested_ordered_marker(offset: usize, base_marker: &str)
        = whitespace()* marker:ordered_list_marker() whitespace() scope:list_item_scope(offset) {?
            let candidate = ListMarker::Ordered(marker);
            (!scope.open.contains(candidate) && !ListMarker::Ordered(base_marker).same_ordinary_list(candidate))
                .then_some(()).ok_or("not a nested list item")
        }

        // Helper rule to check if we're at an ordered list marker ahead (after newlines)
        rule at_ordered_marker_ahead() = eol()+ whitespace()* ordered_list_marker()

        // Helper rule to check if we're at an unordered list marker ahead (after newlines)
        rule at_unordered_marker_ahead() = eol()+ whitespace()* unordered_list_marker()

        // Helper rule to check if we're at a list separator (forces list termination)
        // Matches either a line comment (//) or empty block attributes ([]) on their own line
        // Note: Separator must be preceded by at least one blank line (2+ newlines)
        // Without a blank line before it, a comment is just skipped, not a separator
        rule at_list_separator(offset: usize)
        // An inner list may already have consumed the LF after its last attribute.
        = (eol()*<2,> / at_line_start(offset) eol()) at_list_separator_content()

        // Helper rule to check for separator content at current position (no leading newlines)
        // Used by continuation_lines to stop at separators
        rule at_list_separator_content()
        = "//" [^'\n']* (&eol() / ![_])  // Line comment separator
        / whitespace()* "[" whitespace()* "]" whitespace()* (&eol() / ![_])  // Empty block attributes

        // A principal ends at the next LF. Leave it for the continuation
        // rules, which decide whether the next line belongs to this item.
        rule list_line_text()
        = #{|input, start| {
            let tail = &input[start..];
            let len = memchr::memchr(b'\n', tail.as_bytes()).unwrap_or(tail.len());
            peg::RuleResult::Matched(start + len, ())
        }}

        // An ordinary list collects adjacent attributes up to the end of the
        // item. Without a block in that item they have no target, even when
        // the last child is a description list. An empty attribute list
        // remains a list separator in both modes.
        rule list_attribute_line()
        = &"[" !at_list_separator_content() attribute_or_anchor_line_match()

        rule adjacent_list_attributes()
        = (list_attribute_line() comment_line()*)+

        // An ordinary child can consume metadata for another list item.
        // Other metadata returns to the enclosing description list.
        rule description_parent(offset: usize) -> ()
        = {? state.description_list_scope.is_some_and(|scope| scope.offset == state.list_scope_offset(offset))
            .then_some(()).ok_or("no description parent") }

        rule ordinary_item_attributes(offset: usize)
        = !description_parent(offset) adjacent_list_attributes()

        // Inside a definition, a comment between the attributes and
        // the next list releases both to the surrounding document.
        rule interrupted_definition_metadata(offset: usize)
        = &"[" description_parent(offset) (list_attribute_line() eol()*)+ comment_line()

        // A child can consume the newline after its last attribute. In
        // that case another newline separates the next group from the list.
        rule adjacent_list_gap(offset: usize)
        = eol()*<2,> pos:position!() &"[" {?
            (state.list_boundary == Some(ListBoundary::Attached(pos + offset)))
                .then_some(()).ok_or("metadata after an empty term")
          }
        / !at_line_start(offset) eol() comment_line()*

        rule unused_list_attributes(offset: usize)
        = ordinary_item_attributes(offset) (
            &(eol() / ![_] / list_continuation_line() / list_block_delimiter() / at_ordinary_parent_item(offset))
            / title_line_match()+ adjacent_list_attributes()? &(list_block_delimiter() / eol()+ !list_continuation_line())
          )
        / &"." pos:position!() ({? (state.list_boundary == Some(ListBoundary::Attached(pos + offset)))
              .then_some(()).ok_or("no previous attachment") })
          title_line_match()+ adjacent_list_attributes()? &(list_block_delimiter() / eol()+ !list_continuation_line())

        rule list_block_delimiter()
        = (block_open() / table_delimiter()) (eol() / ![_])

        rule list_end_attributes(offset: usize)
        = adjacent_list_gap(offset) !indented_child_fence(offset) (
              unused_list_attributes(offset)
              / unused_indented_child_attributes(offset)
              // Keep the blank that separates a callout from the definition.
              / description_parent(offset) principal_attribute_group(offset) &(eol() eol()+ at_callout_list_item())
              / description_parent(offset) list_attribute_line()+
                &(eol()+ (list_attribute_line() eol()*)+ (at_list_item_start() / at_callout_list_item()))
          )

        rule unused_indented_child_attributes(offset: usize)
        = &"[" pos:position!() ({? (state.list_boundary == Some(ListBoundary::Indented(pos + offset)))
              .then_some(()).ok_or("no indented child") })
          principal_attribute_group(offset) &(eol()+ at_description_parent_item(offset)
              / eol() callout_definition_attachment(offset))

        rule indented_child_fence(offset: usize)
        = pos:position!() ({? (state.list_boundary == Some(ListBoundary::IndentedChild(pos + offset)))
              .then_some(()).ok_or("no indented child") })
          adjacent_list_attributes() &list_block_delimiter()

        // A sibling can follow the principal, a nested list or any attachment.
        // Leave metadata for a child or continuation until its owner is known.
        rule ordinary_sibling_gap(offset: usize)
        = scope:list_item_scope(offset) pos:position!() (
            ({? scope.repeated_marker.then_some(()).ok_or("no repeated marker") })
            ({? (state.list_boundary == Some(ListBoundary::IndentedChild(pos + offset + 1)))
                .then_some(()).ok_or("return to enclosing marker") })
            adjacent_list_gap(offset) adjacent_list_attributes()? &at_ordinary_parent_item(offset)
            / ({? (!scope.repeated_marker).then_some(()).ok_or("repeated marker") })
              (adjacent_list_gap(offset) !interrupted_definition_metadata(offset)
                 (description_parent(offset) adjacent_list_attributes() / !description_parent(offset) list_continuation_metadata())
                 eol()* &at_ordinary_parent_item(offset)
                / !at_list_separator(offset) eol()* comment_line()*)
          ) !detached_block_start(offset)

        rule continuation_attribute_lines(offset: usize)
        = !description_parent(offset) list_continuation_metadata()

        rule list_continuation_metadata()
        = ((list_attribute_line() / title_line_match()) comment_line()*)+

        // A blank before a plus returns prose to the parent. A child marker
        // or indented text immediately after that plus stays with the item.
        rule returns_to_parent(offset: usize)
        = eol()+ "+" eol() !whitespace() !(!parent_list_item(offset) attached_list_marker())
          scope:list_item_scope(offset) {?
              scope.open.nested(CalloutListScope::at(state, offset).is_some())
                  .then_some(()).ok_or("no parent list")
          }

        rule attribute_continuation_gap(offset: usize)
        = eol()? comment_line()+ eol()+ &whitespace() !parent_list_item(offset)
        / eol()? comment_line()+ !returns_to_parent(offset) eol()+ &list_continuation_line()
          !(list_continuation_line() adjacent_list_attributes()? parent_list_item(offset))
        / eol() &list_continuation_line()
        / comment_line()* eol()+ !parent_list_item(offset) &attached_list_marker()
        / eol()? !dropped_attribute_continuation(offset) comment_line()*

        rule attributes_before_continuation(offset: usize)
        = !description_parent(offset) continued_metadata(offset)

        rule continued_metadata(offset: usize)
        = list_continuation_metadata() eol()* active_continuation() !detached_after_repeated_plus(offset)
          attribute_continuation_gap(offset)
          !trailing_block_metadata_match() !eol() &[_]

        // A run followed by prose belongs to the principal. Consume whole
        // groups so alternating attributes and comments never recheck every
        // suffix. The final group can still supply metadata to a child list.
        rule principal_attribute_group(offset: usize)
        = (&"[" !check_line_is_description_list(offset) &list_attribute_line() list_line_text()) ++ eol()

        rule indented_item_attributes()
        = &"[" list_attribute_line()+ eol()* &whitespace()

        rule ordinary_list_principal_line(offset: usize, current: ListMarker<'_>)
        = adjacent_comment_start() list_line_text()
        / !(
              &eol()
              / &at_list_item_start()
              / &list_block_delimiter()
              / &list_continuation_line()
              / &at_list_separator_content()
              / &(description_parent(offset) list_attribute_line())
              / &item_paragraph_after_principal(offset)
              / &unused_list_attributes(offset)
              / &nested_child_after_metadata(offset, current)
              / at_callout_list_item()
              / check_line_is_description_list(offset)
          ) (
              (principal_attribute_group(offset) (eol() comment())+ &(eol() list_attribute_line())) ++ eol()
              / principal_attribute_group(offset)
              / list_line_text()
          )

        // Block metadata in column one after a blank line starts a new description list.
        // Indented metadata-like text remains part of the current item.
        rule at_dlist_block_boundary()
        = eol()*<2,> &(
            ("[" ![']' | '['] [^']' | '\n']+ "]" whitespace()* eol())
            / ("[[" [^']']+ "]]" whitespace()* eol())
            / ("." ![' ' | '\t' | '\n' | '\r' | '.'] [^'\n']* eol())
        )

        rule unordered_list_prefix(offset: usize) -> (&'input str, usize, Option<ListItemScope<'input>>)
        = start:position!() whitespace()* marker_start:position!() marker:$(unordered_list_marker()) &whitespace()
          parent:enter_ordinary_list(offset, start, ListMarker::Unordered(marker))
        { (marker, marker_start, parent) }

        rule ordered_list_prefix(offset: usize) -> (&'input str, usize, Option<ListItemScope<'input>>)
        = start:position!() whitespace()* marker_start:position!() marker:$(ordered_list_marker()) &whitespace()
          parent:enter_ordinary_list(offset, start, ListMarker::Ordered(marker))
        { (marker, marker_start, parent) }

        rule unordered_list(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_ordered_marker: Option<&'input str>, allow_continuation: bool, is_nested: bool, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        // Parse the marker and enter its scope before constructing principals.
        // marker_start captures position before marker for correct first item location
        = prefix:unordered_list_prefix(offset)
        batch:(item:unordered_list_item_after_marker(offset, block_metadata, allow_continuation, prefix.0, prefix.1, parent_ordered_marker) { ListItems::first(item, direct) })
        (item:unordered_list_rest_item(offset, block_metadata, parent_ordered_marker, allow_continuation, prefix.0) { batch.borrow_mut().push(item, direct); })*
        list_end_attributes(offset)?
        {
            tracing::debug!("Found unordered list block");
            state.list_item_scope = prefix.2;
            let (items, end) = batch.into_inner().finish()?;

            Ok(build_ordinary_list(state, block_metadata, OrdinaryListLayout { start, end, offset, ordered: false, has_own_metadata: !is_nested }, items))
        }

        // Parse first item content after marker has been consumed by unordered_list
        // marker_start is the position where the marker began, for correct location tracking
        rule unordered_list_item_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, allow_continuation: bool, marker: &'input str, marker_start: usize, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = list_continuation_allowed(allow_continuation)
          item:unordered_list_item_with_continuation_after_marker(offset, block_metadata, marker, marker_start, parent_ordered_marker) { item }
        / item:unordered_list_item_no_continuation_after_marker(offset, block_metadata, marker, marker_start, parent_ordered_marker) { item }

        // Zero-cost guards for the front-of-alternative branch selector in
        // `*_list_rest_item`. Keeps the expensive item parse out of the branch
        // whose trailing semantic action would have just discarded it.
        rule parent_is_some(parent: Option<&'input str>) -> ()
        = {? if parent.is_some() { Ok(()) } else { Err("parent_is_none") } }

        rule parent_is_none(parent: Option<&'input str>) -> ()
        = {? if parent.is_none() { Ok(()) } else { Err("parent_is_some") } }

        rule unordered_list_rest_prefix(offset: usize, parent_ordered_marker: Option<&'input str>, base_marker: &str)
        = ordinary_sibling_gap(offset) !at_enclosing_unordered_marker(offset, base_marker)
          (parent_is_none(parent_ordered_marker) / !at_ordered_marker_ahead())

        rule unordered_list_rest_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_ordered_marker: Option<&'input str>, allow_continuation: bool, base_marker: &str) -> Result<(ListItem<'input>, usize), Error>
        = unordered_list_rest_prefix(offset, parent_ordered_marker, base_marker)
          item:unordered_list_item(offset, block_metadata, allow_continuation, parent_ordered_marker) { item }


        rule ordered_list(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_unordered_marker: Option<&'input str>, allow_continuation: bool, is_nested: bool, direct: Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        // Parse the marker and enter its scope before constructing principals.
        // marker_start captures position before marker for correct first item location
        = prefix:ordered_list_prefix(offset)
        batch:(item:ordered_list_item_after_marker(offset, block_metadata, allow_continuation, prefix.0, prefix.1, parent_unordered_marker) { ListItems::first(item, direct) })
        (item:ordered_list_rest_item(offset, block_metadata, parent_unordered_marker, allow_continuation, prefix.0) { batch.borrow_mut().push(item, direct); })*
        list_end_attributes(offset)?
        {
            tracing::debug!("Found ordered list block");
            state.list_item_scope = prefix.2;
            let (items, end) = batch.into_inner().finish()?;

            Ok(build_ordinary_list(state, block_metadata, OrdinaryListLayout { start, end, offset, ordered: true, has_own_metadata: !is_nested }, items))
        }

        // Parse first item content after marker has been consumed by ordered_list
        // marker_start is the position where the marker began, for correct location tracking
        rule ordered_list_item_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, allow_continuation: bool, marker: &'input str, marker_start: usize, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = list_continuation_allowed(allow_continuation)
          item:ordered_list_item_with_continuation_after_marker(offset, block_metadata, marker, marker_start, parent_unordered_marker) { item }
        / item:ordered_list_item_no_continuation_after_marker(offset, block_metadata, marker, marker_start, parent_unordered_marker) { item }

        rule ordered_list_rest_prefix(offset: usize, parent_unordered_marker: Option<&'input str>, base_marker: &str)
        = ordinary_sibling_gap(offset) !at_enclosing_ordered_marker(offset, base_marker)
          (parent_is_none(parent_unordered_marker) / !at_unordered_marker_ahead())

        rule ordered_list_rest_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_unordered_marker: Option<&'input str>, allow_continuation: bool, base_marker: &str) -> Result<(ListItem<'input>, usize), Error>
        = ordered_list_rest_prefix(offset, parent_unordered_marker, base_marker)
          item:ordered_list_item(offset, block_metadata, allow_continuation, parent_unordered_marker) { item }


        // Note: The `*_with_continuation` and `*_no_continuation` variants exist because
        // PEG parsers are greedy - nested items must NOT consume explicit continuations
        // that belong to their parent. Attempting to handle this in semantic actions
        // (by always parsing continuations then discarding them) would consume input
        // needed by the parent rule. This structural duplication is intentional.
        rule unordered_list_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, allow_continuation: bool, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = list_continuation_allowed(allow_continuation)
          item:unordered_list_item_with_continuation(offset, block_metadata, parent_ordered_marker) { item }
        / item:unordered_list_item_no_continuation(offset, block_metadata, parent_ordered_marker) { item }

        rule unordered_list_item_with_continuation(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = item_start:position!() whitespace()* marker:unordered_list_marker()
          head:unordered_list_head(offset, block_metadata, marker, item_start, item_start)
        // Try to parse nested list (ordered, or unordered with deeper markers)
        // Don't consume newlines if we're at a list separator (comment or [])
        // Nested items cannot consume parent-level continuations (allow_continuation: false)
        // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
        // alternative fails and backtracks, leaving eol() unconsumed for explicit_continuation
        nested:(!at_list_separator(offset) nested_content:unordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_ordered_marker) { nested_content })?
        explicit_continuations:list_attachments(offset, block_metadata, ListMarker::Unordered(marker),
            parent_ordered_marker, nested.is_some(), true)
        list_dangling_continuation(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), explicit_continuations, span_end, offset)
        }

        // Version with immediate continuations only (for nested items)
        // Nested items consume continuations with 0 empty lines (immediate attachment).
        // Continuations with 1+ empty lines bubble up to ancestor items.
        rule unordered_list_item_no_continuation(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = item_start:position!() whitespace()* marker:unordered_list_marker()
          head:unordered_list_head(offset, block_metadata, marker, item_start, item_start)
        // Nested items can still have nested lists, but those also cannot consume parent continuations
        // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
        // alternative fails and backtracks, leaving eol() unconsumed for immediate_continuation
        nested:(!at_list_separator(offset) nested_content:unordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_ordered_marker) { nested_content })?
        // Parse immediate continuations (0 empty lines) - these attach to this item
        // Ancestor continuations (1+ empty lines) bubble up to parent items
        immediate_continuations:list_attachments(offset, block_metadata, ListMarker::Unordered(marker),
            parent_ordered_marker, nested.is_some(), false)
        dangling_item_attributes(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), immediate_continuations, span_end, offset)
        }

        // After-marker variants: used when marker has already been consumed by parent rule
        // These are identical to the regular variants except they take marker as a parameter
        // instead of parsing it, and start after the marker position
        rule unordered_list_item_with_continuation_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, marker: &'input str, marker_start: usize, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = empty_start:position!()
          head:unordered_list_head(offset, block_metadata, marker, marker_start, empty_start)
        nested:(!at_list_separator(offset) nested_content:unordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_ordered_marker) { nested_content })?
        explicit_continuations:list_attachments(offset, block_metadata, ListMarker::Unordered(marker),
            parent_ordered_marker, nested.is_some(), true)
        list_dangling_continuation(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), explicit_continuations, span_end, offset)
        }

        rule unordered_list_item_no_continuation_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, marker: &'input str, marker_start: usize, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = empty_start:position!()
          head:unordered_list_head(offset, block_metadata, marker, marker_start, empty_start)
        nested:(!at_list_separator(offset) nested_content:unordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_ordered_marker) { nested_content })?
        immediate_continuations:list_attachments(offset, block_metadata, ListMarker::Unordered(marker),
            parent_ordered_marker, nested.is_some(), false)
        dangling_item_attributes(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), immediate_continuations, span_end, offset)
        }

        /// Parse nested content within an unordered list item (e.g., nested ordered or unordered list)
        /// Note: allow_continuation is false to prevent nested items from consuming parent-level continuations
        /// current_marker: the marker of the parent unordered list item (e.g., "*" or "**")
        /// parent_ordered_marker: the marker of an ancestor ordered list (if any), to prevent
        /// consuming sibling ordered markers that belong to a parent ordered list context
        rule unordered_list_item_nested_after_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_ordered_marker: Option<&'input str>) -> Option<Result<Block<'input>, Error>>
        = entry:unordered_child_after_principal(offset, block_metadata, current_marker, parent_ordered_marker)
          list:native_list_entry(offset, &entry, block_metadata) { Some(list) }

        rule unordered_child_after_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_ordered_marker: Option<&'input str>) -> ListEntry<'input>
        = !at_line_start(offset) eol() comment_line()* !paragraph_attachment(offset) nested:(
            unordered_child_entry_with_metadata(offset, block_metadata, current_marker, parent_ordered_marker)
            / unordered_child_entry(offset, block_metadata, current_marker, parent_ordered_marker)
          ) { nested }
        / eol()+ !at_callout_list_item() nested:unordered_child_entry(offset, block_metadata, current_marker, parent_ordered_marker) { nested }

        /// Parse a nested unordered list where all items have markers deeper than parent_marker.
        /// This is used to parse same-type nesting (e.g., ** inside *) as hierarchical content
        /// rather than flat siblings, enabling proper ancestor continuation handling.
        /// Uses allow_continuation=false to prevent nested items from consuming parent continuations.
        rule unordered_list_nested(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_marker: &str, parent_ordered_marker: Option<&'input str>, has_own_metadata: bool) -> Result<Block<'input>, Error>
        // Parse first item - must have a deeper marker than parent_marker
        = &at_nested_unordered_marker(offset, parent_marker)
          prefix:unordered_list_prefix(offset)
        batch:(item:unordered_list_item_after_marker(offset, block_metadata, false, prefix.0, prefix.1, parent_ordered_marker) { ListItems::first(item, None) })
          // Parse rest items - only those at same level as prefix.0 (not deeper, not shallower than parent)
        (item:unordered_list_nested_rest_item(offset, block_metadata, parent_marker, prefix.0, parent_ordered_marker) { batch.borrow_mut().push(item, None); })*
        list_end_attributes(offset)?
        {
            tracing::debug!("Found nested unordered list block");
            state.list_item_scope = prefix.2;
            let (items, end) = batch.into_inner().finish()?;

            Ok(build_ordinary_list(state, block_metadata, OrdinaryListLayout { start, end, offset, ordered: false, has_own_metadata }, items))
        }

        /// Parse rest items in a nested unordered list.
        /// Matching an enclosing list marker ends this list.
        rule unordered_list_nested_rest_prefix(offset: usize, parent_marker: &str, base_marker: &str)
        = !(eol()+ comment_line()* at_nested_unordered_marker(offset, base_marker))
          ordinary_sibling_gap(offset) !at_enclosing_unordered_marker(offset, base_marker)

        rule unordered_list_nested_rest_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_marker: &str, base_marker: &str, parent_ordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = unordered_list_nested_rest_prefix(offset, parent_marker, base_marker)
          item:unordered_list_item(offset, block_metadata, false, parent_ordered_marker) { item }



        // See comment on unordered_list_item for why *_with/without_continuation variants exist.
        rule ordered_list_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, allow_continuation: bool, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = list_continuation_allowed(allow_continuation)
          item:ordered_list_item_with_continuation(offset, block_metadata, parent_unordered_marker) { item }
        / item:ordered_list_item_no_continuation(offset, block_metadata, parent_unordered_marker) { item }

        rule ordered_list_item_with_continuation(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = item_start:position!() whitespace()* marker:ordered_list_marker()
          head:ordered_list_head(offset, block_metadata, marker, item_start, item_start)
        // Try to parse nested list (unordered, or ordered with deeper markers)
        // Don't consume newlines if we're at a list separator (comment or [])
        // Nested items cannot consume parent-level continuations (allow_continuation: false)
        // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
        // alternative fails and backtracks, leaving eol() unconsumed for explicit_continuation
        nested:(!at_list_separator(offset) nested_content:ordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_unordered_marker) { nested_content })?
        explicit_continuations:list_attachments(offset, block_metadata, ListMarker::Ordered(marker),
            parent_unordered_marker, nested.is_some(), true)
        list_dangling_continuation(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), explicit_continuations, span_end, offset)
        }

        // Version with immediate continuations only (for nested items)
        // Nested items consume continuations with 0 empty lines (immediate attachment).
        // Continuations with 1+ empty lines bubble up to ancestor items.
        rule ordered_list_item_no_continuation(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = item_start:position!() whitespace()* marker:ordered_list_marker()
          head:ordered_list_head(offset, block_metadata, marker, item_start, item_start)
        // Nested items can still have nested lists, but those also cannot consume parent continuations
        // NOTE: nested_content is NOT optional here - if no nested content matches, the entire
        // alternative fails and backtracks, leaving eol() unconsumed for immediate_continuation
        nested:(!at_list_separator(offset) nested_content:ordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_unordered_marker) { nested_content })?
        // Parse immediate continuations (0 empty lines) - these attach to this item
        // Ancestor continuations (1+ empty lines) bubble up to parent items
        immediate_continuations:list_attachments(offset, block_metadata, ListMarker::Ordered(marker),
            parent_unordered_marker, nested.is_some(), false)
        dangling_item_attributes(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), immediate_continuations, span_end, offset)
        }

        // After-marker variants for ordered lists: used when marker has already been consumed by parent rule
        rule ordered_list_item_with_continuation_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, marker: &'input str, marker_start: usize, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = empty_start:position!()
          head:ordered_list_head(offset, block_metadata, marker, marker_start, empty_start)
        nested:(!at_list_separator(offset) nested_content:ordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_unordered_marker) { nested_content })?
        explicit_continuations:list_attachments(offset, block_metadata, ListMarker::Ordered(marker),
            parent_unordered_marker, nested.is_some(), true)
        list_dangling_continuation(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), explicit_continuations, span_end, offset)
        }

        rule ordered_list_item_no_continuation_after_marker(offset: usize, block_metadata: &BlockParsingMetadata<'input>, marker: &'input str, marker_start: usize, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = empty_start:position!()
          head:ordered_list_head(offset, block_metadata, marker, marker_start, empty_start)
        nested:(!at_list_separator(offset) nested_content:ordered_list_item_nested_after_principal(offset, block_metadata, marker, parent_unordered_marker) { nested_content })?
        immediate_continuations:list_attachments(offset, block_metadata, ListMarker::Ordered(marker),
            parent_unordered_marker, nested.is_some(), false)
        dangling_item_attributes(offset)?
        parent_item_continuation(offset)?
        {
            head.finish_attached(state, nested.flatten(), immediate_continuations, span_end, offset)
        }

        /// Parse nested content within an ordered list item (e.g., nested unordered or ordered list)
        /// Note: allow_continuation is false to prevent nested items from consuming parent-level continuations
        /// current_marker: the marker of the parent ordered list item (e.g., "." or "..")
        /// parent_unordered_marker: the marker of an ancestor unordered list (if any), to prevent
        /// consuming sibling unordered markers that belong to a parent unordered list context
        rule ordered_list_item_nested_after_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_unordered_marker: Option<&'input str>) -> Option<Result<Block<'input>, Error>>
        = entry:ordered_child_after_principal(offset, block_metadata, current_marker, parent_unordered_marker)
          list:native_list_entry(offset, &entry, block_metadata) { Some(list) }

        rule ordered_child_after_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>, current_marker: &'input str, parent_unordered_marker: Option<&'input str>) -> ListEntry<'input>
        = !at_line_start(offset) eol() comment_line()* !paragraph_attachment(offset) nested:(
            ordered_child_entry_with_metadata(offset, block_metadata, current_marker, parent_unordered_marker)
            / ordered_child_entry(offset, block_metadata, current_marker, parent_unordered_marker)
          ) { nested }
        / eol()+ !at_callout_list_item() nested:ordered_child_entry(offset, block_metadata, current_marker, parent_unordered_marker) { nested }

        /// Parse a nested ordered list where all items have markers deeper than parent_marker.
        /// This is used to parse same-type nesting (e.g., .. inside .) as hierarchical content
        /// rather than flat siblings, enabling proper ancestor continuation handling.
        /// Uses allow_continuation=false to prevent nested items from consuming parent continuations.
        rule ordered_list_nested(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_marker: &str, parent_unordered_marker: Option<&'input str>, has_own_metadata: bool) -> Result<Block<'input>, Error>
        // Parse first item - must have a deeper marker than parent_marker
        = &at_nested_ordered_marker(offset, parent_marker)
          prefix:ordered_list_prefix(offset)
        batch:(item:ordered_list_item_after_marker(offset, block_metadata, false, prefix.0, prefix.1, parent_unordered_marker) { ListItems::first(item, None) })
          // Parse rest items - only those at same level as prefix.0 (not deeper, not shallower than parent)
        (item:ordered_list_nested_rest_item(offset, block_metadata, parent_marker, prefix.0, parent_unordered_marker) { batch.borrow_mut().push(item, None); })*
        list_end_attributes(offset)?
        {
            tracing::debug!("Found nested ordered list block");
            state.list_item_scope = prefix.2;
            let (items, end) = batch.into_inner().finish()?;

            Ok(build_ordinary_list(state, block_metadata, OrdinaryListLayout { start, end, offset, ordered: true, has_own_metadata }, items))
        }

        /// Parse rest items in a nested ordered list.
        /// Matching an enclosing list marker ends this list.
        rule ordered_list_nested_rest_prefix(offset: usize, parent_marker: &str, base_marker: &str)
        = !(eol()+ comment_line()* at_nested_ordered_marker(offset, base_marker))
          ordinary_sibling_gap(offset) !at_enclosing_ordered_marker(offset, base_marker)

        rule ordered_list_nested_rest_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_marker: &str, base_marker: &str, parent_unordered_marker: Option<&'input str>) -> Result<(ListItem<'input>, usize), Error>
        = ordered_list_nested_rest_prefix(offset, parent_marker, base_marker)
          item:ordered_list_item(offset, block_metadata, false, parent_unordered_marker) { item }



        // Only a column-one marker with nonempty text starts a callout item.
        // This probe is also used by list boundaries without parsing child macros.
        rule at_callout_list_item()
        = &(callout_list_marker() whitespace()+ [^' ' | '\t' | '\r' | '\n'])

        // Stop child lists and attached paragraphs before the next parent item,
        // leaving its marker for callout_list_rest_item. The offset check keeps
        // markers in reparsed delimited blocks outside this boundary.
        rule at_callout_parent_item(offset: usize)
        = at_callout_list_item() callout_parent(offset)

        rule callout_has_parent(offset: usize) -> ()
        = ordinary_parent(offset)
        / {? CalloutListScope::at(state, offset).is_some_and(|scope| scope.nested)
              .then_some(()).ok_or("no outer callout") }

        rule callout_parent(offset: usize)
        = {?
            (CalloutListScope::at(state, offset).is_some()).then_some(()).ok_or("not a callout parent")
        }

        rule enter_callout_list(offset: usize) -> CalloutContext<'input>
        = start:position!() { CalloutContext::enter(state, offset, start) }

        rule callout_list(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        // Check the item boundary before changing callout scope.
        = at_callout_list_item() structural_block_boundaries(block_metadata)
        context:enter_callout_list(offset)
        first:callout_list_item(offset, block_metadata)
        rest:(callout_list_rest_item(offset, block_metadata))*
        {
            let callouts = context.leave(state);
            tracing::debug!("Found callout list block");
            let mut content = vec![first?];
            for item in rest {
                content.push(item?);
            }
            let end = content.last().map_or(span_end, |(_, _, item_end)| *item_end);

            Ok(build_callout_list(state, block_metadata, state.create_location(start+offset, end+offset), content, &callouts))
        }

        // A blank line ends a callout list inside another list. At the
        // document level, blank lines can separate callout siblings.
        rule callout_list_container(offset: usize)
        = ordinary_parent(offset) / description_parent(offset)

        rule callout_item_gap(offset: usize)
        = ({? (!CalloutListScope::at(state, offset).is_some_and(|scope| scope.nested))
              .then_some(()).ok_or("nested callout") })
          (adjacent_callout_comments(offset) / !(eol() eol() callout_list_container(offset)) eol()*)
          !detached_block_start(offset)
        // An indented callout gives its next marker back to the parent
        // after a blank line or another attachment.
        / ({? matches!(state.list_boundary, Some(ListBoundary::IndentedCallout(_)))
              .then_some(()).ok_or("end of indented callouts") })
          !(at_line_start(offset) eol()) eol()?

        rule callout_list_rest_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<(CalloutListItem<'input>, String, usize), Error>
        = callout_item_gap(offset) item:callout_list_item(offset, block_metadata) { item }

        // Ordinary lists can contain callouts, but a marker belonging to an
        // active callout parent must be left for that parent's next item.
        rule nested_callout_list(offset: usize, metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = !at_callout_parent_item(offset) start:position!()
          child_metadata:nested_list_content_metadata(metadata)
          list:callout_list(start, offset, &child_metadata) { list }

        // Probe for an implicit child without consuming input. A parent marker
        // takes precedence even when its text contains a description delimiter,
        // and an item of an enclosing ordinary list ends the callout list.
        rule callout_child_marker(offset: usize)
        = !at_callout_parent_item(offset) !at_ordinary_parent_item(offset) (
            &(whitespace()* (unordered_list_marker() / ordered_list_marker()) whitespace())
            / check_line_is_description_list(offset)
        )

        // Attach an implicit child before callout_list_item handles explicit `+`
        // blocks. Metadata must be adjacent to the principal text; a blank line
        // before metadata starts a separate list.
        rule callout_list_nested(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = entry:callout_child_after_principal(offset, block_metadata)
          list:native_list_entry(offset, &entry, block_metadata) { list }

        rule adjacent_callout_comments(offset: usize)
        = !at_line_start(offset) eol() comment_line()+

        rule callout_child_after_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> ListEntry<'input>
        = (adjacent_callout_comments(offset) / eol()) !paragraph_attachment(offset) child:(
            indented_child_entry(offset, block_metadata)
            / &(child_attributes(offset) callout_child_marker(offset))
            start:position!()
            metadata:parsed_nested_list_metadata(offset, block_metadata.parent_section_level)
            kind:attached_child_kind(offset, true) body_offset:position!()
            { ListEntry { start, body_offset, metadata: Some(Box::new(metadata)), kind } }
            / (eol()+ list_continuation_line() !at_description_parent_item(offset) / eol()*)
              callout_child_marker(offset) start:position!()
            metadata:nested_list_content_metadata(block_metadata)
            kind:attached_child_kind(offset, false) body_offset:position!()
            { ListEntry { start, body_offset, metadata: Some(Box::new(metadata)), kind } }
        ) { child }

        rule attached_child_kind(offset: usize, own: bool) -> ListKind<'input>
        = &(whitespace()* unordered_list_marker() whitespace())
        { ListKind::Unordered(OrdinaryListKind { parent_other: None, parent_same: None, allow_continuation: false, has_own_metadata: own }) }
        / &(whitespace()* ordered_list_marker() whitespace())
        { ListKind::Ordered(OrdinaryListKind { parent_other: None, parent_same: None, allow_continuation: false, has_own_metadata: own }) }
        / &description_list_ahead(offset) { ListKind::Description }

        // Inherit section context and text settings without copying the parent's
        // ID, title, or style onto a child that has no metadata of its own.
        rule nested_list_content_metadata(parent: &BlockParsingMetadata<'input>) -> BlockParsingMetadata<'input>
        = {
            BlockParsingMetadata {
                parent_section_level: parent.parent_section_level,
                substitutions: parent.substitutions,
                hardbreaks: parent.hardbreaks,
                ..BlockParsingMetadata::default()
            }
        }

        // An enclosing ordinary list handles metadata on a returning continuation.
        rule callout_trailing_attributes(offset: usize)
        = adjacent_list_gap(offset) adjacent_list_attributes()
          !(eol() callout_list_container(offset)) eol()* &at_callout_parent_item(offset)
        / (!ordinary_parent(offset) / description_parent(offset)) list_end_attributes(offset)

        rule callout_list_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<CalloutItem<'input>, Error>
        = head:callout_list_head(offset, block_metadata)
        nested:(!at_list_separator(offset) child:callout_list_nested(offset, block_metadata) { child })?
        parent:callout_has_parent(offset)?
        explicit_continuations:list_attachments(offset, block_metadata, ListMarker::Callout,
            None, nested.is_some(), parent.is_none())
        list_dangling_continuation(offset)?
        parent_item_continuation(offset)?
        end:position!() callout_trailing_attributes(offset)?
        {
            let blocks = nested.into_iter().chain(explicit_continuations).collect();
            head.finish(state, blocks, end, offset)
        }

        rule callout_list_head(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> CalloutItemHead<'input>
        = at_callout_list_item()
        start:position!()
        indented:({ state.list_boundary.is_some_and(|boundary| boundary.indented_at(start + offset)) })
        marker:callout_list_marker()
        whitespace()
        first_line_start:position!()
        ({ ListItemScope::start_item(state, start + offset); })
        principal:list_item_principal(offset, block_metadata, first_line_start, None)
        {
            let (principal, end) = principal;
            if indented || CalloutListScope::at(state, offset).is_some_and(|scope| scope.nested) {
                state.list_boundary = Some(ListBoundary::IndentedCallout(span_end + offset + 1));
            }
            CalloutItemHead {
                principal, marker, start: span_start,
                end: calculate_item_end(end == first_line_start, span_start, end),
            }
        }

        rule callout_list_principal_line(offset: usize)
        = adjacent_comment_start() list_line_text()
        / !at_callout_list_item() !at_list_item_start() !list_block_delimiter()
          !check_line_is_description_list(offset)
          !(whitespace()* ("[" / "+" whitespace()* eol() / eol()))
          list_line_text()

        rule unordered_list_head(offset: usize, metadata: &BlockParsingMetadata<'input>, marker: &'input str, item_start: usize, empty_start: usize) -> ListItemHead<'input>
        = whitespace()
        checked:checklist_item()?
        first_line_start:position!()
        ({ ListItemScope::start_item(state, item_start + offset); })
        principal:list_item_principal(offset, metadata, first_line_start, Some(ListMarker::Unordered(marker)))
        {
            let (principal, end) = principal;
            ListItemHead {
                principal, marker, checked, start: item_start,
                end: calculate_item_end(end == first_line_start, empty_start, end),
            }
        }

        rule ordered_list_head(offset: usize, metadata: &BlockParsingMetadata<'input>, marker: &'input str, item_start: usize, empty_start: usize) -> ListItemHead<'input>
        = whitespace()
        first_line_start:position!()
        ({ ListItemScope::start_item(state, item_start + offset); })
        principal:list_item_principal(offset, metadata, first_line_start, Some(ListMarker::Ordered(marker)))
        {
            let (principal, end) = principal;
            ListItemHead {
                principal, marker, checked: None, start: item_start,
                end: calculate_item_end(end == first_line_start, empty_start, end),
            }
        }

        // A plus after adjacent attributes still leaves the first paragraph
        // adjacent to the item. A blank before the plus can return it to a parent.
        rule folded_list_prefix(offset: usize, callout: bool)
        = &"[" lines:$(ordinary_item_attributes(offset) (
            &title_line_match()
            / (
                !returns_to_parent(offset) eol()* active_continuation() folded_metadata(offset)
                / eol()* &whitespace()
                / !list_continuation_line() !atx_heading_prefix() {? callout.then_some(()).ok_or("ordinary item") }
              )
              !comment_line() !eol() !list_block_delimiter()
              !at_list_item_start() !at_callout_list_item() !check_line_is_description_list(offset)
              (!block_metadata_line_match() / &title_line_match()) &[_]
          ))
          {? (!paragraph_style(state.options.compatibility_mode, list_paragraph_style(state, lines).as_deref())).then_some(()).ok_or("styled paragraph") }

        // A blank can follow an attribute or a plus. After a comment it
        // ends the attachment, even when the comment follows another gap.
        rule folded_metadata(offset: usize)
        = eol()? (folded_attribute_group() !returns_to_parent(offset) (eol()* "+" eol() eol()?)?)*
          (eol()+ &whitespace())?
          repeated_continuations()
          !unused_repeated_continuation(offset)

        rule folded_attribute_group()
        = (list_attribute_line() eol()?)+ (comment_line()+ adjacent_list_attributes()?)?
        / comment_line()+ adjacent_list_attributes()?

        // Once the first paragraph folds into the item, both paragraph
        // boundaries and list markers interrupt its remaining text.
        rule folded_list_line(offset: usize)
        = adjacent_comment_start() list_line_text()
        / !eol() !list_block_delimiter() !list_attribute_line()
          !list_continuation_line() !at_list_item_start()
          !at_callout_list_item() !check_line_is_description_list(offset)
          !empty_list_separator() [^'\n']+

        // A style that changes the paragraph type can start an attachment
        // even without a plus. A sibling still ends the item.
        rule styled_item_paragraph(offset: usize)
        = &"[" lines:$(ordinary_item_attributes(offset)) styled_item_target(offset, lines)

        rule styled_item_target(offset: usize, lines: &str)
        = (eol()+ &(whitespace() / attached_list_marker()))?
          !eol() !list_continuation_line() !list_block_delimiter() !parent_list_item(offset)
          &[_]
          style:({ list_paragraph_style(state, lines) })
          ({? paragraph_style(state.options.compatibility_mode, style.as_deref()).then_some(()).ok_or("ordinary text") })
          (!atx_heading_prefix() !attached_list_marker() !at_callout_list_item() / {?
              style_overrides_block_form(state.options.compatibility_mode, style.as_deref()).then_some(()).ok_or("child list")
          })

        // After a multiline principal the title belongs to a separate block.
        rule item_paragraph_after_principal(offset: usize)
        = &"[" (indented_item_attributes()
            / lines:$(ordinary_item_attributes(offset)) (title_line_match() / styled_item_target(offset, lines)))

        // Run before child parsing to register footnotes in source order.
        rule list_item_principal(offset: usize, metadata: &BlockParsingMetadata<'input>, start: usize, marker: Option<ListMarker<'input>>) -> (Result<Vec<InlineNode<'input>>, Error>, usize)
        = list_line_text()
          gap:(
              eol() from:position!() comment_line()* !callout_parent_attachment(offset)
              folded_list_prefix(offset, marker.is_none()) to:position!()
              title_end:(&(title_line_match()+ end:position!() { end }))?
              list_line_text() (eol() folded_list_line(offset))* { Some((from-start..to-start, title_end)) }
              / current:({? marker.ok_or("callout") })
                (eol() &("[" / adjacent_comment_start()) ordinary_list_principal_line(offset, current))*
                (eol() !list_attribute_line() ordinary_list_principal_line(offset, current))* { None }
              / (eol() callout_list_principal_line(offset))* { None }
          )
          text:#{|input, end| peg::RuleResult::Matched(end, &input[start..end])}
          attached:(&(eol() list_attribute_line()))?
          {
            let next = span_end + offset + 1;
            let folded = gap.as_ref().map(|(range, title_end)| {
                Continuation::record_plus(state, state.list_scope_offset(offset), &text[range.end..]);
                ListBoundary::folded(text, range, title_end.map(|end| end-start), next)
            });
            let prose = Prose::filter(state, text, start + offset, gap.map(|(range, _)| range).unwrap_or_default());
            let end = prose.end() - offset;
            state.list_boundary = folded.or_else(|| {
                if state.list_item_scope.is_some_and(|scope| scope.indented.is_some()) {
                    Some(ListBoundary::IndentedChild(next))
                } else if !prose.source.contains('\n') {
                    Some(ListBoundary::FirstLine(next))
                } else {
                    (marker.is_none() || attached.is_some()).then_some(ListBoundary::Attached(next))
                }
            });
            let principal = if prose.text.trim().is_empty() {
                Ok(Vec::new())
            } else {
                prose.inlines(state, metadata)
            };
            (principal, end)
        }

        rule checklist_item() -> ListItemCheckedStatus
            = checked:(("[x]" / "[X]" / "[*]") { ListItemCheckedStatus::Checked } / "[ ]" { ListItemCheckedStatus::Unchecked }) whitespace()
        {
            checked
        }

        rule check_line_is_description_list(offset: usize)
        = pos:position!() {?
            if state.source_tail(pos + offset).is_some_and(|tail| find_dlist_marker(tail.as_bytes(), 0)) {
                Ok(())
            } else {
                Err("no dlist marker on current line")
            }
        }

        rule at_description_parent_item(offset: usize)
        = at_description_scope_item(offset, state.description_list_scope)

        rule at_description_scope_item(offset: usize, parent: Option<DescriptionListScope<'input>>)
        = scope:({? parent.filter(|scope| scope.offset == state.list_scope_offset(offset)).ok_or("no description parent") })
          (!(description_list_marker() (eol() / " " / ![_]) / eol()) [_])+
          marker:description_list_marker() &(eol() / " " / ![_]) {?
              scope.contains(marker).then_some(()).ok_or("not a description parent item")
          }

        rule enter_description_list(offset: usize) -> Option<DescriptionListScope<'input>>
        = start:position!() {
            let parent = state.description_list_scope;
            let list_offset = state.list_scope_offset(offset);
            let mut scope = parent.filter(|scope| scope.offset == list_offset)
                .unwrap_or_else(|| DescriptionListScope::new(list_offset,
                    state.list_item_scope.is_none_or(|scope| scope.offset != list_offset)));
            scope.in_indented_item = state.list_boundary == Some(ListBoundary::Indented(start + offset));
            if !scope.in_indented_item && let Some(outer) = &mut state.list_item_scope && outer.offset == list_offset {
                outer.continuation = Continuation::Embedded;
            }
            state.description_list_scope = Some(scope);
            parent
        }

        rule select_description_marker(marker: &'input str)
        = {
            if let Some(scope) = state.description_list_scope.as_mut() {
                scope.select(marker);
            }
        }

        rule description_list(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = !at_list_item_start() !at_callout_list_item() !at_description_parent_item(offset)
          check_line_is_description_list(offset)
        parent_scope:enter_description_list(offset)
        first_item:description_list_item(offset, block_metadata)
        additional_items:description_list_additional_items(offset, block_metadata, parent_scope)*
        {
            state.description_list_scope = parent_scope;
            tracing::debug!("Found description list block with auto-attachment support");
            let mut items = vec![first_item?];

            for additional in additional_items {
                items.push(additional?);
            }

            let actual_end = items.last().map_or(span_end, |item| {
                let loc_end = item.location.absolute_end;
                loc_end - offset
            });

            Ok(build_description_list(block_metadata, state.create_location(start+offset, actual_end+offset), items))
        }

        // Parse additional description list items (after potential auto-attached content)
        //
        // !at_dlist_block_boundary() prevents continuing the list when a blank line is
        // followed by block attributes. This allows attributes to apply to a new list.
        rule description_list_additional_prefix(offset: usize, parent_scope: Option<DescriptionListScope<'input>>)
        = !at_dlist_block_boundary()
        eol()*
        !at_description_scope_item(offset, parent_scope)
        !attribute_or_anchor_line_match()
        !at_callout_list_item()
        !at_list_item_start()
        check_line_is_description_list(offset)

        rule description_list_additional_items(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_scope: Option<DescriptionListScope<'input>>) -> Result<DescriptionListItem<'input>, Error>
        = description_list_additional_prefix(offset, parent_scope)
          item:description_list_item(offset, block_metadata) { item }

        // A missing principal can start after blank lines, with the same list boundaries.
        rule description_list_principal_line(offset: usize)
        = adjacent_comment_start()
        / !eol()
        !at_callout_list_item()
        !check_line_is_description_list(offset)
        !(whitespace()* (unordered_list_marker() / ordered_list_marker()) whitespace())
        !list_continuation_line()
        !(example_delimiter() (eol() / ![_]))
        !listing_delimiter()
        !literal_delimiter()
        !sidebar_delimiter()
        !quote_delimiter()
        !pass_delimiter()
        !comment_delimiter()
        !table_delimiter()
        !(open_delimiter() (whitespace()* eol()))
        !markdown_code_delimiter()
        !attribute_or_anchor_line_match()

        rule description_list_term_source() -> DescriptionTermSource<'input>
        = term_start:position!()
          term:$((!(description_list_marker() (eol() / " " / ![_]) / eol()) [_])+)
          term_end:position!()
          delim_start:position!() delimiter:description_list_marker() delim_end:position!()
        { DescriptionTermSource { raw: term, start: term_start, end: term_end, delimiter_start: delim_start, delimiter_end: delim_end, delimiter } }

        // After a comment and a blank line only indented text can
        // supply a missing definition. The usual list boundaries still apply.
        rule definition_gap(comments: &str, indented: bool)
        = eol() !eol()
        / eol()+ (&whitespace() / {? (!indented && comments.is_empty()).then_some(()).ok_or("indented definition") })

        rule description_list_head(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> DescriptionItemHead<'input>
        = term:description_list_term_source() select_description_marker(term.delimiter)
        indented:({ state.list_boundary == Some(ListBoundary::Indented(term.start + offset)) })
        whitespace()*
        principal_start:position!()
        comments:$((eol() (!eol() / ({? (!indented).then_some(()).ok_or("end of indented continuation") }) eol()+)
            comment() (eol() comment())*
            (eol() "+" &(eol()+ whitespace() description_list_principal_line(offset)))?)?)
        principal_content:$(
            (definition_gap(comments, indented) &description_list_principal_line(offset))?
            (!eol() [_])*
            // Implicit text continuation: consume subsequent non-blank lines that
            // aren't new dlist entries, list items, continuation markers, or block
            // delimiters. This mirrors paragraph multi-line handling but with
            // dlist-specific stop conditions.
            (eol() !continued_definition_prefix(offset) description_list_principal_line(offset)
             (!eol() [_])+                             // continuation line content
            )*
        )
        content:({
            let start = principal_start + offset;
            if principal_content.is_empty() {
                Prose::new(state, comments, start)
            } else {
                let leading = principal_content.len() - principal_content.trim_start().len();
                Prose::new(state, principal_content.trim(), start + comments.len() + leading)
            }
        })
        principal:description_list_principal(offset, block_metadata, term.raw, term.start, term.end, &content)
        // A pending nested term can cross blanks up to the parent's metadata.
        // A blank after a comment has already ended the item.
        pending:(&(ordinary_parent(offset)
            ({? (principal_content.is_empty() && comments.is_empty()).then_some(()).ok_or("pending term") })
            eol()+ &list_attribute_line() !(list_continuation_metadata() atx_heading_prefix())
            next:position!() { next }))?
        {
            if indented || comments.ends_with("\n+") {
                state.list_boundary = Some(ListBoundary::Indented(span_end + offset + 1));
            } else if state.list_item_scope.is_some_and(|scope| scope.offset == state.list_scope_offset(offset)) {
                state.list_boundary = Some(ListBoundary::Attached(pending.unwrap_or(span_end + 1) + offset));
            }
            let principal_start = content.start - offset;
            DescriptionItemHead { source: DescriptionItemSource { term, principal_content: content.source, principal_start }, principal }
        }

        rule description_list_item(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<DescriptionListItem<'input>, Error>
        = head:description_list_head(offset, block_metadata)
          attached:description_list_attached_content(offset, block_metadata, head.source.term.delimiter)*
          description_item_end(offset)
        { head.finish(state, attached, offset) }

        rule ordinary_parent(offset: usize) -> ()
        = scope:list_item_scope(offset) {?
            (scope.ordered.is_some() || scope.unordered.is_some()).then_some(()).ok_or("no ordinary parent")
          }

        rule outer_definition(offset: usize)
        = {? state.description_list_scope.is_some_and(|scope|
              scope.offset == state.list_scope_offset(offset) && scope.outermost)
              .then_some(()).ok_or("no outer description list") }

        // When the outermost list is a description list, a line comment
        // ends the attachment even in a child. Leave any later attributes
        // on the separate delimited block.
        rule detached_definition_block(offset: usize)
        = eol()+ "+" eol() outer_definition(offset)
          eol()? &detached_list_block() metadata_before_comment() comment_line()+

        // A comment consumes the continuation before the next group of
        // attributes. Keep attributes for a child list in the definition.
        rule interrupted_definition_attachment(offset: usize)
        = list_continuation_line() list_attribute_line()+ comment() (eol() comment())*
          &(eol() list_attribute_line()+ eol()* !list_block_delimiter()
            !(!at_description_parent_item(offset) (attached_list_marker() / at_callout_list_item())))

        rule ordinary_ancestor(offset: usize)
        = {? state.list_item_scope.is_some_and(|scope| scope.offset == state.list_scope_offset(offset)
              && (scope.ordered.is_some() || scope.unordered.is_some()))
              .then_some(()).ok_or("no ordinary parent list") }

        // A comment ends the attached group inside a definition. Leave
        // the final newline and the next block for the enclosing item.
        // On the way out, a child marker can still be open. Check it
        // again when the definition decides which list gets the anchor.
        rule sibling_description_after_comment(offset: usize, returning: bool)
        = "+" whitespace()* eol() eol()
          (ordinary_ancestor(offset) / callout_parent(offset) / asciidoctor_mode() enclosed_definition(offset))
          !detached_list_boundary(offset) metadata:$((block_metadata_line_match() eol()?)*)
          (comment() / comment_block_match())
          (eol() (document_attribute_match() / period() title_line_text() / comment() / comment_block_match()))*
          &(eol() (
              &"[" (ordinary_ancestor(offset) / callout_parent(offset))
                !outer_definition(offset) (detached_heading_anchor(offset) / continuation_before_heading(offset))
              / asciidoctor_mode() list_continuation_allowed(!metadata.is_empty()) (
                  attribute_or_anchor_line_match() (block_metadata_line_match() / comment_line())* eol()* at_description_parent_item(offset)
                  / ordinary_ancestor(offset) attribute_or_anchor_line_match()+ comment_line()+
                    (attribute_or_anchor_line_match() comment_line()*)* (eol()+ !at_callout_list_item())?
                    (list_continuation_allowed(returning) / !at_ordinary_parent_item(offset)) next_list_marker(offset)
              )
          ))

        // A blank after the final anchor ends the group. Leave the
        // heading for the block sequence without the discarded ID.
        rule detached_heading_anchor(offset: usize)
        = attribute_or_anchor_line_match()+ &(eol()+ (metadata_comment_match() eol()*)*
          heading_match(offset, None))

        rule enclosed_definition(offset: usize)
        = description_parent(offset) (!outer_definition(offset) / nested_description_scope(offset))

        // A continuation can return through several lists. Keep the
        // comment and the following anchor for the enclosing definition.
        rule returns_to_definition(offset: usize)
        = &"+" enclosed_definition(offset) sibling_description_after_comment(offset, true)

        // A blank before the plus returns the continuation to the parent.
        // Heading text can follow the plus directly or after one blank.
        rule returned_continuation_target(offset: usize)
        = eol()? continuation_heading_text(offset)
        / asciidoctor_mode() eol() metadata_before_list(offset)

        rule continuation_heading_text(offset: usize)
        = atx_heading_prefix() / continuation_before_heading(offset)
        / asciidoctor_mode() !attached_list_marker() !at_callout_list_item()
          !block_metadata_line_match() setext_section_match(offset, None)

        rule returned_definition_metadata(offset: usize)
        = eol()+ "+" whitespace()* eol() enclosed_definition(offset)
          returned_continuation_target(offset)

        rule nested_description_scope(offset: usize)
        = {? state.description_list_scope.is_some_and(|scope|
              scope.offset == state.list_scope_offset(offset) && scope.nested())
              .then_some(()).ok_or("no parent definition") }

        rule description_item_end(offset: usize)
        = &(eol() returned_definition_metadata(offset))
        / eol() sibling_description_after_comment(offset, false) (
            eol() detached_heading_anchor(offset)
            / { state.returned_description = Some(span_end + offset); }
          )
        // In Draft the blank after the plus detaches the metadata
        // before a sibling term. Leave it for the block sequence.
        / !asciidoctor_mode() (ordinary_ancestor(offset) / callout_parent(offset))
          eol() "+" whitespace()* eol()
          &(eol() attribute_or_anchor_line_match()+ comment_line()+
            block_metadata_item_match()+ at_description_parent_item(offset))
        / asciidoctor_mode() ordinary_ancestor(offset) eol() "+" whitespace()* eol() eol()
          (block_metadata_line_match() eol()?)+ comment_line()* eol()* &at_description_parent_item(offset)
        / detached_definition_block(offset)
        / eol()+ interrupted_definition_attachment(offset) {
            if state.list_item_scope.is_some_and(|scope| scope.offset == state.list_scope_offset(offset)) {
                state.list_boundary = Some(ListBoundary::Attached(span_end + offset + 1));
            }
          }
        / &returned_verbatim_marker(offset)
        / eol()+ "+" whitespace()* &(eol()* ![_] / eol() trailing_block_metadata_match())
        / eol()+ detached_heading_continuation(offset)
        / eol() "+" eol() eol() unused_continuation_attributes(offset)
        / (eol()+ "+" whitespace()* eol() dropped_list_continuation(offset))?

        // As with list_item_principal, process parent macros before attachments.
        rule description_list_principal(offset: usize, block_metadata: &BlockParsingMetadata<'input>, term: &'input str, term_start: usize, term_end: usize, principal: &Prose<'input>) -> Result<(Vec<InlineNode<'input>>, Vec<InlineNode<'input>>), Error>
        = {
            let trimmed_term = term.trim();
            let leading_whitespace = term.len() - term.trim_start().len();
            let term_start = term_start + leading_whitespace;
            let term_end = term_end - (term.len() - term.trim_end().len());
            let term = process_inlines(
                state,
                block_metadata,
                term_start,
                term_end,
                offset,
                trimmed_term,
            )?;

            let principal_text = if principal.text.is_empty() {
                Vec::new()
            } else {
                principal.inlines(state, block_metadata)?
            };

            Ok((term, principal_text))
        }

        rule description_list_attached_content(offset: usize, block_metadata: &BlockParsingMetadata<'input>, delimiter: &'input str) -> Result<Vec<Block<'input>>, Error>
        = eol() content:(
            block:continued_definition(offset) { block.map(|block| vec![block]) }
            / definition_attachment_metadata(offset)
              block:block_in_continuation(offset, block_metadata.parent_section_level, Some(ListMarker::Description(delimiter)), AttachmentStart::Adjacent)
              { block.map(|block| vec![block]) }
            / description_list_explicit_continuation(offset, block_metadata, delimiter)
            // Auto-attach lists (even with blank lines before them)
            / description_list_auto_attached_list(offset, block_metadata)
        )
        {
            content
        }

        // After a line comment, an indented continuation supplies ordinary
        // definition text. A subsequent marker can still open a child list.
        rule continued_definition_prefix(offset: usize)
        = comment_line() "+" eol()+ &whitespace() &description_list_principal_line(offset)

        rule continued_definition(offset: usize) -> Result<Block<'input>, Error>
        = continued_definition_prefix(offset) depth:enter_block(offset)
          whitespace()+ start:position!()
          content:$([^'\n']+ (eol() folded_list_line(offset))*)
          {
              drop(depth);
              state.list_boundary = Some(ListBoundary::Indented(span_end + offset + 1));
              build_paragraph(state, &BlockParsingMetadata::default(), ParagraphParams {
                  start, content_start: start, end: span_end, offset, content, admonition: None,
              })
          }

        rule description_list_auto_attached_list(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Vec<Block<'input>>, Error>
        = entry:description_auto_entry(offset, block_metadata)
          list:native_list_entry(offset, &entry, block_metadata) { Ok(vec![list?]) }

        rule outside_indented_list(scope: ListItemScope<'input>)
        = adjacent_list_attributes()? candidate:ordinary_list_marker() {?
            (scope.open.contains(candidate) && scope.indented.is_some_and(|local| !local.contains(candidate)))
                .then_some(()).ok_or("ordinary marker")
          }

        rule indented_child_entry(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> ListEntry<'input>
        = start:position!() (
            ({? matches!(state.list_boundary, Some(ListBoundary::Indented(next) | ListBoundary::IndentedCallout(next)) if next == start + offset)
                .then_some(()).ok_or("no indented continuation") })
            &(adjacent_list_attributes()? at_list_item_start())
            / description_parent(offset) scope:list_item_scope(offset) &outside_indented_list(scope)
          )
          metadata:(&list_attribute_line() metadata:parsed_nested_list_metadata(offset, block_metadata.parent_section_level) { Box::new(metadata) })?
          kind:attached_child_kind(offset, metadata.is_some()) body_offset:position!()
          {
              state.list_boundary = Some(ListBoundary::Indented(body_offset + offset));
              ListEntry { start, body_offset, metadata, kind }
          }

        rule description_auto_entry(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> ListEntry<'input>
        = entry:description_child(offset, block_metadata) {
            if let Some(scope) = &mut state.description_list_scope {
                scope.after_ordinary_child = matches!(entry.kind, ListKind::Ordered(_) | ListKind::Unordered(_));
            }
            entry
          }

        rule description_child(offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> ListEntry<'input>
        = indented_child_entry(offset, block_metadata)
        / gap:$(eol()*) entry:description_auto_entry_with_metadata(offset, block_metadata, gap.len()) { entry }
        / eol()* !at_ordinary_parent_item(offset) start:position!()
          kind:description_ordinary_child_kind(offset, false) body_offset:position!()
          { ListEntry { start, body_offset, metadata: None, kind } }
        / nested_callout_start(offset) start:position!()
          metadata:nested_list_content_metadata(block_metadata)
          { ListEntry { start, body_offset: start, metadata: Some(Box::new(metadata)), kind: ListKind::Callout } }
        // Parsing a new delimiter as a child lets it return a continuation
        // to the parent before the parent's next list is recognized.
        / eol()* !detached_block_start(offset) nested_definition(offset)
          start:position!() metadata:nested_list_content_metadata(block_metadata)
          { ListEntry { start, body_offset: start, metadata: Some(Box::new(metadata)), kind: ListKind::Description } }

        rule description_ordinary_child_kind(offset: usize, own: bool) -> ListKind<'input>
        = scope:list_item_scope(offset) kind:(
            parent_is_some(scope.unordered) &at_nested_unordered_marker(offset, scope.unordered.unwrap_or_default())
            { ListKind::Unordered(OrdinaryListKind { parent_other: scope.ordered, parent_same: scope.unordered, allow_continuation: false, has_own_metadata: own }) }
            / parent_is_none(scope.unordered) &(whitespace()* unordered_list_marker() whitespace())
            { ListKind::Unordered(OrdinaryListKind { parent_other: scope.ordered, parent_same: None, allow_continuation: true, has_own_metadata: own }) }
            / parent_is_some(scope.ordered) &at_nested_ordered_marker(offset, scope.ordered.unwrap_or_default())
            { ListKind::Ordered(OrdinaryListKind { parent_other: scope.unordered, parent_same: scope.ordered, allow_continuation: false, has_own_metadata: own }) }
            / parent_is_none(scope.ordered) &(whitespace()* ordered_list_marker() whitespace())
            { ListKind::Ordered(OrdinaryListKind { parent_other: scope.unordered, parent_same: None, allow_continuation: true, has_own_metadata: own }) }
        ) { kind }

        rule nested_definition(offset: usize)
        = description_list_ahead(offset) &description_list_term_source()

        // A blank before an anchor closes an ordinary or callout list.
        // Two blanks also close the outer definition. Without an anchor
        // the delimiter alone decides the nesting level.
        rule description_auto_entry_with_metadata(offset: usize, block_metadata: &BlockParsingMetadata<'input>, blanks: usize) -> ListEntry<'input>
        = &((attribute_or_anchor_line_match() eol()*)+ !at_ordinary_parent_item(offset)
            (at_list_item_start() / !at_callout_parent_item(offset) at_callout_list_item()
             / asciidoctor_mode() (list_continuation_allowed(blanks == 0)
                / list_continuation_allowed(blanks == 1) !ordinary_ancestor(offset) !callout_parent(offset))
               nested_definition(offset)))
          start:position!() metadata:parsed_nested_list_metadata(offset, block_metadata.parent_section_level)
          kind:(
              &at_callout_list_item() structural_block_boundaries(&metadata) { ListKind::Callout }
              / kind:description_ordinary_child_kind(offset, true) { kind }
              / nested_definition(offset) { ListKind::Description }
          ) body_offset:position!()
        { ListEntry { start, body_offset, metadata: Some(Box::new(metadata)), kind } }

        // A blank before a plus returns prose to the parent. An indented
        // paragraph immediately after the plus still belongs to the child.
        rule indented_continuation_gap()
        = eol()+ &("+" whitespace()* eol() eol()? &whitespace() !attached_list_marker() !at_callout_list_item())

        rule earlier_continuation_gap(offset: usize, definition: bool)
        = eol()+ &"+" pos:position!() scope:list_item_scope(offset) levels:({?
              let levels = scope.ancestor_count(state, offset);
              (levels > 0 && (definition || !scope.callout || scope.continuation == Continuation::AfterChild))
                  .then_some(levels).ok_or("no enclosing list")
          })
          &(list_continuation_line() #{|input, start| {
            if scope.earlier_continuation == Some(pos + offset)
                || ListItemScope::has_later_continuations(input[start..].lines(), levels, state, offset)
            {
                peg::RuleResult::Matched(start, ())
            } else {
                peg::RuleResult::Failed
            }
          }})

        pub(in crate::grammar::document) rule continuation_probe(offset: usize) -> SourceLine<'input>
        = (&list_block_delimiter() / !parent_list_item(offset) !at_list_separator_content()) line:source_line() { line }

        rule description_continuation_gap(offset: usize)
        = !eol() / indented_continuation_gap() / earlier_continuation_gap(offset, true)
        / eol()+ &("+" eol() !parent_list_item(offset) attached_list_marker())
        / !ordinary_parent(offset) !callout_parent(offset) eol()+

        rule definition_attachment_metadata(offset: usize)
        = eol()* &(lines:$(list_attribute_line()+) (eol()+ &attached_list_marker())?
              !parent_list_item(offset) verbatim_child_marker(lines))
        / pos:position!() &"[" ({? (state.list_boundary == Some(ListBoundary::Indented(pos + offset))
              && !state.description_list_scope.is_some_and(|scope| scope.in_indented_item))
              .then_some(()).ok_or("no indented definition") })
          &(continued_metadata(offset) / adjacent_list_attributes() !eol() !list_continuation_line()
              !list_block_delimiter() !attached_list_marker() !at_callout_list_item() [_])

        // After a blank returns a block from an ordinary child to a
        // definition, the next plus starts a paragraph as literal text.
        rule description_continuation_prefix(offset: usize) -> AttachmentStart
        = eol() &"+" pos:position!() ({? (state.list_boundary == Some(ListBoundary::Returned(pos + offset)))
            .then_some(()).ok_or("no returned definition") })
          returned_plus_ahead(offset, AttachmentStart::Adjacent) { AttachmentStart::Adjacent }
        / start:position!() !returned_definition_metadata(offset) description_continuation_gap(offset)
          !sibling_description_after_comment(offset, false)
          !interrupted_definition_attachment(offset)
          plus:position!() prefix:(
            "+" eol() &"[" ({? (plus > start && state.description_list_scope.is_some_and(|scope| scope.after_ordinary_child))
                .then_some(()).ok_or("no ordinary child") })
            returned_plus_ahead(offset, AttachmentStart::Returned) { AttachmentStart::Returned }
            / continuation_marker(offset)
          ) {
            if let Some(scope) = &mut state.description_list_scope && scope.after_ordinary_child {
                scope.after_ordinary_child = false;
                if plus > start { AttachmentStart::Returned } else { prefix }
            } else {
                prefix
            }
          }
        / (indented_child_fence(offset) / indented_setext_in_list(offset)) { AttachmentStart::Marker }

        // A nested list cannot consume further continuations of its parent.
        rule description_list_explicit_continuation(offset: usize, block_metadata: &BlockParsingMetadata<'input>, delimiter: &'input str) -> Result<Vec<Block<'input>>, Error>
        = continuations:(
            prefix:description_continuation_prefix(offset)
            block:block_in_continuation(offset, block_metadata.parent_section_level, Some(ListMarker::Description(delimiter)), prefix)
            { block }
          )+
        {
            tracing::debug!(count = continuations.len(), "Description list explicit continuation blocks");
            Ok(continuations.into_iter().filter_map(Result::ok).collect())
        }

        // Immediate continuations belong to the most recent item.
        rule list_explicit_continuation_immediate(offset: usize, block_metadata: &BlockParsingMetadata<'input>, parent_marker: Option<ListMarker<'input>>) -> Result<Block<'input>, Error>
        = prefix:list_continuation_immediate_prefix(offset)
          block:block_in_continuation(offset, block_metadata.parent_section_level, parent_marker, prefix)
        {
            tracing::debug!("List immediate continuation block");
            block
        }

        // A blank before a plus can return from a child list. A paragraph
        // attached there stops at a new child marker in Asciidoctor mode.
        rule list_attachments(offset: usize, metadata: &BlockParsingMetadata<'input>,
            marker: ListMarker<'input>, other: Option<&'input str>, nested: bool,
            allow_ancestor: bool) -> Vec<Result<Block<'input>, Error>>
        = after_child:({ Cell::new(nested) })
          blocks:(!at_list_separator(offset) block:(
              list_explicit_continuation_immediate(offset, metadata, Some(marker))
              / list_continuation_allowed(allow_ancestor)
                prefix:list_continuation_ancestor_prefix(offset, after_child.get())
                block:block_in_continuation(offset, metadata.parent_section_level, Some(marker), prefix)
                { block }
              / !separate_list_metadata() entry:(
                  value:({? if let ListMarker::Unordered(value) = marker { Ok(value) } else { Err("unordered list") } })
                  entry:unordered_child_after_principal(offset, metadata, value, other) { entry }
                  / value:({? if let ListMarker::Ordered(value) = marker { Ok(value) } else { Err("ordered list") } })
                  entry:ordered_child_after_principal(offset, metadata, value, other) { entry }
                  / ({? matches!(marker, ListMarker::Callout).then_some(()).ok_or("callout") })
                  entry:callout_child_after_principal(offset, metadata) { entry }
                ) list:native_list_entry(offset, &entry, metadata) { list }
          ) {
              after_child.set(block.as_ref().is_ok_and(is_list));
              block
          })* { blocks }

        rule list_continuation_line()
        = "+" whitespace()* (eol() / ![_])

        // A blank line separates active markers. Adjacent markers instead
        // leave one literal plus at the start of the paragraph.
        rule active_continuation()
        = "+" whitespace()* eol() (eol() list_continuation_line())*

        // The first plus attaches the paragraph. Of the consecutive
        // markers that follow it, only the last one becomes text.
        rule repeated_continuations()
        = ("+" eol() &list_continuation_line())*

        // The enclosing item can already have retained the literal plus.
        // Pass a single continuation to the child in that case.
        rule item_continuation(offset: usize)
        = (&("+" eol() list_continuation_line()) pos:position!() scope:list_item_scope(offset)
          ({? (scope.frozen_ancestor || scope.continuation == Continuation::Repeated
              && state.list_boundary == Some(ListBoundary::Folded(pos + offset)))
              .then_some(()).ok_or("no previous literal plus") })
          repeated_continuations())? active_continuation()

        // A detached plus returns prose to the item whose continuation
        // was frozen. Indented text and child markers stay in the child.
        rule detached_parent_plus(offset: usize)
        = "+" eol() &(eol() list_continuation_line() !whitespace() !attached_list_marker())
          scope:list_item_scope(offset) {?
            scope.frozen_ancestor.then_some(()).ok_or("active parent")
          }

        rule indented_target(offset: usize)
        = list_continuation_metadata()? (list_block_delimiter() / at_list_item_start() / at_callout_list_item()
            / !at_description_parent_item(offset) check_line_is_description_list(offset))

        // An indented continuation collects all adjacent lines up to a blank
        // or another plus. Even an enclosing marker starts a child there.
        // Otherwise only metadata with a target can attach another paragraph.
        rule paragraph_attachment(offset: usize)
        = initial_list_title(offset)
        / pos:position!() &"[" ({? (state.list_boundary == Some(ListBoundary::FirstLine(pos + offset)))
              .then_some(()).ok_or("not the first line") })
          styled_item_paragraph(offset)
        / pos:position!() ({? (state.list_boundary == Some(ListBoundary::Indented(pos + offset)))
              .then_some(()).ok_or("no indented paragraph") })
          indented_target(offset)
        / pos:position!() ({? (state.list_boundary == Some(ListBoundary::IndentedChild(pos + offset)))
              .then_some(()).ok_or("no indented child") })
          scope:list_item_scope(offset) (
            outside_indented_list(scope)
            / styled_item_paragraph(offset)
            / list_block_delimiter() {? scope.indented.is_none().then_some(()).ok_or("return fence to parent") }
          )
        / pos:position!() &("[" / "." / "//") ({? (matches!(state.list_boundary, Some(ListBoundary::Folded(next) | ListBoundary::Attached(next) | ListBoundary::Indented(next) | ListBoundary::Returned(next)) if next == pos + offset)
            || CalloutListScope::at(state, offset).is_some() && state.list_boundary == Some(ListBoundary::FirstLine(pos + offset)))
            .then_some(()).ok_or("no adjacent paragraph") })
          !interrupted_definition_metadata(offset) comment_line()*
          lines:$(list_continuation_metadata()) (eol()+ &(whitespace() / attached_list_marker())
              / eol() {? (state.list_boundary == Some(ListBoundary::Returned(pos + offset)))
                   .then_some(()).ok_or("no returned paragraph") })?
          !eol() !list_block_delimiter()
          !(list_continuation_metadata() (list_continuation_line() / list_block_delimiter() / eol() / ![_]))
          // A delimiter after attached text opens a block. Other Setext
          // underlines can start a section following the list.
          (({? (state.list_boundary != Some(ListBoundary::Attached(pos + offset)))
              .then_some(()).ok_or("separate attachment") }) / !setext_section_match(offset, None)
            / &(setext_title_text() eol() list_block_delimiter())
            / {? paragraph_style(state.options.compatibility_mode, list_paragraph_style(state, lines).as_deref())
                .then_some(()).ok_or("section after attachment") })
          !parent_list_item(offset) !list_continuation_line() &[_]
          (!description_parent(offset) (!attached_list_marker() !at_callout_list_item()
              / {? lines.lines().any(|line| line.starts_with('.')).then_some(()).ok_or("child list") })
            / verbatim_child_marker(lines))

        rule verbatim_child_marker(lines: &str)
        = &(attached_list_marker() / at_callout_list_item()) {?
            style_overrides_block_form(state.options.compatibility_mode, list_paragraph_style(state, lines).as_deref())
                .then_some(()).ok_or("child list")
          }

        // Indented paragraphs and ordinary child lists can cross several
        // blank lines. Two blank lines detach a callout or a separate block.
        rule continuation_marker(offset: usize) -> AttachmentStart
        = &"+" pos:position!()
          // A blank line ends the effect of the previous verbatim paragraph.
          allow_child:(&("+" whitespace()* eol() !eol() !list_continuation_line())
              { state.list_boundary == Some(ListBoundary::Verbatim(pos + offset)) }
            / &("+" eol() list_continuation_line()) scope:list_item_scope(offset)
              { scope.continuation == Continuation::Repeated }
            / { false })
          !detached_parent_plus(offset) item_continuation(offset) !detached_after_repeated_plus(offset)
          !detached_heading_style(offset)
          (eol()+ &(whitespace() / !parent_list_item(offset) attached_list_marker())
              / eol() &(block_metadata_line_match() / list_block_delimiter() / ['>' | '"']
                  / !parent_list_item(offset) at_callout_list_item())
              !(list_continuation_metadata() eol()* list_continuation_line())
              // A spaced em dash includes the preceding newline in its span.
              / eol() !eol() !"-- " !list_continuation_line() !comment_line() !list_continuation_metadata()
                !parent_list_item(offset) !at_list_item_start() !at_callout_list_item() &[_])?
          !dropped_list_continuation(offset) repeated_continuations()
          { if allow_child { AttachmentStart::AllowChild } else { AttachmentStart::Marker } }

        rule list_continuation_immediate_prefix(offset: usize) -> AttachmentStart
        = !(eol() (callout_parent_attachment(offset) / callout_definition_attachment(offset)))
          prefix:immediate_attachment(offset) { prefix }

        rule immediate_attachment(offset: usize) -> AttachmentStart
        = (adjacent_list_gap(offset) / eol() pos:position!() {?
              matches!(state.list_boundary, Some(ListBoundary::AfterBlank(next) | ListBoundary::Returned(next)) if next == pos + offset)
                  .then_some(()).ok_or("no returned continuation")
          }) returned_plus_ahead(offset, AttachmentStart::Adjacent) { AttachmentStart::Adjacent }
        / eol() pos:position!() eol()+ &whitespace() !attached_list_marker() !at_callout_list_item() {?
            match state.list_boundary {
                Some(ListBoundary::Returned(next)) if next == pos + offset => Ok(AttachmentStart::AllowChild),
                Some(ListBoundary::Folded(next) | ListBoundary::Indented(next)) if next == pos + offset => Ok(AttachmentStart::Adjacent),
                _ => Err("no folded paragraph"),
            }
          }
        / (at_line_start(offset) / eol()) (indented_continuation_gap() / earlier_continuation_gap(offset, false) / comment_line()*)
          prefix:continuation_marker(offset) { prefix }
        / eol() pos:position!() ({? (state.list_boundary == Some(ListBoundary::PendingAttachment(pos + offset)))
              .then_some(()).ok_or("no pending attachment") })
          eol()? !eol() !parent_list_item(offset) !list_continuation_line() &[_] { AttachmentStart::Marker }
        / eol() pos:position!() &"//" ({? (state.list_boundary == Some(ListBoundary::Indented(pos + offset)))
              .then_some(()).ok_or("no indented continuation") })
          comment_line()+ &indented_target(offset) {
              state.list_boundary = Some(ListBoundary::Indented(span_end + offset));
              AttachmentStart::Adjacent
          }
        / eol()+ &paragraph_attachment(offset) { AttachmentStart::Adjacent }
        / eol() scope:list_item_scope(offset) ({? scope.indented.is_none().then_some(()).ok_or("return to parent") })
          indented_child_fence(offset) {
              state.list_boundary = Some(ListBoundary::IndentedChild(span_end + offset));
              AttachmentStart::Adjacent
          }
        / adjacent_list_gap(offset) &(continuation_attribute_lines(offset) "+") &attributes_before_continuation(offset) { AttachmentStart::Adjacent }
        / adjacent_list_gap(offset) &(adjacent_list_attributes() eol()+ "+" eol() comment_line()*
              (attached_list_marker() / whitespace() / list_continuation_line()))
          &attributes_before_continuation(offset) { AttachmentStart::Adjacent }
        / eol() indented_setext_in_list(offset) { AttachmentStart::Adjacent }
        / returned_description_prefix(offset) { AttachmentStart::Marker }

        // The child has consumed the plus and the comment. The parent
        // reads the remaining metadata with the block that follows it.
        rule returned_description_prefix(offset: usize)
        = start:position!() eol() &"[" ({?
            (state.returned_description == Some(start + offset))
                .then_some(()).ok_or("no returned description list")
          }) &(block_metadata_sequence_match() nested_definition(offset) / continuation_before_heading(offset))

        // Keep an apparent Setext section in the item's literal text.
        // Ordinary indented paragraphs follow the usual block rules.
        rule indented_setext_in_list(offset: usize)
        = asciidoctor_mode() eol()+ &whitespace() !attached_list_marker()
          &setext_section_match(offset, None)

        // Test the next marker or heading after leaving the child's scope.
        rule returned_list_metadata(offset: usize)
        = eol() eol()+ list_continuation_line()
          &(returned_continuation_target(offset)
            / eol() continuation_metadata_item()+ eol()* (at_list_item_start() / at_callout_list_item()))
          scope:list_item_scope(offset) {?
            (scope.ancestor_count(state, offset) > 0).then_some(()).ok_or("no parent list")
          }

        rule list_continuation_ancestor_prefix(offset: usize, after_child: bool) -> AttachmentStart
        = !returned_list_metadata(offset) (at_line_start(offset) / eol()) eol()+
          !(description_parent(offset) "+" whitespace()* eol() !whitespace() !attached_list_marker()) (
              // A second plus after the parent's attributes is paragraph
              // text, even when a line comment separates the next fence.
              ({? after_child.then_some(()).ok_or("no child list") })
                "+" eol() &"[" returned_plus_ahead(offset, AttachmentStart::AllowChild)
              / continuation_marker(offset)
          ) {
            if after_child { AttachmentStart::AllowChild } else { AttachmentStart::Marker }
          }
        / adjacent_list_gap(offset) &attributes_before_continuation(offset) scope:list_item_scope(offset)
          discarded:(discard_child_attributes(scope.continuation) continuation_attribute_lines(offset) eol()* "+" eol() eol()?)?
          { if discarded.is_some() { AttachmentStart::Marker } else { AttachmentStart::Adjacent } }

        // Metadata that belongs to a child cannot style a block attached to
        // its parent. Leave the metadata after the plus for the block.
        rule discard_child_attributes(context: Continuation)
        = {? matches!(context, Continuation::AfterChild | Continuation::AfterCallout)
            .then_some(()).ok_or("metadata belongs to this item") }

        // A child marker can start verbatim text after returning to a
        // parent. Leave the style and marker together for that parent.
        rule returned_verbatim_marker(offset: usize)
        = eol() eol()+ list_continuation_line() &"[" scope:list_item_scope(offset)
          ({? (scope.ancestor_count(state, offset) > 0).then_some(()).ok_or("no enclosing list") })
          lines:$(list_attribute_line()+) eol()*
          (list_continuation_line() list_attribute_line()*)? verbatim_child_marker(lines)

        rule parent_item_continuation(offset: usize)
        = detached_definition_block(offset)
        / eol() detached_parent_plus(offset)
        / adjacent_list_gap(offset) continuation_attribute_lines(offset) eol()*
          active_continuation() dropped_attribute_continuation(offset)
        // The parent needs both markers to decide whether the second is text.
        / !(eol() returns_to_parent(offset) list_continuation_metadata() eol()* list_continuation_line())
          !returned_verbatim_marker(offset) !returned_list_metadata(offset)
          (eol()+ / at_line_start(offset)) !returns_to_definition(offset) item_continuation(offset)
          !detached_heading_style(offset) dropped_list_continuation(offset)

        // Without preceding attributes, the comment itself is an attachment.
        rule dropped_attribute_continuation(offset: usize)
        = eol()? comment_line()+ list_continuation_line() detached_list_block()
        / eol()? comment_line()+ eol()* list_continuation_line() comment_line()+ eol()* ![_]
        / eol()? comment_line()+ !returns_to_parent(offset) eol()* list_continuation_line()
          adjacent_list_attributes()? &parent_list_item(offset)
        / eol()? comment_line()+ eol()* list_continuation_line() &parent_list_item(offset)
        / eol()? comment_line()+ &(eol()+ list_continuation_line())
        / eol()? (list_attribute_line() eol()?)* comment_line()+ adjacent_list_attributes()?
          !(eol()+ (list_continuation_line() / !parent_list_item(offset) attached_list_marker()))
          &(parent_list_item(offset) / eol() / ![_])
        / dropped_list_continuation(offset)

        // A second consecutive plus disables later continuations in this
        // item. Only a child list or indented text can cross a blank line.
        rule repeated_list_scope(offset: usize)
        = scope:list_item_scope(offset) {?
            (scope.frozen_ancestor || scope.continuation == Continuation::Repeated).then_some(()).ok_or("active continuation")
          }

        rule detached_after_repeated_plus(offset: usize)
        = repeated_list_scope(offset)
          &(list_block_delimiter() / eol()+ !whitespace() !attached_list_marker() !list_continuation_line())

        // Metadata has no target when the next item starts or a line comment
        // uses up the continuation before a delimited block.
        rule dropped_list_continuation(offset: usize)
        = detached_after_repeated_plus(offset)
        / &"[" repeated_list_scope(offset) outer_definition(offset) &(adjacent_list_attributes() list_block_delimiter())
        / &"[" repeated_list_scope(offset) adjacent_list_attributes() &list_block_delimiter()
        / eol() !detached_list_boundary(offset) continuation_metadata_item()+ eol()* &at_ordinary_parent_item(offset)
        / &(eol()+ at_ordinary_parent_item(offset))
        / eol()+ adjacent_list_attributes()? &at_description_parent_item(offset)
        / unused_repeated_continuation(offset)
        / metadata_before_plus()+ (unused_repeated_continuation(offset)
              / eol()* comment_line()* &(parent_list_item(offset) / trailing_block_metadata_match() / ![_]))
        / (metadata_before_plus() eol()*)* dropped_continuation_metadata() &parent_list_item(offset)
        / adjacent_list_attributes() &(eol() eol() eol()* !attached_list_marker()
            !(asciidoctor_mode() &alternate_list_marker() setext_section_match(offset, None)))
        / eol()? detached_list_block()

        rule unused_repeated_continuation(offset: usize)
        = list_continuation_line()+ &(parent_list_item(offset) / list_block_delimiter() / ![_]
              / eol()+ scope:list_item_scope(offset)
                ({? (scope.continuation != Continuation::Embedded).then_some(()).ok_or("embedded list") })
                !(list_continuation_line() / !parent_list_item(offset) attached_list_marker()
                    / description_parent(offset) adjacent_list_attributes() at_list_item_start()
                    / whitespace() !at_list_item_start()))

        rule parent_list_item(offset: usize)
        = at_description_parent_item(offset)
        / at_ordinary_parent_item(offset)
        / at_callout_parent_item(offset)

        rule metadata_before_plus()
        = ((attribute_or_anchor_line_match() / title_line_match()) eol()*)+ list_continuation_line()

        rule metadata_before_comment()
        = metadata_before_plus()* ((attribute_or_anchor_line_match() / title_line_match()) eol()*)*

        rule detached_list_block()
        = &['[' | '.' | '/'] metadata_before_comment()
          comment_line()+ (attribute_or_anchor_line_match() / title_line_match() / comment_line())*
          &(eol()* list_block_delimiter())

        // Block metadata, and comments around it, with no block to apply to.
        rule dropped_continuation_metadata()
        = ((metadata_comment_match() eol()*)* block_metadata_line_match() eol()*
            ((block_metadata_line_match() / metadata_comment_match()) eol()*)*)?

        // Asciidoctor drops a continuation with no attachable block, including one
        // followed only by unused metadata. Leave that metadata for the block sequence
        // so any document-attribute events are retained.
        rule dangling_item_attributes(offset: usize)
        = adjacent_list_gap(offset) continuation_attribute_lines(offset) dangling_plus(offset)

        rule unused_continuation_attributes(offset: usize)
        = comment_line()* adjacent_list_attributes() list_continuation_line()? &parent_list_item(offset)

        rule continuation_metadata_item() -> HeadingMetadata<'input>
        = entry:block_metadata_line_match() eol()?
          (comment_line() / comment_block_match() eol()?)* { entry }

        // A single blank after the plus still attaches the paragraph.
        // Apparent headings are text unless the final style requests a
        // discrete heading. A block delimiter still ends the paragraph.
        // Anchors alone cannot specify a discrete style.
        rule continuation_before_heading(offset: usize)
        = &(anchor_line_match()+ atx_heading_prefix())
        / &['[' | '.'] &(metadata:continuation_metadata_item()+
            (eol()+ &(at_list_item_start() / at_callout_list_item() / alternate_list_marker()
                / check_line_is_description_list(offset)))?
            ( atx_heading_prefix() !discrete_heading_style(&metadata)
              / start:position!() title:setext_title_text() eol()
                (&((listing_delimiter() / example_delimiter() / pass_delimiter() / "--") (eol() / ![_]))
                 / !discrete_heading_style(&metadata))
                setext_section_base(title, offset + start, Some(&metadata))
          ))

        // A child can reuse its delimiter when a continuation returns
        // to the outer definition. Only the root delimiter would start
        // another item in that definition.
        rule definition_child_after_comment(offset: usize)
        = outer_definition(offset)
          anchor:&(definition_comment_group() (attribute_or_anchor_line_match()+ eol()+ / eol())
              anchor:position!() attribute_or_anchor_line_match() (eol()* attribute_or_anchor_line_match())*
              (eol()+ !at_callout_list_item())? (
                  at_callout_list_item()
                  / at_list_item_start()
                  / !at_description_scope_item(offset, state.description_list_scope.map(DescriptionListScope::root))
                    check_line_is_description_list(offset)
              ) { anchor })
          resume_at(anchor - "\n\n".len())

        rule metadata_before_list(offset: usize)
        = continuation_metadata_item()+ eol()* (at_list_item_start() / at_callout_list_item()
            / check_line_is_description_list(offset))
        / definition_child_after_comment(offset)

        rule next_list_marker(offset: usize)
        = at_list_item_start() / !at_callout_parent_item(offset) at_callout_list_item()
          / check_line_is_description_list(offset)

        rule commented_list_metadata()
        = (block_metadata_line_match() eol()?)+ (comment_line() / comment_block_match() eol()?)+

        // Once a list attribute appears, a title, entry or comment
        // ends the group and leaves the attributes for the next block.
        rule definition_comment_group()
        = commented_list_metadata()
          (&[':' | '.'] block_metadata_line_match() / comment_line() / comment_block_match() eol()?)*

        rule metadata_before_comment_gap()
        = commented_list_metadata()
          (block_metadata_line_match() / comment_line() / comment_block_match() eol()?)* eol()+
          (metadata_comment_match() eol()*)*

        // A comment ends the continuation. After a blank, the next
        // item's attributes belong to a separate list. Discard entries
        // inside the abandoned continuation along with its block metadata.
        rule detached_list_after_comment(offset: usize)
        = (ordinary_ancestor(offset) / callout_parent(offset)) !outer_definition(offset)
          metadata_before_comment_gap() &((attribute_or_anchor_line_match() (eol() / metadata_comment_match())*)+
            (at_callout_list_item() / next_list_marker(offset)))
        / callout_parent(offset) outer_definition(offset) definition_comment_group() (
            eol() eol()+ &((attribute_or_anchor_line_match() eol()*)+ comment_line()* at_callout_list_item())
            / eol()? attribute_or_anchor_line_match()+ eol()+ &at_callout_list_item()
            / eol()* &((attribute_or_anchor_line_match() eol()*)+
                (metadata_comment_match() / &[':' | '.'] block_metadata_line_match()) eol()*
                ((block_metadata_line_match() / metadata_comment_match()) eol()*)* at_callout_list_item())
          )
        / outer_definition(offset) definition_comment_group()
          &(attribute_or_anchor_line_match()* eol() (attribute_or_anchor_line_match() eol()*)+
              at_description_parent_item(offset))
        / outer_definition(offset) !definition_child_after_comment(offset) commented_list_metadata() (
            eol()+ &(attribute_or_anchor_line_match()+ comment_line()* next_list_marker(offset))
            / &(attribute_or_anchor_line_match()+
                (at_description_parent_item(offset)
                 / comment_line()+ ((block_metadata_line_match() / metadata_comment_match()) eol()*)*
                   next_list_marker(offset)))
          )

        // The first blank after the plus or a metadata line still
        // permits attachment. A second blank leaves the next anchor
        // outside the list. A comment ends the continuation. Metadata
        // before the next delimited comment belongs to that comment.
        rule detached_list_boundary(offset: usize) -> usize
        = (block_metadata_line_match() eol()?)* end:(
            empty_list_separator()? end:&((comment_line() / comment_block_match() eol())
              (comment_line() / (!outer_definition(offset) / &[':' | '.']) comment_metadata_line())*
              comment_block_match() eol()* (metadata_comment_match() eol()*)* end:position!()
              (block_metadata_line_match() (eol() / metadata_comment_match())*)*
              (at_callout_list_item() / next_list_marker(offset) / heading_match(offset, None)) { end }) { end }
            / eol()+ end:&((metadata_comment_match() eol()*)* end:position!()
                (attribute_or_anchor_line_match() (eol() / metadata_comment_match())*)+
                (at_callout_list_item() / next_list_marker(offset)) { end }) { end }
          ) { end }

        rule comment_metadata_line()
        = block_metadata_line_match() eol()? / empty_list_separator()

        // Leave both comments in the document. Discard only the metadata
        // between them, before it can affect the next heading or list.
        rule detached_comment_metadata(offset: usize)
        = &['[' | '.' | ':'] start:position!()
          ({? (state.detached_list_metadata.between_comments && state.detached_list_metadata.range.contains(&(start + offset)))
              .then_some(()).ok_or("detached metadata") })
          comment_metadata_line()+ end:position!() &metadata_comment_match()
          {? (end + offset < state.detached_list_metadata.range.end).then_some(()).ok_or("detached comment") }

        // Both modes can attach an ATX heading as text after one blank.
        // Check for a comment that ends the attachment in either mode.
        rule detached_continuation_gap()
        = eol() (asciidoctor_mode() / &atx_heading_match())

        // Drop the abandoned continuation before a list. A detached
        // heading keeps standalone entries for the block sequence.
        rule detached_heading_style(offset: usize) -> DetachedListMetadata
        = (detached_continuation_gap() / asciidoctor_mode()) start:position!() end:detached_list_boundary(offset)
          { DetachedListMetadata { range: start + offset..end + offset, between_comments: true } }
        / (detached_continuation_gap()
            / eol()? &(detached_definition_metadata(offset) heading_match(offset, None)))
          start:position!() end:(
            ((ordinary_ancestor(offset) / callout_parent(offset) nested_description_scope(offset))
              definition_child_after_comment(offset)
              / detached_list_after_comment(offset)) end:position!() { end }
            / !definition_child_after_comment(offset) end:detached_metadata_end(offset) { end }
          ) { DetachedListMetadata { range: start + offset..end + offset, between_comments: false } }

        // In an outer definition a comment ends the continuation.
        // Entries on either side precede the next block's attributes.
        rule detached_definition_metadata(offset: usize)
        = outer_definition(offset) commented_list_metadata()
          (&[':' | '.'] continuation_metadata_item())*
          &description_metadata_boundary(offset)

        rule detached_metadata_end(offset: usize) -> usize
        = end:&(
            detached_definition_metadata(offset) end:position!() { end }
            // A comment ends the continuation. Later metadata before
            // the first blank cannot attach another block to the item.
            / metadata_before_comment_gap()
              end:position!()
              &( ( &media_block_ahead_true() / &toc_block_ahead() / !discrete_setext_block() )
                 heading_match(offset, None) )
              { end }
            / metadata:continuation_metadata_item()+ eol()+
              comments:$((metadata_comment_match() eol()*)*)
              end:position!()
              &setext_section_match(offset, None)
              ( &media_block_ahead_true() / &toc_block_ahead()
                / discrete_heading_style(&metadata)
                  ( !discrete_setext_block() / {? (!comments.is_empty()).then_some(()).ok_or("list marker") } ) )
              { end }
          )
          detached_attributes(end) { end }
        / (metadata_before_comment_gap() / continuation_metadata_item()+ eol()+ (metadata_comment_match() eol()*)*)
          !at_callout_parent_item(offset) at_callout_list_item() end:position!() { end }

        // A description list can absorb bracketed attributes before a
        // nested item. A sibling marker, or an intervening comment,
        // entry or title, leaves those attributes on the next block.
        rule description_metadata_boundary(offset: usize)
        = (attribute_or_anchor_line_match() eol()*)+
          ( at_description_parent_item(offset)
            / !(at_list_item_start() / alternate_list_marker() / at_callout_list_item()
                / check_line_is_description_list(offset)) heading_match(offset, None)
            / ((metadata_comment_match() / block_metadata_line_match()) eol()*)+
              (at_list_item_start() / check_line_is_description_list(offset)
                / !at_callout_parent_item(offset) at_callout_list_item()
                / heading_match(offset, None)) )

        rule detached_attributes(end: usize)
        = (![':'] here:position!() continuation_metadata_item()
           {? (here < end).then_some(()).ok_or("block attributes") })*

        rule detached_metadata_after_entry(start: usize, offset: usize)
        = ({? state.detached_list_metadata.range.contains(&start).then_some(()).ok_or("standalone entry") })
          eol() (comment_line() / comment_block_match() eol()?)*
          detached_attributes(state.detached_list_metadata.range.end - offset)

        rule detached_heading_continuation(offset: usize)
        = "+" whitespace()* eol() detached:detached_heading_style(offset)
          { state.detached_list_metadata = detached; }

        rule dangling_plus(offset: usize)
        = (list_continuation_line() eol() &list_continuation_line())* (
              detached_heading_continuation(offset)
              / "+" whitespace()* eol() eol() asciidoctor_mode() continuation_metadata_item()+ eol()* &at_ordinary_parent_item(offset)
              / "+" whitespace()* eol() eol() unused_continuation_attributes(offset)
              / "+" whitespace()* eol()? !(eol() comment_line()+ (parent_list_item(offset) / eol()* list_continuation_line()))
                !(eol() detached_list_block())
                &(eol() / ![_] / trailing_block_metadata_match() / comment_line()+ ![_])
          )

        rule callout_definition_attachment(offset: usize)
        = &"+" description_parent(offset) scope:list_item_scope(offset)
          ({? (scope.callout && scope.continuation == Continuation::Direct).then_some(()).ok_or("not a direct callout") })
          "+" whitespace()* eol() eol() !(asciidoctor_mode() detached_list_after_comment(offset))
          !eol() !whitespace() !attached_list_marker() !at_callout_list_item() !list_continuation_line() &[_]

        // A callout inside an ordinary list can return its continuation
        // across a blank line. The callout keeps the preceding attributes.
        rule callout_parent_attachment(offset: usize)
        = &("+" / "[") !description_parent(offset) scope:list_item_scope(offset)
          ({? (scope.callout && scope.continuation == Continuation::Direct
              && (scope.ordered.is_some() || scope.unordered.is_some()))
              .then_some(()).ok_or("no enclosing list") })
          adjacent_list_attributes()? "+" whitespace()* eol()
          &(eol() !eol() !whitespace() !attached_list_marker() !at_callout_list_item()
              !list_continuation_line() !comment_line() [_])

        rule list_dangling_continuation(offset: usize)
        = eol() callout_parent_attachment(offset)
          { state.list_boundary = Some(ListBoundary::PendingAttachment(span_end + offset + 1)); }
        / !returned_list_metadata(offset) !(eol() callout_definition_attachment(offset))
          (adjacent_list_gap(offset) continuation_attribute_lines(offset) / eol()) eol()*
          !returns_to_definition(offset) dangling_plus(offset)
        {
            tracing::debug!("Dropped dangling list continuation marker");
        }

        // A quote inferred from paragraph text must not replace an explicit
        // paragraph style, especially a comment that suppresses the text.
        rule implicit_quote(metadata: &BlockParsingMetadata<'input>)
        = &(">" / "\"")
          {? (!paragraph_style(state.options.compatibility_mode, metadata.metadata.style.as_deref()))
              .then_some(()).ok_or("explicit paragraph style") }

        rule standalone_quote_params(start: usize, offset: usize, metadata: &BlockParsingMetadata<'input>) -> QuoteParams<'input>
        = implicit_quote(metadata) params:(
            quoted_paragraph_params(start, offset, ParagraphEnd::Normal)
            / lines:markdown_blockquote_lines(offset, ParagraphEnd::Normal) eol()?
              { QuoteParams::markdown(start, span_end, offset, lines) }
          ) { params }

        // The list needs the newline before a continuation to select its owner.
        // Adjacent line comments do not count as blank lines.
        rule attached_quote_params(start: usize, offset: usize, metadata: &BlockParsingMetadata<'input>, boundary: ParagraphEnd<'input>) -> QuoteParams<'input>
        = implicit_quote(metadata) params:(
            quoted_paragraph_params(start, offset, boundary)
            / lines:markdown_blockquote_lines(offset, boundary)
              { QuoteParams::markdown(start, span_end, offset, lines) }
          ) ((eol() comment())+ &(eol() (list_continuation_line() / list_attribute_line()
              / eol()+ (at_list_item_start() / at_callout_list_item()))))?
          { params }

        // Parse a quoted paragraph: "content" followed by `-- attribution[, citation]`
        //
        // This matches the AsciiDoc shorthand syntax for blockquotes:
        // ```
        // "I hold it that a little rebellion now and then is a good thing."
        // -- Thomas Jefferson, Papers of Thomas Jefferson
        // ```
        rule quoted_paragraph_params(start: usize, offset: usize, boundary: ParagraphEnd<'input>) -> QuoteParams<'input>
        = content_start:position!()
          "\"" content:$((!"\"" [_])+) "\"" eol()
          comment_line()* "-- " attr_start:position!() attribution_line:$([^'\n']+)
          !(eol() quote_continuation(offset, boundary))
        {
            QuoteParams {
                start, end: span_end, offset,
                source: QuoteSource::Shorthand { content, content_start },
                attribution: Some(QuoteAttribution::from_line(attribution_line, attr_start)),
            }
        }

        rule markdown_blockquote_lines(offset: usize, boundary: ParagraphEnd<'input>) -> Vec<(usize, &'input str)>
        = &("> " / ">" &(eol() / ![_]))
          lines:(
            comment_line()*
            line:(
                "> " pos:position!() content:$([^'\n']*) { (pos, content) }
                / ">" pos:position!() &(eol() / ![_]) { (pos, "") }
                / !quote_line_boundary(offset, boundary)
                  pos:position!() content:$([^'\n']+) {
                    record_embedded_list(state, offset, boundary.parent(), [content]);
                    (pos, content)
                  }
            ) { line }
          ) ++ eol()
        { lines }

        // Test for an attribution after dropping line comments.
        rule quote_continuation(offset: usize, boundary: ParagraphEnd<'input>)
        = comment_line()* !quote_line_boundary(offset, boundary) [^'\n']

        // A final attribute or open delimiter ends a quote. Ordinary paragraphs
        // can retain an attribute line at the end of a delimited block's body.
        rule quote_line_boundary(offset: usize, boundary: ParagraphEnd<'input>)
        = paragraph_line_boundary(offset, boundary)
        / (attributes_line_match() / open_delimiter() whitespace()*) ![_]

        // Asciidoctor lets verbatim styles override list and macro syntax.
        // Draft matches those forms before interpreting the style.
        rule styled_verbatim_paragraph(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = !structural_block_boundaries(block_metadata) block:paragraph(start, offset, block_metadata) { block }

        // A definition releases attributes to the next block unless they
        // introduce a child marker. Consume that run as literal text at once.
        rule verbatim_definition_attributes(offset: usize, parent_marker: Option<ListMarker<'input>>, stop_at_fence: bool)
        = eol() &"[" ({? stop_at_fence.then_some(()).ok_or("outside an attached paragraph") })
          description_parent(offset) principal_attribute_group(offset)
          &(eol()+ !at_description_parent_item(offset)
            !(({? matches!(parent_marker, Some(ListMarker::Description(_))).then_some(()).ok_or("not a definition") }) parent_list_item(offset))
            (attached_list_marker() / at_callout_list_item()))

        rule verbatim_paragraph_content(offset: usize, parent_marker: Option<ListMarker<'input>>, stop_at_fence: bool) -> &'input str
        = content:$((verbatim_definition_attributes(offset, parent_marker, stop_at_fence) / !(
            eol()*<2,>
            / eol()* ![_]
            / eol() (list_continuation_line() / attached_list_boundary(offset, parent_marker)
                / ({? stop_at_fence.then_some(()).ok_or("outside an attached paragraph") })
                  (list_block_delimiter() / description_parent(offset) list_attribute_line()))
        ) [_])+) { content }

        rule paragraph(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>) -> Result<Block<'input>, Error>
        = block:paragraph_with_list_boundary(start, offset, block_metadata, ParagraphEnd::Normal, None) { block }

        // Only Asciidoctor lets a sibling/ancestor interrupt an attached paragraph.
        // Draft uses the same paragraph boundaries inside and outside a list.
        rule attached_list_boundary(offset: usize, parent_marker: Option<ListMarker<'input>>)
        = at_callout_parent_item(offset) {? parent_marker.ok_or("no parent list").map(|_| ()) }
        / parent:({?
            if state.options.compatibility_mode == CompatibilityMode::Asciidoctor {
                parent_marker.ok_or("no parent list")
            } else {
                Err("list items do not interrupt attached Draft paragraphs")
            }
        }) candidate:attached_list_marker() {?
            let open_list_item = state.list_item_scope
                .filter(|scope| scope.offset == state.list_scope_offset(offset))
                .is_some_and(|scope| scope.open.contains(candidate));
            let description_item = matches!(candidate, ListMarker::Description(marker)
                if state.description_list_scope.is_some_and(|scope| scope.offset == state.list_scope_offset(offset) && scope.contains(marker)));
            (parent.is_sibling_or_ancestor(candidate) || parent.same_ordinary_list(candidate) || open_list_item || description_item)
                .then_some(()).ok_or("not a sibling list item")
        }

        rule attached_list_marker() -> ListMarker<'input>
        = whitespace()* marker:unordered_list_marker() whitespace() { ListMarker::Unordered(marker) }
        / whitespace()* marker:ordered_list_marker() whitespace() { ListMarker::Ordered(marker) }
        / (!(description_list_marker() (whitespace() / eol() / ![_])) [^'\n'])+
          marker:description_list_marker() &(whitespace() / eol() / ![_]) { ListMarker::Description(marker) }

        rule paragraph_text_run(offset: usize)
        = !at_line_start(offset) #{|input, start| {
            // Match only forward progress, so the enclosing repetition always ends.
            let end = paragraph_text_end(input, start);
            if end > start {
                peg::RuleResult::Matched(end, ())
            } else {
                peg::RuleResult::Failed
            }
        }}

        rule paragraph_line_boundary(offset: usize, boundary: ParagraphEnd<'input>)
        = excessive_list_marker()
        / &raw_attributes_line()
        / &['[' | '-'] (attributes_line_match() / open_delimiter() whitespace()*) ![_] {?
            (state.block_context == BlockContext::Document && state.line_origin.is_none()
                && state.nested_parent_attributes.is_none() && span_end + offset == state.source_len())
                .then_some(()).ok_or("not the document end")
        }
        / &anchor_line_match()
        / example_delimiter() &(eol() / ![_])
        / listing_delimiter()
        / literal_delimiter()
        / sidebar_delimiter()
        / quote_delimiter()
        / pass_delimiter()
        / table_delimiter()
        / markdown_code_delimiter()
        / comment_delimiter()
        / open_delimiter() &(whitespace()* (eol() / ![_] {?
            state.line_origin.is_some().then_some(()).ok_or("end of mapped body")
        }))
        / ({? matches!(boundary, ParagraphEnd::ListItem(_)).then_some(()).ok_or("ordinary paragraph") })
          (at_list_item_start() / at_callout_list_item() / check_line_is_description_list(offset))
        / ({? matches!(boundary, ParagraphEnd::IndentedDefinition).then_some(()).ok_or("indented definition") })
          at_description_parent_item(offset)
        / attached_list_boundary(offset, boundary.parent())
        / &list_continuation_line()

        rule paragraph_with_list_boundary(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, boundary: ParagraphEnd<'input>, direct:Option<&Direct<'input>>) -> Result<Block<'input>, Error>
        = admonition:(structural_block_boundaries(block_metadata) value:admonition() { value })?
          body:paragraph_body(start, offset, block_metadata, boundary, direct, admonition, false) { body }

        rule paragraph_body(start: usize, offset: usize, block_metadata: &BlockParsingMetadata<'input>, boundary: ParagraphEnd<'input>, direct:Option<&Direct<'input>>, admonition:Option<(&'input str, usize, usize)>, stop_at_fence: bool) -> Result<Block<'input>, Error>
        = content_start:position!()
        content:(
          !structural_block_boundaries(block_metadata) text:verbatim_paragraph_content(offset, boundary.parent(), stop_at_fence) { text }
          / $((
            "[[" (!eol() [_])*
            // Only line starts and newlines need block-boundary lookahead.
            // Stop at '[' to retain the anchor-line alternative above.
            / paragraph_text_run(offset)
            / !(
            eol()*<2,>
            / eol()* ![_]
            / eol() paragraph_line_boundary(offset, boundary)
            ) [_]
        )+))
        {
            record_embedded_list(state, offset, boundary.parent(), content.lines().skip(usize::from(!stop_at_fence)));
            if boundary.parent().is_some() {
                Continuation::record_plus(state, state.list_scope_offset(offset), content);
            }
            let params = ParagraphParams {
                start, content_start, end: span_end, offset, content, admonition,
            };
            if let Some(builder) = direct
                && let Some(paragraph) = short_paragraph(state, block_metadata, builder, &params)
            {
                Ok(Block::Paragraph(paragraph))
            } else {
                build_paragraph(state, block_metadata, params)
            }
        }

        rule admonition() -> (&'input str, usize, usize)
            = variant:$("NOTE" / "WARNING" / "TIP" / "IMPORTANT" / "CAUTION") ": "
        {
            (variant, span_start, span_end)
        }

        // Lookahead rule that warns about anchor ID-like patterns containing whitespace.
        //
        // This uses negative lookahead and emits a warning if it detects whitespace. It
        // does not consume the input.
        rule warn_anchor_id_with_whitespace(offset: usize) -> ()
        = &(
            id:$([^'\'' | ',' | ']' | '.' | '#']+)
            {?
                if id.chars().any(char::is_whitespace) {
                    let location = state.create_location(span_start + offset, span_end + offset);
                    state.add_generic_warning_at(
                        format!("anchor id '{id}' contains whitespace which is not allowed, treating as literal text"),
                        location,
                    );
                }
                // Always fail so the lookahead doesn't match - we just want the side
                // effect
                Err::<(), &'static str>("")
            }
        )

        rule anchor(offset: usize) -> Anchor<'input>
        = result:(
            // Double-bracket [[id]] syntax - allows dots in ID since no role shorthand
            // possible.
            //
            // Whitespace is excluded per AsciiDoc documentation at
            // https://docs.asciidoctor.org/asciidoc/latest/attributes/id/#valid-id-characters
            double_open_square_bracket() warn_anchor_id_with_whitespace(offset)? id:$([^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+) comma() reftext:block_anchor_reftext(offset) {
                (id, Some(reftext))
            } /
            double_open_square_bracket() warn_anchor_id_with_whitespace(offset)? id:$([^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+) double_close_square_bracket() {
                (id, None)
            } /
            // Single-bracket [#id] shorthand - exclude '.', '%' as they start role/option
            // shorthands.
            //
            // Only the bare `[#id]` form is an anchor here; `[#id,...]` is NOT — the
            // comma introduces further block attributes (e.g. `[#id,discrete]`), so it
            // must fall through to the attribute-line parser where `#id` becomes the id
            // and the rest are positional/named attributes. Unlike `[[id,reftext]]`, a
            // single-bracket comma does not set a reftext (matching asciidoctor).
            //
            // Whitespace is excluded per AsciiDoc documentation at
            // https://docs.asciidoctor.org/asciidoc/latest/attributes/id/#valid-id-characters
            open_square_bracket() "#" warn_anchor_id_with_whitespace(offset)? id:$([^'\'' | ',' | ']' | '.' | '%' | ' ' | '\t' | '\n' | '\r']+) close_square_bracket() {
                (id, None)
            }
        )
        end:position!()
        eol()
        {
            let (id, reftext) = result;
            let substituted_id = state.intern_cow(state.document_attributes.substitute_attributes(id));
            // `end` is captured before the trailing eol() so the anchor's
            // location doesn't include the newline.
            Anchor {
                id: substituted_id.into(),
                location: state.create_location(span_start + offset, end + offset),
                reftext_source: reftext,
                ..Anchor::default()
            }
        }

        rule block_anchor_reftext(offset: usize) -> usize
        = start:position!() text:$([^'\n' | '\r']+) {?
            text.strip_suffix("]]")
                .and_then(|source| resolve_block_anchor_reftext(source, &state.document_attributes, state.options.compatibility_mode))
                .map(|(value, source_map)| {
                    let source_end = start + offset + text.len() - 2;
                    let text = state.intern_cow(value);
                    crate::grammar::reference_text::capture_block(state, crate::grammar::attributes::ResolvedContentAttribute {
                        text,
                        quote: crate::grammar::attributes::AttributeQuote::Unquoted,
                        source_map: source_map.with_origin(crate::grammar::inline_preprocessor::SourceMap::default(), start + offset),
                        source_range: start + offset..source_end,
                        attributes: Rc::clone(&state.document_attributes),
                    })
                })
                .ok_or("block anchor reference text")
        }

        rule inline_anchor(offset: usize) -> InlineNode<'input>
        = double_open_square_bracket()
        // Whitespace is excluded - IDs must not contain spaces
        warn_anchor_id_with_whitespace(offset)?
        id:$([^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+)
        reftext:(
            comma() start:position!() reftext:$([^']']+) {
                Some((start, reftext))
            } /
            {
                None
            }
        )
        double_close_square_bracket()
        {?
            let substituted_id = state.intern_cow(state.document_attributes.substitute_attributes(id));
            let source = reftext.map(|(start, text)| crate::grammar::reference_text::capture_inline(state, text, start + offset, true));
            let xreflabel = source.map(|id| crate::grammar::reference_text::resolve(state, id)).transpose().map_err(|_| "reference label")?;
            Ok(InlineNode::Anchor(Box::new(Anchor {
                id: substituted_id.into(),
                xreflabel,
                location: state.create_block_location(span_start, span_end, offset),
                reftext_source: source,
                ..Anchor::default()
            })))
        }

        rule inline_anchor_match() -> ()
        = double_open_square_bracket() [^'\'' | ',' | ']' | '[' | ' ' | '\t' | '\n' | '\r']+ (comma() [^']']+)? double_close_square_bracket()

        rule invalid_bibliography_anchor(offset: usize) -> InlineNode<'input>
        = syntax:$("[[[" [^']' | '\n']* "]]]") {?
            let body = &syntax[3..syntax.len() - 3];
            let id = body.split_once(',').map_or(body, |(id, _)| id);
            if is_valid_bibliography_id(id) {
                Err("valid bibliography anchor")
            } else {
                Ok(InlineNode::Plain(Plain {
                    content: syntax.into(),
                    location: state.create_block_location(span_start, span_end, offset),
                    escaped: false,
                }))
            }
        }

        rule attributes_line() -> ParsedAttributeList<'input>
        = attributes_line_at(0)

        rule attributes_line_at(offset: usize) -> ParsedAttributeList<'input>
            // Don't match empty [] followed by blank line - that's a list separator, not
            // block attributes. Without this, `[]\n\n` would be parsed as an empty
            // attributes line, breaking list separation
            = !empty_list_separator() attributes:attributes_at(offset) eol() {
                attributes
            }

        rule raw_attributes_line() -> RawAttributeList<'input>
            = !empty_list_separator() block_attribute_start() attributes:raw_attribute_list(BlockAttributeMode::Block) eol() { attributes }

        rule raw_attribute_list(context: BlockAttributeMode) -> RawAttributeList<'input>
            = open_square_bracket() start:position!() source:attribute_list_content(context)
            { RawAttributeList { source, start } }

        // Empty brackets followed by a blank line is a list separator
        rule empty_list_separator()
            = whitespace()* "[" whitespace()* "]" whitespace()* eol() eol()

        pub(in crate::grammar::document) rule attributes() -> ParsedAttributeList<'input>
        = attributes_at(0)

        rule attributes_at(offset: usize) -> ParsedAttributeList<'input>
            = block_attribute_start()
              open_square_bracket()
              content_start:position!()
              content:attribute_list_content(BlockAttributeMode::Block)
            {?
                parse_block_attribute_list(
                    state,
                    content,
                    content_start,
                    BlockAttributeMode::Block,
                    offset,
                ).map_err(|_| "cannot map block attribute locations")
            }

        /// Macro attribute parsing - simpler than block attributes.
        ///
        /// Does NOT support shorthand syntax (.role, #id, %option).
        /// Shorthands are only valid in block-level attributes, not inside macro brackets.
        ///
        /// Asciidoctor behavior:
        /// - `image::photo.jpg[.role]` -> alt=".role" (literal text, NOT a role)
        /// - `image::photo.jpg[Diablo 4 picture of Lilith.]` -> alt="Diablo 4 picture of Lilith."
        rule macro_attributes() -> ParsedAttributeList<'input>
            = macro_attributes_for()

        rule cached_macro_attributes(block_metadata: &BlockParsingMetadata<'input>) -> ParsedAttributeList<'input>
            = attributes:raw_attribute_list(BlockAttributeMode::Macro) {?
                if let Some(metadata) = &block_metadata.media_attributes {
                    Ok(ParsedAttributeList::from_metadata((**metadata).clone()))
                } else {
                    parse_block_attribute_list(state, attributes.source, attributes.start, BlockAttributeMode::Macro, 0)
                        .map_err(|_| "cannot map block macro attribute locations")
                }
            }

        rule macro_attributes_for() -> ParsedAttributeList<'input>
            = open_square_bracket()
              content_start:position!()
              content:attribute_list_content(BlockAttributeMode::Macro)
            {?
                parse_block_attribute_list(
                    state,
                    content,
                    content_start,
                    BlockAttributeMode::Macro,
                    0,
                ).map_err(|_| "cannot map block macro attribute locations")
            }

        rule open_square_bracket() = "["
        rule close_square_bracket() = "]"
        rule attribute_list_content(context: BlockAttributeMode) -> &'input str
            = content:$(([^']' | '\n' | '\r']+ / !last_close_square_bracket() "]")*) close_square_bracket() {?
                block_attribute_list_allowed(content, &state.document_attributes, state.options.compatibility_mode, context)
                    .then_some(content)
                    .ok_or("attribute list without outer whitespace")
            }
        rule last_close_square_bracket()
            = &("]" [^']' | '\n' | '\r']* (eol() / ![_]))
        rule double_open_square_bracket() = "[["
        rule double_close_square_bracket() = "]]"
        rule comma() = ","
        rule period() = "."
        /// URL rule matches both web URLs (proto://) and mailto: URLs
        rule url(offset: usize) -> (String, bool) =
        proto:$("https" / "http" / "ftp" / "irc") "://" path:url_path(offset) { (format!("{proto}://{}", path.0), path.1) }
        / "mailto:" email:email_address() { (format!("mailto:{email}"), false) }

        /// Email address pattern (RFC 822 simplified)
        ///
        /// Local part: alphanumeric plus . _ % + -
        /// Domain: alphanumeric plus . - (must contain TLD, must end with alphanumeric)
        ///
        /// - Domain must contain at least one dot (e.g., `foo@bar` is not valid,
        ///   `foo@bar.com` is)
        ///
        /// - Domain must end with alphanumeric (prevents capturing trailing punctuation
        ///   like `user@example.com.` - the dot stays outside the email for sentence
        ///   endings)
        rule email_address() -> String
        = local:$(
            // Quoted local part: "Jane Doe"@example.com
            // Quotes allow spaces and special chars in the local part (RFC 5321).
            "\"" [^'"']+ "\""
            // Unquoted local part (no spaces allowed)
            / ['a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '%' | '+' | '-']+
        )
        "@"
        // Format: alphanumeric+ (separator alphanumeric+)*
        // This ensures domain ends with alphanumeric (not . or -) and has proper structure.
        // e.g., `example.com.` -> matches `example.com`, trailing dot stays outside
        domain:$(
            ['a'..='z' | 'A'..='Z' | '0'..='9']+
            (['.' | '-'] ['a'..='z' | 'A'..='Z' | '0'..='9']+)*
        )
        {?
            // Require TLD - domain must contain at least one dot. This prevents `foo@bar`
            // from becoming a mailto link.
            if !domain.contains('.') {
                return Err("email domain must have TLD (contain a dot)");
            }

            Ok(format!("{local}@{domain}"))
        }

        /// URL target content following `://`.
        /// Supports query parameters, fragments, and percent escapes while excluding
        /// brackets that delimit the macro attributes.
        /// Spaces must be internal to the target.
        rule url_path(offset: usize) -> (String, bool) = start:position!() path:$(url_path_match())
        {?
            let inline_state = InlinePreprocessorParserState::new_all_enabled(
                path,
                state.source_view(),
                state.arena,
            );
            inline_state.set_initial_position(start + offset);
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess url path");
                "could not preprocess url path"
            })?;
            let dropped = processed.source_map.dropped_line();
            let result = restore_url_path(processed);
            let warnings = inline_state.drain_warnings();
            drop(inline_state);
            for warning in warnings {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok((result, dropped))
        }

        rule url_path_char() = ['A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '.' | '_' | '~' | ':' | '/' | '?' | '#' | '@' | '!' | '$' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=' | '%' | '\\' ]
        rule internal_url_path_spaces() = [' ']+ &url_path_char()
        rule url_path_match() = url_path_char() (url_path_char() / internal_url_path_spaces())*

        /// Fragment identifier for URLs and cross-references (e.g., `#section-id`)
        /// Only used by `xref:` and `link:` macros — other macros (`image::`, `video::`, etc.) do not support fragments
        rule path_fragment() -> String
            = "#" fragment:$(['a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-']+)
        {
            format!("#{fragment}")
        }

        /// Filesystem path accepted by block macros.
        ///
        /// ASCII input uses a conservative filename set. Non-ASCII Unicode characters
        /// are accepted unchanged, and `{`/`}` permit `AsciiDoc` attribute substitution.
        /// Existing percent escapes and internal spaces are preserved.
        rule path(offset: usize) -> (String, bool) = start:position!() path:$(path_match())
        {?
            let inline_state = InlinePreprocessorParserState::new_all_enabled(
                path,
                state.source_view(),
                state.arena,
            );
            inline_state.set_initial_position(start + offset);
            let processed = inline_preprocessing::run(path, &state.document_attributes, &inline_state)
            .map_err(|_| {
                tracing::error!("could not preprocess path");
                "could not preprocess path"
            })?;
            let dropped = processed.source_map.dropped_line();
            let result = processed.text.into_owned();
            let warnings = inline_state.drain_warnings();
            drop(inline_state);
            for warning in warnings {
                state.add_inline_preprocessor_warning(warning);
            }
            Ok((result, dropped))
        }

        rule path_char() = ['A'..='Z' | 'a'..='z' | '0'..='9' | '{' | '}' | '_' | '-' | '.' | '/' | '\\' | '%' | '\'' | '"' | '\u{80}'..='\u{10FFFF}' ]
        rule internal_path_spaces() = [' ']+ &path_char()
        rule path_match() = (['A'..='Z' | 'a'..='z'] ":" &['/' | '\\'])? path_char() (path_char() / internal_path_spaces())*


        rule source(offset: usize) -> (Source<'input>, bool)
            = source:
        (
            u:url(offset) {?
                let interned = state.intern_str(&u.0);
                Source::from_str_borrowed(interned).map(|source| (source, u.1)).map_err(|_| "failed to parse URL")
            }
            / p:path(offset) {?
                let interned = state.intern_str(&p.0);
                Source::from_str_borrowed(interned).map(|source| (source, p.1)).map_err(|_| "failed to parse path")
            }
        )
        { source }

        rule digits() = ['0'..='9']+

        rule whitespace() = quiet!{ " " / "\t" }
        rule eol() = quiet!{ "\n" }

        // Keep adjacent comments within the paragraph or list principal.
        // Its text and locations are resolved together after block selection.
        rule adjacent_comment_start() = &comment_line_prefix()
        rule adjacent_comments() = adjacent_comment_start() comment_line()+
        rule comment_line() = quiet!{ comment() (eol() / ![_]) }
        rule comment() = quiet!{ "//" !"/" [^'\n']* (&eol() / ![_]) }

        // Separator whitespace belongs to the declaration, not its value.
        rule document_attribute_value() -> Cow<'input, str>
        = whitespace()+ value:(
            single_line:$([^'\n']+) {?
                if single_line.ends_with(" \\") {
                    Err("single-line attribute")
                } else {
                    Ok(Cow::Borrowed(single_line))
                }
            }
            / lines:wrapped_value_lines() { Cow::Owned(join_wrapped_value(&lines)) }
        ) { value }

        // A value line that ends with ` \` continues on the next nonblank
        // line. The value ends with the first line without that marker, or
        // before a blank line. Continuation lines are trimmed.
        rule wrapped_value_lines() -> Vec<&'input str>
        = first:$((!(" \\" (eol() / ![_])) [^'\n'])+ " \\") &(eol() / ![_])
          continued:(eol() line:continuing_value_line() { line })*
          last:(eol() line:final_value_line() { line })?
        {
            let mut lines = Vec::with_capacity(continued.len() + 2);
            lines.push(first);
            lines.extend(continued);
            lines.extend(last);
            lines
        }

        rule continuing_value_line() -> &'input str
        = line:$([^'\n']+) {?
            let line = line.trim();
            line.ends_with(" \\").then_some(line).ok_or("value line without continuation")
        }

        rule final_value_line() -> &'input str
        = line:$([^'\n']+) {?
            let line = line.trim();
            (!line.is_empty()).then_some(line).ok_or("blank line")
        }

        // Document attribute parsing
        // Works identically in both header and block metadata contexts.
        // As in asciidoctor, the closing `:` must be followed by whitespace or
        // the end of the line, so `:name:text` is ordinary text.
        rule document_attribute_match() -> AttributeDeclaration<'input>
        = ":"
        key_entry:(
            entry:(
                "!" key:$([^':' | '\n']+) { (false, key) }
                / key:$([^('!' | ':' | '\n')]+) unset:"!"? { (unset.is_none(), key) }
                / key:$([^':' | '\n']+) { (true, key) }
            ) {?
                // Asciidoctor reads a line such as `:.name:` as text.
                starts_like_entry_name(entry.1)
                    .then_some(entry)
                    .ok_or("attribute name starting with a word character")
            }
        )
        ":" &([' ' | '\t' | '\n'] / ![_])
        value:document_attribute_value()?
        {
            let (set, key) = key_entry;
            let (attr_value, ignored_value) = if !set {
                (RawAttributeValue::Unset, value)
            } else if let Some(v) = value {
                (RawAttributeValue::Text(v), None)
            } else {
                (RawAttributeValue::Set, None)
            };
            AttributeDeclaration { name: key, value: attr_value, ignored_value }
        }
        / expected!("document attribute key starting with ':'")

        rule position() -> PositionWithOffset = offset:position!() {
            PositionWithOffset {
                offset,
                position: state.source_position(offset)
            }
        }

    }
}
