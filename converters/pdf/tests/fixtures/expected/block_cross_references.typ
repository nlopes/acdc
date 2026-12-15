#set document(
  title: "Cross-reference coverage",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Cross-reference coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Cross-reference coverage"]
]
#v(1em)

#text(size: 1.25em)[#"See "#context link(query(<id-73656374696f6e2d6964>).first().location())[#"Section Title"]#", "#context link(query(<id-7061726167726170682d6964>).first().location())[#"Paragraph Title"]#", "#context link(query(<id-6c697374696e672d6964>).first().location())[#"Listing Title"]#", "#context link(query(<id-6c69746572616c2d6964>).first().location())[#"Literal Title"]#", "#context link(query(<id-736f757263652d6964>).first().location())[#"Source Title"]#", "#context link(query(<id-6578616d706c652d6964>).first().location())[#"Example Title"]#", "#context link(query(<id-6f70656e2d6964>).first().location())[#"Open Title"]#", "#context link(query(<id-736964656261722d6964>).first().location())[#"Sidebar Title"]#", "#context link(query(<id-71756f74652d6964>).first().location())[#"Quote Title"]#", "#context link(query(<id-76657273652d6964>).first().location())[#"Verse Title"]#", "#context link(query(<id-706173737468726f7567682d6964>).first().location())[#"Passthrough Title"]#", "#context link(query(<id-7374656d2d6964>).first().location())[#"Stem Title"]#", "#context link(query(<id-7461626c652d6964>).first().location())[#"Table "#strong[#"Title"]]#", "#context link(query(<id-6f7264657265642d6964>).first().location())[#"Ordered List Title"]#", "#context link(query(<id-756e6f7264657265642d6964>).first().location())[#"Unordered List Title"]#", "#context link(query(<id-6465736372697074696f6e2d6964>).first().location())[#"Description List Title"]#", "#context link(query(<id-63616c6c6f75742d6964>).first().location())[#"Callout List Title"]#", "#context link(query(<id-61646d6f6e6974696f6e2d6964>).first().location())[#"Admonition "#strong[#"Title"]]#", "#context link(query(<id-696d6167652d6964>).first().location())[#"Image Title"]#", "#context link(query(<id-766964656f2d6964>).first().location())[#"Video Title"]#", "#context link(query(<id-617564696f2d6964>).first().location())[#"Audio Title"]#", "#context link(query(<id-7468656d617469632d6964>).first().location())[#"Thematic Title"]#", "#context link(query(<id-706167652d6964>).first().location())[#"Page Title"]#", and "#context link(query(<id-64697363726574652d6964>).first().location())[#"Discrete Title"]#"."]

#"See also "#context link(query(<id-637573746f6d2d6c697374696e672d6964>).first().location())[#"Custom Listing"]#" and "#context link(query(<id-7465726d2d6964>).first().location())[#"[term-id]"]#"."

#heading(level: 1)[#"Section Title"] <id-73656374696f6e2d6964>

#metadata(none) <id-7061726167726170682d6964>
#blocktitle[#"Paragraph Title"]
#"Paragraph body."

#metadata(none) <id-6c697374696e672d6964>
#blocktitle[#"Listing Title"]
#raw(block: true, "listing")

#metadata(none) <id-637573746f6d2d6c697374696e672d6964>
#blocktitle[#"Ignored Listing Title"]
#raw(block: true, "custom listing")

#metadata(none) <id-736f757263652d6964>
#blocktitle[#"Source Title"]
#raw(block: true, "fn main() {}")

#metadata(none) <id-6c69746572616c2d6964>
#blocktitle[#"Literal Title"]
#raw(block: true, "literal")

#metadata(none) <id-6578616d706c652d6964>
#blocktitle[#"Example 1. "#"Example Title"]
#examplebox[
#"Example body."

]

#metadata(none) <id-6f70656e2d6964>
#blocktitle[#"Open Title"]
#"Open body."

#metadata(none) <id-736964656261722d6964>
#sidebarbox[
#sidebartitle[#"Sidebar Title"]
#"Sidebar body."

]

#metadata(none) <id-71756f74652d6964>
#blocktitle[#"Quote Title"]
#blockquote[
#"Quote body."

]

#metadata(none) <id-76657273652d6964>
#blocktitle[#"Verse Title"]
#verse[#"Verse line."]

#metadata(none) <id-706173737468726f7567682d6964>
#block(width: 100%)[#raw(block: false, "passthrough")]

#metadata(none) <id-7374656d2d6964>
#blocktitle[#"Stem Title"]
#block[#"x = 1"]

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7461626c652d6964>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Table "#strong[#"Title"]]
]
#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Cell"

])

#metadata(none) <id-6f7264657265642d6964>
#blocktitle[#"Ordered List Title"]
#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"ordered"
]

#metadata(none) <id-756e6f7264657265642d6964>
#blocktitle[#"Unordered List Title"]
  - #"unordered"

#metadata(none) <id-6465736372697074696f6e2d6964>
#blocktitle[#"Description List Title"]
#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"definition"]
]

#raw(block: true, "code (1)")

#metadata(none) <id-63616c6c6f75742d6964>
#blocktitle[#"Callout List Title"]
#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"callout"],
)

#metadata(none) <id-61646d6f6e6974696f6e2d6964>
#callout("note")[
#admonitiontitle[#"Admonition "#strong[#"Title"]]
#"note"

]

#metadata(none) <id-696d6167652d6964>
#block(width: 100%, breakable: false)[
#"["#"Missing image"#"]"#" | missing.png"
#imagecaption[#"Figure 1. "#"Image Title"]
]

#metadata(none) <id-766964656f2d6964>
#"► "#link("video.mp4")[#"video.mp4"]#" "#emph[#"(video)"]
#imagecaption[#"Video Title"]


#metadata(none) <id-617564696f2d6964>
#"► "#link("audio.mp3")[#"audio.mp3"]#" "#emph[#"(audio)"]
#imagecaption[#"Audio Title"]


#metadata(none) <id-7468656d617469632d6964>
#hr()

#metadata(none) <id-706167652d6964>
#pagebreak(weak: true)

#metadata(none) <id-64697363726574652d6964>
#heading(level: 2, outlined: false)[#"Discrete Title"]

#metadata(none) <id-7465726d2d6964>
#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Definition"]
]

#"Paragraph with "#metadata(none)<id-696e6c696e652d6669727374>#"one anchor and "#metadata(none)<id-696e6c696e652d7365636f6e64>#"a second anchor."

  - #"List item with "#metadata(none)<id-696e6c696e652d6c697374>#"an anchor."

#"See "#context link(query(<id-696e6c696e652d6669727374>).first().location())[#"Inline First"]#", "#context link(query(<id-696e6c696e652d7365636f6e64>).first().location())[#"Inline Second"]#", and "#context link(query(<id-696e6c696e652d6c697374>).first().location())[#"Inline List"]#"."
