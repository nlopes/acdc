#set document(
  title: "Index terms in titles and references",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Index terms in titles and references]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Index terms in titles and references"]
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
#_acdc_toc_entry(width, <id-736f75726365>, 0, [#"Source "#"Source term"], simple: false)
#_acdc_toc_entry(width, <id-5f696e6465785f696e6465785f7469746c655f7465726d>, 0, [#"Index "#"Index title term"], simple: false)
], 2)
#pagebreak()

#heading(level: 1)[#"Source "#metadata(none)<__indexterm-1>#"Source term"] <id-736f75726365>

#"An automatic reference does not add an occurrence: "#link(<id-736f75726365>)[#"Source "#"Source term"]#"."

#"An explicit reference does: "#link(<id-736f75726365>)[#"Explicit "#metadata(none)<__indexterm-2>#"Explicit term"]#"."

#heading(level: 1)[#"Index "#metadata(none)<__indexterm-3>#"Index title term"] <id-5f696e6465785f696e6465785f7469746c655f7465726d>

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
#text(weight: "bold")[#"E"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Explicit term")#_acdc_index_pages((<__indexterm-2>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"I"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Index title term")#_acdc_index_pages((<__indexterm-3>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Source term")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
