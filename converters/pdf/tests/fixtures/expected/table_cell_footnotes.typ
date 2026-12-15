#set document(
  title: "Cell footnotes",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Cell footnotes]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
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
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Cell footnotes"]
]
#v(1em)

#"Outer "#counter(footnote).update(0)#footnote[#"Outernote."]<id-666f6f746e6f74653a73616d65>#" and "#footnote(<id-666f6f746e6f74653a73616d65>)#"."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"First "#counter(footnote).update(1)#footnote[#"Firstnote."]<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d32>#" and "#footnote(<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d32>)#"."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Nested "#counter(footnote).update(2)#footnote[#"Nestednote."]<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d33>#" and "#footnote(<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d33>)#"."

])

#"Parent again "#footnote(<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d32>)#"."

], table.cell(x: 0, y: 1, stroke: _acdc_border)[#"Second "#counter(footnote).update(3)#footnote[#"Secondnote."]<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d34>#" and "#footnote(<id-666f6f746e6f74653a616364632d63656c6c2d666f6f746e6f74652d34>)#"."

])

#"Outer again "#footnote(<id-666f6f746e6f74653a73616d65>)#" and "#counter(footnote).update(4)#footnote[#"Afternote."]<id-666f6f746e6f74653a6166746572>#"."

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Normal "#footnote(<id-666f6f746e6f74653a73616d65>)

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Normal "#counter(footnote).update(5)#footnote[#"Normalnote."]<id-666f6f746e6f74653a6e6f726d616c>

])

#"Normal again "#footnote(<id-666f6f746e6f74653a6e6f726d616c>)#"."
