#set document(
  title: "PDF Parity Kitchen Sink: API Coverage",
  author: ("Ada Lovelace", "Grace B. Hopper", ),
  description: "Representative PDF converter coverage",
  keywords: "parity, PDF, converter API",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[PDF Parity Kitchen Sink: API Coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show regex("[`´]"): set text(features: ("mark": 0))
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
#set raw(theme: "/assets/highlight.tmTheme")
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
#let callout(kind, body) = pad(left: 0pt, block(width: 100%, inset: (x: 12pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: 12pt, align: (x, _) => if x == 0 { center + horizon } else { left + top }, text(fill: rgb("#111111"), weight: 700, upper(kind)), grid.cell(stroke: (left: 0.75pt + rgb("#e5e7eb")), inset: (left: 12pt), body))))
#let checkbox(checked) = box(height: 0.85em, width: 0.85em, baseline: 0.15em, radius: 2pt, stroke: 0.75pt + rgb("#9ca3af"), fill: if checked { rgb("#374151") } else { white })
#let hr() = block(above: 1.2em, below: 1.2em, line(length: 100%, stroke: 0.75pt + rgb("#e5e7eb")))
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
  // Reserve two half-em gutters. Keep the grid for rich, tall or wrapping titles.
  let space = if simple {
    let title = measure(body)
    let page = measure(number)
    if title.height == page.height {
      width - title.width - (indent + 1em).to-absolute() - page.width
    }
  }
  if space != none and space > (1em).to-absolute() {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader(space)
      h(0.5em)
      number
    })
  } else {
    pad(left: indent, grid(
      columns: (auto, 1fr, auto),
      column-gutter: 0.5em,
      body, repeat[.], number,
    ))
  }
})
#let _acdc_toc(rows, count) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry for long lists so the following pages
  // start close to their final positions. With the default article theme
  // the 24th row starts a second page.
  if query(here()).len() > 0 {
    rows(region.width)
  } else if count >= 24 {
    block[0] * count
  }
})
#_acdc_toc(width => [
#_acdc_toc_entry(width, <id-6f76657276696577>, 0, [#"1. "#"Overview"])
#_acdc_toc_entry(width, <id-776f726b666c6f77>, 0, [#"2. "#"Workflow"])
#_acdc_toc_entry(width, <id-636f6e636c7573696f6e>, 0, [#"3. "#"Conclusion"])
], 3)
#pagebreak()

