#set document(
  title: "Footnote coverage",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Footnote coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let _acdc_cell = table.cell.with(stroke: _acdc_border)
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Footnote coverage"]
]
#v(1em)

#text(size: 1.25em)[#"An unnamed marker."#counter(footnote).update(0)#footnote[#"Anonymous note."]]

#"A single definition."#counter(footnote).update(1)#footnote[#"Single note."]<id-666f6f746e6f74653a73696e676c65>

#"A single reference."#footnote(<id-666f6f746e6f74653a73696e676c65>)

#"A multiple definition."#counter(footnote).update(2)#footnote[#"Multiple note."]<id-666f6f746e6f74653a6d756c7469706c65>

#"Multiple reference one."#footnote(<id-666f6f746e6f74653a6d756c7469706c65>)

#"Multiple reference two."#footnote(<id-666f6f746e6f74653a6d756c7469706c65>)

#heading(level: 1)[#"Heading "#counter(footnote).update(3)#footnote[#"Title note."]<id-666f6f746e6f74653a7469746c65>] <id-5f68656164696e67>

#"A "#strong[#"formatted "#counter(footnote).update(4)#footnote[#"Formatted note."]<id-666f6f746e6f74653a666f726d6174746564>]#"."

#table(columns: (1fr), align: (left + top), stroke: none, _acdc_cell[#"Cell "#counter(footnote).update(5)#footnote[#"Cell note."]<id-666f6f746e6f74653a63656c6c>

])

  - #"Item "#counter(footnote).update(6)#footnote[#"List note."]<id-666f6f746e6f74653a6c697374>

#"References "#footnote(<id-666f6f746e6f74653a7469746c65>)#", "#footnote(<id-666f6f746e6f74653a666f726d6174746564>)#", "#footnote(<id-666f6f746e6f74653a63656c6c>)#", and "#footnote(<id-666f6f746e6f74653a6c697374>)#"."
