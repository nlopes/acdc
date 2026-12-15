#set document(
  title: "inline-links(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[inline-links(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#set raw(theme: "/assets/highlight.tmTheme")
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
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"inline-links(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"inline-links - clickable links inside inline code"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 "#metadata(none)<id-6c6162656c2d6964>#link("https://example.org/label")[#raw("Label")]#raw("")#"."

#"P02 "#raw("Before ")#link("https://example.org/site")[#raw("Site")]#raw(" after")#"."

#"P03 "#link("mailto:person@example.org")[#raw("Mail")]#raw("")#"."

#"P04 "#link("mailto:person@example.org?subject=Subject&body=Body")[#raw("Mail query")]#raw("")#"."

#"P05 "#link("https://example.org/bare")[#raw("https://example.org/bare")]#raw("")#"."

#"P06 "#link("https://example.org/bracketed")[#raw("https://example.org/bracketed")]#raw("")#"."

#"P07 "#context link(query(<id-64657374696e6174696f6e>).first().location())[#raw("Here")]#raw("")#"."

#"P08 "#context link(query(<id-64657374696e6174696f6e>).first().location())[#raw("Target")]#raw("")#"."

#"P09 "#link("other.pdf#chapter")[#raw("Other")]#raw("")#"."

#"P10 "#link("other.pdf#chapter")[#raw("other.pdf")]#raw("")#"."

#"P11 "#metadata(none)<id-666f726d61747465642d6964>#strong[#link("https://example.org/formatted")[#raw("Bold")]]#link("https://example.org/formatted")[#raw(" and ")]#emph[#link("https://example.org/formatted")[#raw("Italic")]]#raw("")#"."

#"P12 "#link("https://example.org/outer")[#raw("Outer ")]#link("https://example.org/inner")[#raw("Inner")]#link("https://example.org/outer")[#raw(" tail")]#raw("")#"."

#"P13 "#link("https://example.org/anchor")[#raw("Before ")]#metadata(none)<id-6c6162656c2d746172676574>#link("https://example.org/anchor")[#raw("after")]#raw("")#"."

#"P14 "#metadata(none)<id-656d7074792d6c6162656c2d6964>#link("https://example.org/empty")[#raw("https://example.org/empty")]#raw("")#"."

#"P15 "#raw("https://example.org/escaped[Literal]")#" and "#raw("https://example.org/raw[Raw]")#"."

#"P16 "#link("https://example.org/one")[#raw("One")]#link("https://example.org/two")[#raw("Two")]#raw("")#"."

#"P17 "#metadata(none)<id-6475706c6963617465>#link("https://example.org/first")[#raw("First")]#raw("")#"."

  - #"P18 "#link("https://example.org/item")[#raw("Item")]#raw("")#"."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"P19 "#link("https://example.org/cell")[#raw("Cell")]#raw("")#"."

])

#heading(level: 1)[#"Target"] <id-64657374696e6174696f6e>

#"P20 Target body."

#pagebreak(weak: true)

#"P21 "#link("https://example.org/second")[#raw("Second")]#raw("")#"."

#"See "#context link(query(<id-6c6162656c2d6964>).first().location())[#"Label ID"]#", "#context link(query(<id-666f726d61747465642d6964>).first().location())[#"Formatted ID"]#", "#context link(query(<id-6c6162656c2d746172676574>).first().location())[#"Anchor ID"]#", "#context link(query(<id-656d7074792d6c6162656c2d6964>).first().location())[#"Empty label"]#", and "#context link(query(<id-6475706c6963617465>).first().location())[#"First ID"]#"."

#"P22 "#link("https://example.org/query?x=1&y=2")[#raw("Query")]#raw("")#"."
