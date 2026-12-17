#set document(
  title: "Book TOC Numbering",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Book TOC Numbering]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show heading: set text(font: ("IBM Plex Serif", "Noto Color Emoji"), weight: 700, fill: rgb("#000000"))
#show heading.where(level: 1): set text(size: 24pt)
#show heading.where(level: 2): set text(size: 18pt)
#show link: set text(fill: rgb("#2563eb"))

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#page(header: none, footer: none)[
#v(30%)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Book TOC Numbering"]
]
]

#set page(numbering: "1")
#counter(page).update(1)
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
#let _acdc_toc(rows, wrapped: 0) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry and a second line for long titles so the
  // following pages start close to their final positions. With the
  // default article theme the 24th row starts a second page.
  if query(here()).len() > 0 {
    let width = region.width
    for entry in rows {
      link(entry.label, {
        let indent = entry.depth * 1.25em
        let body = entry.body
        let number = counter(page).display(at: entry.label)
        // Measure at the width the grid gives an automatic column, after
        // reserving the two half-em gutters. A narrow page can force both
        // columns to shrink. Leave that case and rich titles to the grid.
        let row = if entry.at("simple", default: true) {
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
    }
  } else if rows.len() >= 24 {
    block[0] * (rows.len() - wrapped)
    if wrapped > 0 { block[0 #linebreak() 0] * wrapped }
  }
})
#_acdc_toc((
..{(
  (label: <id-5f666f756e646174696f6e73>, depth: 0, body: [#"I: "#"Foundations"]),
  (label: <id-5f66697273745f63686170746572>, depth: 1, body: [#"1. "#"First Chapter"]),
  (label: <id-5f66697273745f746f706963>, depth: 2, body: [#"1.1. "#"First Topic"]),
  (label: <id-5f6170706c69636174696f6e73>, depth: 0, body: [#"II: "#"Applications"]),
  (label: <id-5f7365636f6e645f63686170746572>, depth: 1, body: [#"2. "#"Second Chapter"]),
  (label: <id-5f7365636f6e645f746f706963>, depth: 2, body: [#"2.1. "#"Second Topic"]),
)},
))
#pagebreak()

#pagebreak(weak: true)

#heading(level: 1)[#"Volume I: "#"Foundations"] <id-5f666f756e646174696f6e73>

#pagebreak(weak: true)

#block(width: 100%)[
#heading(level: 1)[#"Unit 1. "#"First Chapter"] <id-5f66697273745f63686170746572>

#heading(level: 2)[#"1.1. "#"First Topic"] <id-5f66697273745f746f706963>

#"First chapter body."


]

#pagebreak(weak: true)

#heading(level: 1)[#"Volume II: "#"Applications"] <id-5f6170706c69636174696f6e73>

#pagebreak(weak: true)

#block(width: 100%)[
#heading(level: 1)[#"Unit 2. "#"Second Chapter"] <id-5f7365636f6e645f63686170746572>

#heading(level: 2)[#"2.1. "#"Second Topic"] <id-5f7365636f6e645f746f706963>

#"Second chapter body."


]
