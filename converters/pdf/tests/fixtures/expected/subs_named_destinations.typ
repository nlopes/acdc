#set document(
  title: "named-contexts(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[named-contexts(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"named-contexts(1)"]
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
#_acdc_toc_entry(width, <id-5f6465736372697074696f6e>, 0, [#"Description"])
#_acdc_toc_entry(width, <id-5f636f706965645f7469746c65>, 1, [#"Copied "#"Title"], simple: false)
#_acdc_toc_entry(width, <id-5f7265666572656e636573>, 0, [#"References"])
], 4)
#pagebreak()

#show: body => block(width: 100%, body + parbreak())
#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"named-contexts - PDF destination ownership"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 Body content."

#heading(level: 2)[#"Copied "#metadata(none)<id-68656164696e672d746172676574>#"Title"] <id-5f636f706965645f7469746c65>

#"P02 Heading body."

#{
  // Slice highlighted text without discarding its syntax styles.
  let code-slice(body, start, end) = {
    if body.has("text") {
      let size = body.text.len()
      (text(body.text.slice(calc.min(start, size), calc.min(end, size))), size)
    } else if body.has("children") {
      let offset = 0
      let parts = []
      for child in body.children {
        let (part, size) = code-slice(child, calc.max(0, start - offset), calc.max(0, end - offset))
        parts += part
        offset += size
      }
      (parts, offset)
    } else if body.has("child") {
      let (child, size) = code-slice(body.child, start, end)
      (body.func()(child, body.styles), size)
    } else {
      ([], 0)
    }
  }
  let links = (
    ((5, 5, body => [#metadata(none)<id-636f64652d746172676574>] + []), ),
  )
  let code-links(line) = {
    let start = 0
    let body = []
    for (from, to, make-link) in links.at(line.number - 1, default: ()) {
      body += code-slice(line.body, start, from).first()
      body += make-link(code-slice(line.body, from, to).first())
      start = to
    }
    body + code-slice(line.body, start, line.text.len()).first()
  }
  show raw.line: line => code-links(line)
  raw(block: true, "P03 xy.")
}
#"P04 anchor:disabled[]Literal target."

#"P05 [#not-formatted]*Literal formatting*."

#heading(level: 1)[#"References"] <id-5f7265666572656e636573>

#"P06 See "#link(<id-68656164696e672d746172676574>)[#"Heading"]#" and "#link(<id-636f64652d746172676574>)[#"Code"]#"."
