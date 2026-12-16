#set document(
  title: "PDF Parity Kitchen Sink: API Coverage",
  author: ("Ada Lovelace", "Grace B. Hopper", ),
  description: "Representative PDF converter coverage",
  keywords: "parity, PDF, converter API",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[PDF Parity Kitchen Sink: API Coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en", hyphenate: false)
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show heading: set text(font: ("IBM Plex Serif", "Noto Color Emoji"), weight: 700, fill: rgb("#000000"))
#show heading.where(level: 1): set text(size: 24pt)
#show heading.where(level: 2): set text(size: 18pt)
#show heading.where(level: 3): set text(size: 14pt)
#show heading.where(level: 4): set text(size: 12pt)
#show heading.where(level: 5): set text(size: 11pt)
#show heading.where(level: 6): set text(size: 10pt)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#show raw: set text(font: ("IBM Plex Mono", "Noto Color Emoji"))
#set raw(theme: none)
#show raw.where(block: false): set text(fill: rgb("#000000"))
#let tablemonospace(body) = text(font: ("IBM Plex Mono", "Noto Color Emoji"), fill: rgb("#000000"), body)
#show raw.where(block: true): it => block(width: 100%, fill: rgb("#1e1e1e"), radius: 4pt, inset: 10pt, text(fill: rgb("#d4d4d4"), it))
#let captiontext(body) = {
  show strong: set text(fill: rgb("#333333"), weight: 700, style: "normal")
  show emph: it => text(style: "italic", it.body)
  text(size: 0.91em, weight: 400, style: "italic", fill: rgb("#333333"), body)
}
#let blocktitle(body) = {
  block(width: 100%, above: 19.15pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let imagecaption(body) = {
  block(height: 8pt, above: 0pt, below: 0pt)
  block(width: 100%, above: 0pt, below: 19.15pt, align(left, captiontext(body)))
}
#let admonitiontitle(body) = {
  block(width: 100%, above: 0pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let abstract(body) = block(width: 100%, text(size: 13.75pt, style: "italic", fill: rgb("#4b5563"), body))
#let abstracttitle(body) = block(width: 100%, below: 0.5em, align(center, text(size: 12pt, weight: 700, fill: rgb("#000000"), body)))
#let blockquote(body) = block(width: 100%, inset: (left: 12pt), stroke: (left: 3pt + rgb("#d1d5db")), text(style: "italic", fill: rgb("#4b5563"), body))
#let examplebox(body) = block(width: 100%, fill: rgb("#f3f4f6"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebarbox(body) = block(width: 100%, fill: rgb("#f3f4f6"), stroke: 0.75pt + rgb("#e5e7eb"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebartitle(body) = align(center, text(weight: "bold", body))
#let verse(body) = block(inset: (left: 12pt), text(fill: rgb("#4b5563"), body))
#let attribution(body) = block(inset: (left: 12pt), above: 0.6em, text(size: 0.9em, fill: rgb("#4b5563"))[— #body])
#let docimage(path, alt: none, width: none, ratio: none, destination: none) = block(width: 100%, radius: 4pt, clip: true, layout(size => {
  let resolved-width = if ratio != none { ratio * size.width } else if width != none { calc.min(width, size.width) } else { auto }
  let content = image(path, alt: alt, width: resolved-width)
  if destination == none { content } else { link(destination, content) }
}))
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])
#set table(stroke: (_, y) => (bottom: 0.75pt + rgb("#e5e7eb")), inset: (x: 0.6em, y: 0.45em))
#let tableemphasis(body) = {
  show strong: set text(style: "normal")
  text(style: "italic", body)
}
#let tablestrong(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}
#let tableheader(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}

#let _acdc_table_color = rgb("#dddddd")
#let _acdc_border = 0.5pt + _acdc_table_color
#let _acdc_divider = 1.25pt + _acdc_table_color
#let _acdc_header_border = (rest: _acdc_border, bottom: _acdc_divider)
#let _acdc_after_header = (rest: _acdc_border, top: _acdc_divider)
#let _acdc_cell = table.cell.with(stroke: _acdc_border)
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"PDF "#strong[#"Parity"]#" Kitchen Sink"]
#v(0.2em)
#text(size: 14pt, weight: "bold", style: "italic")[#"API Coverage"]
]
#v(1em)

