#set document(
  title: "Book Special Section Numbering",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Book Special Section Numbering]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Book Special Section Numbering"]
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
#_acdc_toc_entry(width, <id-5f70726566616365>, 0, [#"Preface"])
#_acdc_toc_entry(width, <id-5f707265666163655f746f706963>, 1, [#"Preface Topic"])
#_acdc_toc_entry(width, <id-5f6162737472616374>, 0, [#"1. "#"Abstract"])
#_acdc_toc_entry(width, <id-5f61627374726163745f746f706963>, 1, [#"1.1. "#"Abstract Topic"])
#_acdc_toc_entry(width, <id-5f64656469636174696f6e>, 0, [#"Dedication"])
#_acdc_toc_entry(width, <id-5f636f6c6f70686f6e>, 0, [#"Colophon"])
#_acdc_toc_entry(width, <id-5f66697273745f63686170746572>, 0, [#"2. "#"First Chapter"])
#_acdc_toc_entry(width, <id-5f66697273745f746f706963>, 1, [#"2.1. "#"First Topic"])
#_acdc_toc_entry(width, <id-5f676c6f7373617279>, 0, [#"Glossary"])
#_acdc_toc_entry(width, <id-5f6269626c696f677261706879>, 0, [#"Bibliography"])
#_acdc_toc_entry(width, <id-5f617070656e6469785f6d6174657269616c>, 0, [#"Appendix A: "#"Appendix Material"])
#_acdc_toc_entry(width, <id-5f617070656e6469785f746f706963>, 1, [#"A.1. "#"Appendix Topic"])
#_acdc_toc_entry(width, <id-5f7365636f6e645f63686170746572>, 0, [#"3. "#"Second Chapter"])
#_acdc_toc_entry(width, <id-5f7365636f6e645f746f706963>, 1, [#"3.1. "#"Second Topic"])
#_acdc_toc_entry(width, <id-5f696e646578>, 0, [#"Index"])
], 15)
#pagebreak()

#pagebreak(weak: true)

#heading(level: 1)[#"Preface"] <id-5f70726566616365>

#heading(level: 2)[#"Preface Topic"] <id-5f707265666163655f746f706963>

#pagebreak(weak: true)

#heading(level: 1)[#"Chapter 1. "#"Abstract"] <id-5f6162737472616374>

#heading(level: 2)[#"1.1. "#"Abstract Topic"] <id-5f61627374726163745f746f706963>

#pagebreak(weak: true)

#heading(level: 1)[#"Dedication"] <id-5f64656469636174696f6e>

#pagebreak(weak: true)

#heading(level: 1)[#"Colophon"] <id-5f636f6c6f70686f6e>

#pagebreak(weak: true)

#heading(level: 1)[#"Chapter 2. "#"First Chapter"] <id-5f66697273745f63686170746572>

#heading(level: 2)[#"2.1. "#"First Topic"] <id-5f66697273745f746f706963>

#pagebreak(weak: true)

#heading(level: 1)[#"Glossary"] <id-5f676c6f7373617279>

#pagebreak(weak: true)

#heading(level: 1)[#"Bibliography"] <id-5f6269626c696f677261706879>

#pagebreak(weak: true)

#heading(level: 1)[#"Appendix A: "#"Appendix Material"] <id-5f617070656e6469785f6d6174657269616c>

#heading(level: 2)[#"A.1. "#"Appendix Topic"] <id-5f617070656e6469785f746f706963>

#pagebreak(weak: true)

#heading(level: 1)[#"Chapter 3. "#"Second Chapter"] <id-5f7365636f6e645f63686170746572>

#heading(level: 2)[#"3.1. "#"Second Topic"] <id-5f7365636f6e645f746f706963>

#"A concealed index term "#metadata(none)<__indexterm-1>#"."

#pagebreak(weak: true)

#heading(level: 1)[#"Index"] <id-5f696e646578>

#let _acdc_index_pages(targets, sequence) = context {
  let occurrences = targets
    .map(target => {
      let location = query(target).last().location()
      (location, counter(page).at(location).first())
    })
    .sorted(key: occurrence => occurrence.first().page())
  if sequence == "page" or sequence == "range" {
    occurrences = occurrences.dedup(key: occurrence => occurrence.last())
  }
  let linked = occurrence => link(
    occurrence.first(),
    counter(page).display(at: occurrence.first()),
  )
  let pages = if sequence == "range" {
    let ranges = ()
    for occurrence in occurrences {
      if ranges.len() > 0 and occurrence.last() == ranges.last().last().last() + 1 {
        let previous = ranges.pop()
        ranges.push((previous.first(), occurrence))
      } else {
        ranges.push((occurrence, occurrence))
      }
    }
    ranges.map(range => if range.first().last() == range.last().last() {
      linked(range.first())
    } else {
      linked(range.first()) + [-] + linked(range.last())
    })
  } else {
    occurrences.map(linked)
  }
  if pages.len() > 0 {
    [, ] + pages.join[, ]
  }
}
#columns(2, gutter: 12pt)[
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("alpha")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
