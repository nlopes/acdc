#set document(
  title: "AsciiDoc-style table cells",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[AsciiDoc-style table cells]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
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
#let callout(kind, body) = pad(left: 0pt, block(width: 100%, inset: (x: 12pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: 12pt, align: (x, _) => if x == 0 { center + horizon } else { left + top }, text(fill: rgb("#111111"), weight: 700, upper(kind)), grid.cell(stroke: (left: 0.75pt + rgb("#e5e7eb")), inset: (left: 12pt), body))))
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
#_acdc_toc_entry(width, <id-5f6e65737465645f626c6f636b5f636f6e74656e74>, 0, [#"1. "#"Nested block content"])
#_acdc_toc_entry(width, <id-5f63656c6c5f616e645f636f6c756d6e5f6f7665727269646573>, 0, [#"2. "#"Cell and column overrides"])
#_acdc_toc_entry(width, <id-5f7461626c655f73656374696f6e735f616e645f7370616e73>, 0, [#"3. "#"Table sections and spans"])
#_acdc_toc_entry(width, <id-5f6e65737465645f68656164696e67735f616e645f7265666572656e636573>, 0, [#"4. "#"Nested headings and references"])
#_acdc_toc_entry(width, <id-5f61667465725f7468655f7461626c65>, 0, [#"5. "#"After the table"])
], 5)
#pagebreak()

#show: body => block(width: 100%, body + parbreak())
#heading(level: 1)[#"1. "#"Nested block content"] <id-5f6e65737465645f626c6f636b5f636f6e74656e74>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"First paragraph with "#strong[#"bold"]#", "#emph[#"italic"]#", "#link("https://example.com")[#"a link"]#", and inherited."

#"Second paragraph."

  - #"Unordered item one"
  - #"Unordered item two"

#callout("note")[
#"A simple admonition."

]

#raw(block: true, "fn main() {}")

], _acdc_cell[#"Plain neighbour"

], _acdc_cell[#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"Ordered item one"
  + #block(width: 100%)[#"Ordered item two"

    #block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description"]
    ]

  ]
]

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Nested A"

], _acdc_cell[#"Nested B"

])

], _acdc_cell[#"Second plain neighbour"

])

#heading(level: 1)[#"2. "#"Cell and column overrides"] <id-5f63656c6c5f616e645f636f6c756d6e5f6f7665727269646573>

#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, _acdc_cell[#"Column-level AsciiDoc paragraph."

  - #"Nested item"

], _acdc_cell[#"Cell-level AsciiDoc paragraph."

#callout("tip")[
#"Nested tip."

]

], _acdc_cell[#"Cell-level AsciiDoc overrides literal."

  - #"Another nested item"

], _acdc_cell[#"Default overrides AsciiDoc."

], _acdc_cell[#"Default remains simple."

], _acdc_cell[#raw(block: false, "Literal overrides AsciiDoc: *bold* {outer-value}")], _acdc_cell[#raw(block: false, "Literal overrides AsciiDoc: *bold* {outer-value}")], _acdc_cell[#"AsciiDoc overrides default."

#raw(block: true, "literal block")

], _acdc_cell[#"Default overrides literal."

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

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Cell sees inherited."

#heading(level: 1, outlined: false, bookmarked: false)[#"1. "#"Same-level cell heading"] <id-63656c6c2d68656164696e67>

#"Cell heading text."

#heading(level: 2, outlined: false, bookmarked: false)[#"1.1. "#"Generated cell child"] <id-5f67656e6572617465645f63656c6c5f6368696c64>

#"Cell child text."

], _acdc_cell[#"Sibling sees inherited."

])

#heading(level: 1)[#"5. "#"After the table"] <id-5f61667465725f7468655f7461626c65>

#"Outer content sees inherited."

#"See "#context link(query(<id-63656c6c2d68656164696e67>).first().location())[#"Same-level cell heading"]#" and "#context link(query(<id-5f67656e6572617465645f63656c6c5f6368696c64>).first().location())[#"Generated cell child"]#"."
