#set document(
  title: "Block anchor coverage",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Block anchor coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Block anchor coverage"]
]
#v(1em)

#heading(level: 1)[#"Section"] <id-73656374696f6e2d6964>

#metadata(none) <id-7061726167726170682d6964>
#"A paragraph."

#metadata(none) <id-64656c696d697465642d6964>
#raw(block: true, "listing")

#metadata(none) <id-6f7264657265642d6964>
#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"ordered"
]

#metadata(none) <id-756e6f7264657265642d6964>
  - #"unordered"

#metadata(none) <id-6465736372697074696f6e2d6964>
#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"definition"]
]

#raw(block: true, "code (1)")

#metadata(none) <id-63616c6c6f75742d6964>
#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"callout"],
)

#metadata(none) <id-61646d6f6e6974696f6e2d6964>
#callout("note")[
#"admonition"

]

#metadata(none) <id-636f6d706f756e642d61646d6f6e6974696f6e2d6964>
#callout("note")[
#metadata(none) <id-696e6e65722d7061726167726170682d6964>
#"Inner paragraph."

]

#metadata(none) <id-696d6167652d6964>
#"["#"Missing image"#"]"#" | missing.png"

#metadata(none) <id-766964656f2d6964>
#"► "#link("video.mp4")[#"video.mp4"]#" "#emph[#"(video)"]


#metadata(none) <id-617564696f2d6964>
#"► "#link("audio.mp3")[#"audio.mp3"]#" "#emph[#"(audio)"]


#metadata(none) <id-7468656d617469632d6964>
#hr()

#metadata(none) <id-706167652d6964>
#pagebreak(weak: true)

#metadata(none) <id-746f632d6964>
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
#_acdc_toc_entry(width, <id-73656374696f6e2d6964>, 0, [#"Section"])
], 1)
#pagebreak()

#metadata(none) <id-64697363726574652d6964>
#heading(level: 2, outlined: false)[#"Discrete"]