#heading(outlined: false, bookmarked: false)[#"Table of Contents"]
#let _acdc_toc_leader(width) = box(width: width, pdf.artifact({
  // Shape one run of dots and distribute the spare width between them.
  // Leave very short runs and the 1000-copy limit to Typst's repeat.
  let dot = measure([.]).width
  let count = if dot > 0pt { calc.floor(width / dot) } else { 0 }
  if count >= 2 and count <= 1000 {
    let gap = (width - count * dot) / (count - 1)
    text(kerning: false, ligatures: false, tracking: gap, "." * count)
  } else {
    repeat[.]
  }
}))
#let _acdc_toc_entry(width, target, depth, body, simple: true) = link(target, {
  let indent = depth * 1.25em
  let number = counter(page).display(at: target)
  // Measure at the width the grid gives an automatic column, after
  // reserving the two half-em gutters. A narrow page can force both
  // columns to shrink. Leave that case and rich titles to the grid.
  let row = if simple {
    let available = width - (indent + 1em).to-absolute()
    let page = measure(number)
    if available > 2 * page.width {
      let title = measure(body, width: available)
      let room = available - page.width
      (title: title, page: page, room: room, space: room - title.width)
    }
  }
  if row != none and row.title.height <= row.page.height and row.space > (1em).to-absolute() {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Match the grid's top alignment for shorter titles such as inline code.
      let short = row.title.height < row.page.height
      set box(baseline: top) if short
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader(row.space)
      h(0.5em)
      if short { box(number) } else { number }
    })
  } else {
    // Reuse both measurements on wrapped rows. The middle column can
    // still fit a few dots when the title breaks at a word boundary.
    let columns = if row == none { (auto, 1fr, auto) } else {
      (calc.min(row.title.width, row.room), 1fr, row.page.width)
    }
    pad(left: indent, grid(
      columns: columns,
      column-gutter: 0.5em,
      body, repeat[.], number,
    ))
  }
})
#let _acdc_toc(rows, count, wrapped: 0) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry and a second line for long titles so the
  // following pages start close to their final positions. With the
  // default article theme the 24th row starts a second page.
  if query(here()).len() > 0 {
    rows(region.width)
  } else if count >= 24 {
    block[0] * (count - wrapped)
    if wrapped > 0 { block[0 #linebreak() 0] * wrapped }
  }
})
#_acdc_toc(width => [
#_acdc_toc_entry(width, <id-6f76657276696577>, 0, [#"1. "#"Overview"])
#_acdc_toc_entry(width, <id-776f726b666c6f77>, 0, [#"2. "#"Workflow"])
#_acdc_toc_entry(width, <id-636f6e636c7573696f6e>, 0, [#"3. "#"Conclusion"])
], 3)
#pagebreak()

#text(size: 1.25em)[#"This document is rendered through the converter API. It links to "#link("https://example.com/kitchen-sink")[#"the external test target"]#" and refers forward to "#link(<id-7265666572656e63652d7461626c65>)[#"Table 1"#", “"#"Repeated inventory"#"”"]#", "#link(<id-776f726b666c6f772d6c697374696e67>)[#"Listing 1"#", “"#"API conversion"#"”"]#", and "#link(<id-636f6e636c7573696f6e>)[#"Section 3"#", “"#"Conclusion"#"”"]#"."]

#"The first named note is defined here."#counter(footnote).update(0)#footnote[#"Shared footnote text."]<id-666f6f746e6f74653a736861726564>

#heading(level: 1)[#"1. "#"Overview"] <id-6f76657276696577>

#"The fixture combines representative document structure and formatting:"

  - #block(width: 100%)[#"a nested list with "#strong[#"formatted text"]

      - #"a nested item with "#raw("monospace")#" text"

  ]
  - #"a captioned and linked image"

