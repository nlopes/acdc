#set document(
  title: "Table alignment",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Table alignment]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Table alignment"]
]
#v(1em)

#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Default left alignment"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Default left"

], _acdc_cell[#"A wider second cell"

])

]

#align(center)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 2. "#"Explicit center alignment"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Explicit center"

], _acdc_cell[#"A wider second cell"

])

]
]

#align(right)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 3. "#"Explicit right alignment"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Explicit right"

], _acdc_cell[#"A wider second cell"

])

]
]

#align(center)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 4. "#"Role attribute alignment"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Role attribute"

], _acdc_cell[#"A wider second cell"

])

]
]

#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 5. "#"Alignment attribute takes precedence over role"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Attribute left"

], _acdc_cell[#"A wider second cell"

])

]

#align(right)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 6. "#"Invalid alignment falls through to role"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Fallback right"

], _acdc_cell[#"A wider second cell"

])

]
]

#align(center)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 7. "#"Blank alignment falls through to role"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Fallback center"

], _acdc_cell[#"A wider second cell"

])

]
]

#align(center)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 8. "#"Alignment values are case-sensitive"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Case fallback center"

], _acdc_cell[#"A wider second cell"

])

]
]

#align(right)[
#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 9. "#"Last valid alignment role wins"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Last role right"

], _acdc_cell[#"A wider second cell"

])

]
]

#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 10. "#"Float attribute does not float in print"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Float ignored"

], _acdc_cell[#"A wider second cell"

])

]

#block(width: 45%)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 11. "#"Float-style role does not float in print"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Float role ignored"

], _acdc_cell[#"A wider second cell"

])

]

#context {
let acdc-table-body = [
#table(columns: 2, align: (left + top, left + top), stroke: none, _acdc_cell[#"Auto"

], _acdc_cell[#"Width"

])

]
align(center, [
#context block(width: measure(acdc-table-body).width)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 12. "#"Centered content-sized autowidth"]
]
]
#acdc-table-body
])
}

#context {
let acdc-table-body = [
#table(columns: 2, align: (left + top, left + top), stroke: none, _acdc_cell[#"Auto"

], _acdc_cell[#"Width"

])

]
align(right, [
#context block(width: measure(acdc-table-body).width)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 13. "#"Right-aligned content-sized autowidth"]
]
]
#acdc-table-body
])
}

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 14. "#"Full-width alignment has no visible effect"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, _acdc_cell[#"Full"

], _acdc_cell[#"Width"

])
