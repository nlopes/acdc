#set document(
  title: "named-targets(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[named-targets(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#metadata(none) <id-646f63756d656e742d746f70>
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"named-targets(1)"]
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
#_acdc_toc_entry(width, <id-5f6e616d65>, 0, [#"Name"])
#_acdc_toc_entry(width, <id-63686170746572>, 0, [#"Description"])
#_acdc_toc_entry(width, <id-5f6269626c696f677261706879>, 0, [#"Bibliography"])
], 3)
#pagebreak()

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"named-targets - public PDF destinations"

#heading(level: 1)[#"Description"] <id-63686170746572>

#"P01 "#metadata(none)<id-696e6c696e65>#"Text and "#metadata(none)<id-73686f727468616e64>#"short text."

#"P02 "#metadata(none)<id-626f6c64>#strong[#"Bold"]#", "#metadata(none)<id-6974616c6963>#emph[#"Italic"]#", "#metadata(none)<id-6d6f6e6f>#raw("Mono")#", "#metadata(none)<id-6d61726b>#"Mark"#", "#metadata(none)<id-737562>#sub[#"Sub"]#", "#metadata(none)<id-7375706572>#super[#"Sup"]#", "#metadata(none)<id-646f75626c65>#"“"#"Double"#"”"#", and "#metadata(none)<id-73696e676c65>#"‘"#"Single"#"’"#"."

#"P03 "#metadata(none)<id-656d707479>#strong[]#" Empty and "#raw("x")#metadata(none)<id-636f6465>#raw("y")#"."

#"P04 "#metadata(none)<id-636166c3a9>#"Accent and "#metadata(none)<id-746f706963f09f9a80>#"Rocket."

#"P05 "#metadata(none)<id-613a62>#"Colon and "#metadata(none)<id-69642d3633363836313730373436353732>#"Encoded-name collision."

#"P06 "#metadata(none)<id-75726c2d6964>#link("https://example.org")[#"URL"]#", "#metadata(none)<id-6c696e6b2d6964>#link("https://example.org")[#"Link"]#", and "#metadata(none)<id-6d61696c2d6964>#link("mailto:person@example.org")[#"Mail"]#"."

#metadata(none) <id-706172616772617068>
#"P07 Paragraph target."

#metadata(none) <id-6c697374696e67>
#raw(block: true, "P08 Listing target.")

#table(columns: (1fr), align: (left + top), stroke: none, _acdc_cell[#"P09 "#metadata(none)<id-63656c6c>#"Cell target."

])

  - #"P10 "#metadata(none)<id-6974656d>#"List target."

#"P11 "#metadata(none)<id-6475706c6963617465>#"First duplicate."

#"P12 "#"anchor:escaped[]"#"Literal and "#"anchor:raw["#"] raw text."

#metadata(none) <id-6469736372657465>
#heading(level: 2, outlined: false)[#"Discrete heading"]

#"P13 Discrete body."

#heading(level: 1)[#"Bibliography"] <id-5f6269626c696f677261706879>

#[
#set list(marker: box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280"))))
  - #block(width: 100%)[#metadata(none)<id-626f6f6b>#"[book]"#" P14 Book target."]
]

#pagebreak(weak: true)

#"P15 "#"Second duplicate."

#"See "#link(<id-646f63756d656e742d746f70>)[#"Document"]#", "#link(<id-63686170746572>)[#"Chapter"]#", "#link(<id-696e6c696e65>)[#"Inline"]#", "#link(<id-636166c3a9>)[#"Accent"]#", "#link(<id-746f706963f09f9a80>)[#"Rocket"]#", "#link(<id-69642d3633363836313730373436353732>)[#"Collision"]#", "#link(<id-626f6f6b>)[#"Book"]#", and "#link(<id-6475706c6963617465>)[#"First"]#"."
