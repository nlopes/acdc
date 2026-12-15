#set document(
  title: "Anchor macros",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Anchor macros]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Anchor macros"]
]
#v(1em)

#"See "#context link(query(<id-746172676574>).first().location())[#"Target "#strong[#"label"]]#", "#context link(query(<id-656d707479>).first().location())[#"[empty]"]#", "#context link(query(<id-657870616e646564>).first().location())[#"Expanded label"]#", "#context link(query(<id-62756c6c6574>).first().location())[#"Bullet label"]#", "#context link(query(<id-7465726d>).first().location())[#"Term label"]#", "#context link(query(<id-63656c6c>).first().location())[#"Cell label"]#", and "#context link(query(<id-6e6f7465>).first().location())[#"Note label"]#"."

#metadata(none)<id-746172676574>#"Destination text."

#metadata(none)<id-656d707479>#"Empty label."

#metadata(none)<id-657870616e646564>#"Expanded target."

  - #block(width: 100%)[#metadata(none)<id-62756c6c6574>#"List item."

    #block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#metadata(none)<id-7465726d>#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description."]
    ]

  ]

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#metadata(none)<id-63656c6c>#"Cell text."

])

#"Text "#counter(footnote).update(0)#footnote[#metadata(none)<id-6e6f7465>#"Footnote body."]#"."

#context link(query(<id-746172676574>).first().location())[#"Before "#metadata(none)<id-787265662d6c6162656c>#"after"]#"."

#link("https://example.org")[#"Before "#metadata(none)<id-75726c2d6c6162656c>#"after"]#"."

#"See "#context link(query(<id-787265662d6c6162656c>).first().location())[#"Inner label"]#" and "#context link(query(<id-75726c2d6c6162656c>).first().location())[#"URL label"]#"."

#metadata(none)<id-6669727374>#metadata(none)<id-7365636f6e64>#"Adjacent anchors."

#"See "#context link(query(<id-6669727374>).first().location())[#"First"]#", "#context link(query(<id-7365636f6e64>).first().location())[#"Second"]#", and "#context link(query(<id-746172676574>).first().location())[#"Target "#strong[#"label"]]#"."