#metadata(none) <id-666978747572652d696d616765>
#block(width: 100%, breakable: false)[
#docimage("/images/de454d7e4e1cfda7.svg", alt: "Blue fixture image", width: 60pt, destination: "https://example.com/kitchen-image")
#imagecaption[#"Figure 1. "#"Fixture image"]
]

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7265666572656e63652d7461626c65>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Repeated inventory"]
]
#table(columns: (1fr, 2fr), align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Item"

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Description"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"01"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"Representative table entry 01"

], _acdc_cell[#"02"

], _acdc_cell[#"Representative table entry 02"

], _acdc_cell[#"03"

], _acdc_cell[#"Representative table entry 03"

], _acdc_cell[#"04"

], _acdc_cell[#"Representative table entry 04"

], _acdc_cell[#"05"

], _acdc_cell[#"Representative table entry 05"

], _acdc_cell[#"06"

], _acdc_cell[#"Representative table entry 06"

], _acdc_cell[#"07"

], _acdc_cell[#"Representative table entry 07"

], _acdc_cell[#"08"

], _acdc_cell[#"Representative table entry 08"

], _acdc_cell[#"09"

], _acdc_cell[#"Representative table entry 09"

], _acdc_cell[#"10"

], _acdc_cell[#"Representative table entry 10"

], _acdc_cell[#"11"

], _acdc_cell[#"Representative table entry 11"

], _acdc_cell[#"12"

], _acdc_cell[#"Representative table entry 12"

], _acdc_cell[#"13"

], _acdc_cell[#"Representative table entry 13"

], _acdc_cell[#"14"

], _acdc_cell[#"Representative table entry 14"

], _acdc_cell[#"15"

], _acdc_cell[#"Representative table entry 15"

], _acdc_cell[#"16"

], _acdc_cell[#"Representative table entry 16"

], _acdc_cell[#"17"

], _acdc_cell[#"Representative table entry 17"

], _acdc_cell[#"18"

], _acdc_cell[#"Representative table entry 18"

], _acdc_cell[#"19"

], _acdc_cell[#"Representative table entry 19"

], _acdc_cell[#"20"

], _acdc_cell[#"Representative table entry 20"

], _acdc_cell[#"21"

], _acdc_cell[#"Representative table entry 21"

], _acdc_cell[#"22"

], _acdc_cell[#"Representative table entry 22"

], _acdc_cell[#"23"

], _acdc_cell[#"Representative table entry 23"

], _acdc_cell[#"24"

], _acdc_cell[#"Representative table entry 24"

], _acdc_cell[#"25"

], _acdc_cell[#"Representative table entry 25"

], _acdc_cell[#"26"

], _acdc_cell[#"Representative table entry 26"

], _acdc_cell[#"27"

], _acdc_cell[#"Representative table entry 27"

], _acdc_cell[#"28"

], _acdc_cell[#"Representative table entry 28"

], _acdc_cell[#"29"

], _acdc_cell[#"Representative table entry 29"

], _acdc_cell[#"30"

], _acdc_cell[#"Representative table entry 30"

], _acdc_cell[#"31"

], _acdc_cell[#"Representative table entry 31"

], _acdc_cell[#"32"

], _acdc_cell[#"Representative table entry 32"

], table.footer(repeat: false, table.cell(x: 0, y: 33, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Total"

], table.cell(x: 1, y: 33, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"32 representative entries"

]))

#pagebreak(weak: true)

#heading(level: 1)[#"2. "#"Workflow"] <id-776f726b666c6f77>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"Parse the AsciiDoc source."
  + #block(width: 100%)[#"Convert the parsed document."

#metadata(none) <id-776f726b666c6f772d6c697374696e67>
#blocktitle[#"Listing 1. "#"API conversion"]
#raw(block: true, "let parsed = acdc_parser::parse(source, &parser_options)?;\nlet processor = Processor::new(options, parsed.document().attributes.clone());\nlet mut pdf = Vec::new();\nprocessor.write_to(\n    parsed.document(),\n    &mut pdf,\n    Some(source_path),\n    None,\n    &mut diagnostics,\n)?;")

#"The source block stays attached to its owning list item."

  ]
  + #"Parse the resulting PDF and inspect its structure."
]

#"The workflow refers back to "#link(<id-7265666572656e63652d7461626c65>)[#"Table 1"#", “"#"Repeated inventory"#"”"]#" and repeats the named footnote."#footnote(<id-666f6f746e6f74653a736861726564>)

#metadata(none) <id-776f726b666c6f772d6578616d706c65>
#blocktitle[#"Example 1. "#"Expected result"]
#examplebox[
#"The output starts with a PDF header and preserves the document"#"’"#"s visible meaning."

]

#pagebreak(weak: true)

#heading(level: 1)[#"3. "#"Conclusion"] <id-636f6e636c7573696f6e>

#"The final section links back to "#link(<id-6f76657276696577>)[#"Section 1"#", “"#"Overview"#"”"]#", "#link(<id-666978747572652d696d616765>)[#"Figure 1"#", “"#"Fixture image"#"”"]#", and "#link(<id-776f726b666c6f772d6578616d706c65>)[#"Example 1"#", “"#"Expected result"#"”"]#". It also keeps a "#link("https://example.com/final")[#"second external link"]#" in the generated PDF."
