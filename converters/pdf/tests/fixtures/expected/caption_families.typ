#set document(
  title: "Caption families",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Caption families]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Caption families"]
]
#v(1em)

#"["#"Caption alternative"#"]"#" | missing-caption-image.png"

#metadata(none) <id-696d6167652d64656661756c74>
#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#"Figure 1. "#"image default"]
]

#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#strong[#"Figure π"]#" "#emph[#"prefix"]#" "#link("https://example.org/image?a=1&b=2")[#"Link"]#" & <tag> #[x] \\\\ "#"image custom"]
]

#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#"*Literal* & <tag> #[x] "#"image literal"]
]

#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#"image empty"]
]

#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#"image disabled"]
]

#metadata(none) <id-696d6167652d6166746572>
#block(width: 100%, breakable: false)[
#"["#"Caption alternative"#"]"#" | missing-caption-image.png"
#imagecaption[#"Figure 2. "#"image after"]
]

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7461626c652d64656661756c74>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"table default"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#strong[#"Table π"]#" "#emph[#"prefix"]#" "#link("https://example.org/table?a=1&b=2")[#"Link"]#" & <tag> #[x] \\\\ "#"table custom"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"*Literal* & <tag> #[x] "#"table literal"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"table empty"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"table disabled"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7461626c652d6166746572>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 2. "#"table after"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"B"

])

#raw(block: true, "let value = 1;")

#metadata(none) <id-6c697374696e672d64656661756c74>
#blocktitle[#"Listing 1. "#"listing default"]
#raw(block: true, "let value = 1;")

#blocktitle[#strong[#"Listing π"]#" "#emph[#"prefix"]#" "#link("https://example.org/listing?a=1&b=2")[#"Link"]#" & <tag> #[x] \\\\ "#"listing custom"]
#raw(block: true, "let value = 1;")

#blocktitle[#"*Literal* & <tag> #[x] "#"listing literal"]
#raw(block: true, "let value = 1;")

#blocktitle[#"listing empty"]
#raw(block: true, "let value = 1;")

#blocktitle[#"listing disabled"]
#raw(block: true, "let value = 1;")

#metadata(none) <id-6c697374696e672d6166746572>
#blocktitle[#"Listing 2. "#"listing after"]
#raw(block: true, "let value = 1;")

#examplebox[
#"Example body."

]

#metadata(none) <id-6578616d706c652d64656661756c74>
#blocktitle[#"Example 1. "#"example default"]
#examplebox[
#"Example body."

]

#blocktitle[#strong[#"Example π"]#" "#emph[#"prefix"]#" "#link("https://example.org/example?a=1&b=2")[#"Link"]#" & <tag> #[x] \\\\ "#"example custom"]
#examplebox[
#"Example body."

]

#blocktitle[#"*Literal* & <tag> #[x] "#"example literal"]
#examplebox[
#"Example body."

]

#blocktitle[#"example empty"]
#examplebox[
#"Example body."

]

#blocktitle[#"example disabled"]
#examplebox[
#"Example body."

]

#metadata(none) <id-6578616d706c652d6166746572>
#blocktitle[#"Example 2. "#"example after"]
#examplebox[
#"Example body."

]

#"References: "#context link(query(<id-696d6167652d64656661756c74>).first().location())[#"Figure 1"#", “"#"image default"#"”"]#" / "#context link(query(<id-696d6167652d6166746572>).first().location())[#"Figure 2"]#", "#context link(query(<id-7461626c652d64656661756c74>).first().location())[#"Table 1"#", “"#"table default"#"”"]#" / "#context link(query(<id-7461626c652d6166746572>).first().location())[#"Table 2"]#", "#context link(query(<id-6c697374696e672d64656661756c74>).first().location())[#"Listing 1"#", “"#"listing default"#"”"]#" / "#context link(query(<id-6c697374696e672d6166746572>).first().location())[#"Listing 2"]#", "#context link(query(<id-6578616d706c652d64656661756c74>).first().location())[#"Example 1"#", “"#"example default"#"”"]#" / "#context link(query(<id-6578616d706c652d6166746572>).first().location())[#"Example 2"]#"."
