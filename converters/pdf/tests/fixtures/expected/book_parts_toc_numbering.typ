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
#show heading.where(level: 3): set text(size: 14pt)
#show heading.where(level: 4): set text(size: 12pt)
#show heading.where(level: 5): set text(size: 11pt)
#show heading.where(level: 6): set text(size: 10pt)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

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
#let _acdc_toc_entry(width, target, depth, body, simple: true) = link(target, {
  let indent = depth * 1.25em
  let number = counter(page).display(at: target)
  // Reserve two half-em gutters. Keep the grid for rich, tall or wrapping titles.
  let row = if simple {
    let title = measure(body)
    let page = measure(number)
    if title.height <= page.height {
      let space = width - title.width - (indent + 1em).to-absolute() - page.width
      (space: space, short: title.height < page.height)
    }
  }
  if row != none and row.space > (1em).to-absolute() {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Match the grid's top alignment for shorter titles such as inline code.
      set box(baseline: top) if row.short
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader(row.space)
      h(0.5em)
      if row.short { box(number) } else { number }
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
#_acdc_toc_entry(width, <id-5f666f756e646174696f6e73>, 0, [#"I: "#"Foundations"])
#_acdc_toc_entry(width, <id-5f66697273745f63686170746572>, 1, [#"1. "#"First Chapter"])
#_acdc_toc_entry(width, <id-5f66697273745f746f706963>, 2, [#"1.1. "#"First Topic"])
#_acdc_toc_entry(width, <id-5f6170706c69636174696f6e73>, 0, [#"II: "#"Applications"])
#_acdc_toc_entry(width, <id-5f7365636f6e645f63686170746572>, 1, [#"2. "#"Second Chapter"])
#_acdc_toc_entry(width, <id-5f7365636f6e645f746f706963>, 2, [#"2.1. "#"Second Topic"])
], 6)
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
