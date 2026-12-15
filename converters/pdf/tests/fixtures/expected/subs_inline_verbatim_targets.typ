#set document(
  title: "verbatim-contexts(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[verbatim-contexts(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"verbatim-contexts(1)"]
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
#_acdc_toc_entry(width, <id-5f6e616d65>, 0, [#"Name"])
#_acdc_toc_entry(width, <id-5f6465736372697074696f6e>, 0, [#"Description"])
#_acdc_toc_entry(width, <id-5f636f706965645f68656164696e67>, 1, [#"Copied "#raw("Heading")], simple: false)
], 3)
#pagebreak()

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"verbatim-contexts - inline targets with substitution controls"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 "#strong[#"Before "#raw("x")#metadata(none)<id-626f6c642d746172676574>#raw("y")#" after"]#"."

#"P02 "#underline[#"Before "#raw("x")#metadata(none)<id-726f6c652d746172676574>#raw("y")#" after"]#"."

#"P03 "#raw("x")#metadata(none)<id-706173732d746172676574>#raw("y")#"."

#"P04 "#raw("anchor:disabled[]Literal")#"."

#"P05 `"#metadata(none)<id-71756f7465732d6f6666>#"Text`."

#"P06 "#raw("first ")#metadata(none)<id-707265777261702d746172676574>#raw("second")#"."

#heading(level: 2)[#"Copied "#metadata(none)<id-68656164696e672d746172676574>#raw("Heading")] <id-5f636f706965645f68656164696e67>

#"P07 Heading body."

#"P08 "#raw("Original")#metadata(none)<id-6475706c6963617465>#raw("")#"."

#pagebreak(weak: true)

#"P09 "#raw("Repeated")#"."

#"See "#context link(query(<id-626f6c642d746172676574>).first().location())[#"Bold"]#", "#context link(query(<id-726f6c652d746172676574>).first().location())[#"Role"]#", "#context link(query(<id-706173732d746172676574>).first().location())[#"Pass"]#", "#context link(query(<id-71756f7465732d6f6666>).first().location())[#"Quotes off"]#", "#context link(query(<id-707265777261702d746172676574>).first().location())[#"Pre-wrap"]#", "#context link(query(<id-68656164696e672d746172676574>).first().location())[#"Heading"]#", and "#context link(query(<id-6475706c6963617465>).first().location())[#"Original"]#"."
