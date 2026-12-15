#set document(
  title: "AsciiDoc-style table cells",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[AsciiDoc-style table cells]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"AsciiDoc-style table cells"]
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
#_acdc_toc_entry(width, <id-5f6e65737465645f626c6f636b5f636f6e74656e74>, 0, [#"1. "#"Nested block content"])
#_acdc_toc_entry(width, <id-5f63656c6c5f616e645f636f6c756d6e5f6f7665727269646573>, 0, [#"2. "#"Cell and column overrides"])
#_acdc_toc_entry(width, <id-5f7461626c655f73656374696f6e735f616e645f7370616e73>, 0, [#"3. "#"Table sections and spans"])
#_acdc_toc_entry(width, <id-5f6e65737465645f68656164696e67735f616e645f7265666572656e636573>, 0, [#"4. "#"Nested headings and references"])
#_acdc_toc_entry(width, <id-5f61667465725f7468655f7461626c65>, 0, [#"5. "#"After the table"])
], 5)
#pagebreak()

#show: body => block(width: 100%, body + parbreak())
#heading(level: 1)[#"1. "#"Nested block content"] <id-5f6e65737465645f626c6f636b5f636f6e74656e74>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"First paragraph with "#strong[#"bold"]#", "#emph[#"italic"]#", "#link("https://example.com")[#"a link"]#", and inherited."

#"Second paragraph."

  - #"Unordered item one"
  - #"Unordered item two"

#callout("note")[
#"A simple admonition."

]

#raw(block: true, "fn main() {}")

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Plain neighbour"

], table.cell(x: 0, y: 1, stroke: _acdc_border)[#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"Ordered item one"
  + #block(width: 100%)[#"Ordered item two"

    #block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description"]
    ]

  ]
]

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Nested A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Nested B"

])

], table.cell(x: 1, y: 1, stroke: _acdc_border)[#"Second plain neighbour"

])

#heading(level: 1)[#"2. "#"Cell and column overrides"] <id-5f63656c6c5f616e645f636f6c756d6e5f6f7665727269646573>

#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Column-level AsciiDoc paragraph."

  - #"Nested item"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Cell-level AsciiDoc paragraph."

#callout("tip")[
#"Nested tip."

]

], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"Cell-level AsciiDoc overrides literal."

  - #"Another nested item"

], table.cell(x: 0, y: 1, stroke: _acdc_border)[#"Default overrides AsciiDoc."

], table.cell(x: 1, y: 1, stroke: _acdc_border)[#"Default remains simple."

], table.cell(x: 2, y: 1, stroke: _acdc_border)[#raw(block: false, "Literal overrides AsciiDoc: *bold* {outer-value}")], table.cell(x: 0, y: 2, stroke: _acdc_border)[#raw(block: false, "Literal overrides AsciiDoc: *bold* {outer-value}")], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"AsciiDoc overrides default."

#raw(block: true, "literal block")

], table.cell(x: 2, y: 2, stroke: _acdc_border)[#"Default overrides literal."

])

#heading(level: 1)[#"3. "#"Table sections and spans"] <id-5f7461626c655f73656374696f6e735f616e645f7370616e73>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Header "#strong[#"bold"]

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Header inherited"

]]), table.cell(x: 0, y: 1, colspan: 2, stroke: _acdc_after_header)[#"Colspan paragraph."

  - #"Colspan item"

], table.cell(x: 0, y: 2, rowspan: 2, stroke: _acdc_border)[#"Rowspan paragraph."

#callout("warning")[
#"Rowspan warning."

]

], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"Beside rowspan"

], table.cell(x: 1, y: 3, stroke: _acdc_border)[#"Below rowspan"

], table.footer(repeat: false, table.cell(x: 0, y: 4, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Footer paragraph one."

#"Footer paragraph two."

], table.cell(x: 1, y: 4, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Footer paragraph."

  - #"Footer item"

]))

#heading(level: 1)[#"4. "#"Nested headings and references"] <id-5f6e65737465645f68656164696e67735f616e645f7265666572656e636573>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Cell sees inherited."

#heading(level: 1, outlined: false, bookmarked: false)[#"1. "#"Same-level cell heading"] <id-63656c6c2d68656164696e67>

#"Cell heading text."

#heading(level: 2, outlined: false, bookmarked: false)[#"1.1. "#"Generated cell child"] <id-5f67656e6572617465645f63656c6c5f6368696c64>

#"Cell child text."

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Sibling sees inherited."

])

#heading(level: 1)[#"5. "#"After the table"] <id-5f61667465725f7468655f7461626c65>

#"Outer content sees inherited."

#"See "#context link(query(<id-63656c6c2d68656164696e67>).first().location())[#"Same-level cell heading"]#" and "#context link(query(<id-5f67656e6572617465645f63656c6c5f6368696c64>).first().location())[#"Generated cell child"]#"."