#text(size: 1.25em)[#"This document is rendered through the converter API. It links to "#link("https://example.com/kitchen-sink")[#"the external test target"]#" and refers forward to "#context link(query(<id-7265666572656e63652d7461626c65>).first().location())[#"Table 1"#", “"#"Repeated inventory"#"”"]#", "#context link(query(<id-776f726b666c6f772d6c697374696e67>).first().location())[#"Listing 1"#", “"#"API conversion"#"”"]#", and "#context link(query(<id-636f6e636c7573696f6e>).first().location())[#"Section 3"#", “"#"Conclusion"#"”"]#"."]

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

], table.cell(x: 0, y: 2, stroke: _acdc_border)[#"02"

], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"Representative table entry 02"

], table.cell(x: 0, y: 3, stroke: _acdc_border)[#"03"

], table.cell(x: 1, y: 3, stroke: _acdc_border)[#"Representative table entry 03"

], table.cell(x: 0, y: 4, stroke: _acdc_border)[#"04"

], table.cell(x: 1, y: 4, stroke: _acdc_border)[#"Representative table entry 04"

], table.cell(x: 0, y: 5, stroke: _acdc_border)[#"05"

], table.cell(x: 1, y: 5, stroke: _acdc_border)[#"Representative table entry 05"

], table.cell(x: 0, y: 6, stroke: _acdc_border)[#"06"

], table.cell(x: 1, y: 6, stroke: _acdc_border)[#"Representative table entry 06"

], table.cell(x: 0, y: 7, stroke: _acdc_border)[#"07"

], table.cell(x: 1, y: 7, stroke: _acdc_border)[#"Representative table entry 07"

], table.cell(x: 0, y: 8, stroke: _acdc_border)[#"08"

], table.cell(x: 1, y: 8, stroke: _acdc_border)[#"Representative table entry 08"

], table.cell(x: 0, y: 9, stroke: _acdc_border)[#"09"

], table.cell(x: 1, y: 9, stroke: _acdc_border)[#"Representative table entry 09"

], table.cell(x: 0, y: 10, stroke: _acdc_border)[#"10"

], table.cell(x: 1, y: 10, stroke: _acdc_border)[#"Representative table entry 10"

], table.cell(x: 0, y: 11, stroke: _acdc_border)[#"11"

], table.cell(x: 1, y: 11, stroke: _acdc_border)[#"Representative table entry 11"

], table.cell(x: 0, y: 12, stroke: _acdc_border)[#"12"

], table.cell(x: 1, y: 12, stroke: _acdc_border)[#"Representative table entry 12"

], table.cell(x: 0, y: 13, stroke: _acdc_border)[#"13"

], table.cell(x: 1, y: 13, stroke: _acdc_border)[#"Representative table entry 13"

], table.cell(x: 0, y: 14, stroke: _acdc_border)[#"14"

], table.cell(x: 1, y: 14, stroke: _acdc_border)[#"Representative table entry 14"

], table.cell(x: 0, y: 15, stroke: _acdc_border)[#"15"

], table.cell(x: 1, y: 15, stroke: _acdc_border)[#"Representative table entry 15"

], table.cell(x: 0, y: 16, stroke: _acdc_border)[#"16"

], table.cell(x: 1, y: 16, stroke: _acdc_border)[#"Representative table entry 16"

], table.cell(x: 0, y: 17, stroke: _acdc_border)[#"17"

], table.cell(x: 1, y: 17, stroke: _acdc_border)[#"Representative table entry 17"

], table.cell(x: 0, y: 18, stroke: _acdc_border)[#"18"

], table.cell(x: 1, y: 18, stroke: _acdc_border)[#"Representative table entry 18"

], table.cell(x: 0, y: 19, stroke: _acdc_border)[#"19"

], table.cell(x: 1, y: 19, stroke: _acdc_border)[#"Representative table entry 19"

], table.cell(x: 0, y: 20, stroke: _acdc_border)[#"20"

], table.cell(x: 1, y: 20, stroke: _acdc_border)[#"Representative table entry 20"

], table.cell(x: 0, y: 21, stroke: _acdc_border)[#"21"

], table.cell(x: 1, y: 21, stroke: _acdc_border)[#"Representative table entry 21"

], table.cell(x: 0, y: 22, stroke: _acdc_border)[#"22"

], table.cell(x: 1, y: 22, stroke: _acdc_border)[#"Representative table entry 22"

], table.cell(x: 0, y: 23, stroke: _acdc_border)[#"23"

], table.cell(x: 1, y: 23, stroke: _acdc_border)[#"Representative table entry 23"

], table.cell(x: 0, y: 24, stroke: _acdc_border)[#"24"

], table.cell(x: 1, y: 24, stroke: _acdc_border)[#"Representative table entry 24"

], table.cell(x: 0, y: 25, stroke: _acdc_border)[#"25"

], table.cell(x: 1, y: 25, stroke: _acdc_border)[#"Representative table entry 25"

], table.cell(x: 0, y: 26, stroke: _acdc_border)[#"26"

], table.cell(x: 1, y: 26, stroke: _acdc_border)[#"Representative table entry 26"

], table.cell(x: 0, y: 27, stroke: _acdc_border)[#"27"

], table.cell(x: 1, y: 27, stroke: _acdc_border)[#"Representative table entry 27"

], table.cell(x: 0, y: 28, stroke: _acdc_border)[#"28"

], table.cell(x: 1, y: 28, stroke: _acdc_border)[#"Representative table entry 28"

], table.cell(x: 0, y: 29, stroke: _acdc_border)[#"29"

], table.cell(x: 1, y: 29, stroke: _acdc_border)[#"Representative table entry 29"

], table.cell(x: 0, y: 30, stroke: _acdc_border)[#"30"

], table.cell(x: 1, y: 30, stroke: _acdc_border)[#"Representative table entry 30"

], table.cell(x: 0, y: 31, stroke: _acdc_border)[#"31"

], table.cell(x: 1, y: 31, stroke: _acdc_border)[#"Representative table entry 31"

], table.cell(x: 0, y: 32, stroke: _acdc_border)[#"32"

], table.cell(x: 1, y: 32, stroke: _acdc_border)[#"Representative table entry 32"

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

#"The workflow refers back to "#context link(query(<id-7265666572656e63652d7461626c65>).first().location())[#"Table 1"#", “"#"Repeated inventory"#"”"]#" and repeats the named footnote."#footnote(<id-666f6f746e6f74653a736861726564>)

#metadata(none) <id-776f726b666c6f772d6578616d706c65>
#blocktitle[#"Example 1. "#"Expected result"]
#examplebox[
#"The output starts with a PDF header and preserves the document"#"’"#"s visible meaning."

]

#pagebreak(weak: true)

#heading(level: 1)[#"3. "#"Conclusion"] <id-636f6e636c7573696f6e>

#"The final section links back to "#context link(query(<id-6f76657276696577>).first().location())[#"Section 1"#", “"#"Overview"#"”"]#", "#context link(query(<id-666978747572652d696d616765>).first().location())[#"Figure 1"#", “"#"Fixture image"#"”"]#", and "#context link(query(<id-776f726b666c6f772d6578616d706c65>).first().location())[#"Example 1"#", “"#"Expected result"#"”"]#". It also keeps a "#link("https://example.com/final")[#"second external link"]#" in the generated PDF."
