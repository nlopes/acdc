#set document(
  title: "Table coverage",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Table coverage]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Table coverage"]
]
#v(1em)

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Declared header"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Name"

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Value"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"one"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"two"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 2. "#"Body only"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"two"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 3. "#"Spans"]
]
#table(columns: (1fr, 1fr, 1fr, 1fr), align: (left + top, left + top, left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, colspan: 2, stroke: _acdc_header_border)[#tableheader[#"Header"

]], table.cell(x: 2, y: 0, stroke: _acdc_header_border)[#tableheader[#"H3"

]], table.cell(x: 3, y: 0, stroke: _acdc_header_border)[#tableheader[#"H4"

]]), table.cell(x: 0, y: 1, colspan: 2, rowspan: 2, stroke: _acdc_after_header)[#"Combined"

], table.cell(x: 2, y: 1, stroke: _acdc_after_header)[#"Top 3"

], table.cell(x: 3, y: 1, stroke: _acdc_after_header)[#"Top 4"

], table.cell(x: 2, y: 2, stroke: _acdc_border)[#"Bottom 3"

], table.cell(x: 3, y: 2, stroke: _acdc_border)[#"Bottom 4"

], table.footer(repeat: false, table.cell(x: 0, y: 3, colspan: 4, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Full width footer"

]))

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 4. "#"Inferred equal widths"]
]
#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"two"

], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"three"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 5. "#"Proportional widths"]
]
#table(columns: (1fr, 3fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"three"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 6. "#"Percentage widths"]
]
#table(columns: (25fr, 75fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"twenty-five"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"seventy-five"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 7. "#"Mixed numeric and percentage widths"]
]
#table(columns: (1fr, 25fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"twenty-five"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 8. "#"Automatic widths"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"two"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 9. "#"Automatic width with fixed widths"]
]
#table(columns: (1fr, 20%, 30%), align: (left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"fifty"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"twenty"

], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"thirty"

])

#context {
let acdc-table-body = [
#table(columns: 2, align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"one"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"three"

])

]
align(left, [
#context block(width: measure(acdc-table-body).width)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 10. "#"Content-sized table"]
]
]
#acdc-table-body
])
}

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 11. "#"Horizontal column alignment"]
]
#table(columns: (1fr, 1fr, 1fr), align: (left + top, center + top, right + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Left"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Center"

], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"Right"

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 12. "#"Vertical column alignment"]
]
#table(columns: (1fr, 1fr, 1fr, 1fr), align: (left + top, left + horizon, left + bottom, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Top"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Middle"

], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"Bottom"

], table.cell(x: 3, y: 0, stroke: _acdc_border)[#"This deliberately long cell makes the row tall enough to show each vertical alignment."

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 13. "#"Cell alignment overrides"]
]
#table(columns: (1fr, 1fr, 1fr, 1fr), align: (right + bottom, right + bottom, right + bottom, right + bottom), stroke: none, table.cell(x: 0, y: 0, align: left, stroke: _acdc_border)[#"Left"

], table.cell(x: 1, y: 0, align: center, stroke: _acdc_border)[#"Center"

], table.cell(x: 2, y: 0, align: right, stroke: _acdc_border)[#"Right"

], table.cell(x: 3, y: 0, stroke: _acdc_border)[#"This deliberately long cell makes the row tall enough to show horizontal overrides while retaining bottom alignment."

], table.cell(x: 0, y: 1, align: top, stroke: _acdc_border)[#"Top"

], table.cell(x: 1, y: 1, align: horizon, stroke: _acdc_border)[#"Middle"

], table.cell(x: 2, y: 1, align: bottom, stroke: _acdc_border)[#"Bottom"

], table.cell(x: 3, y: 1, stroke: _acdc_border)[#"This deliberately long cell makes the row tall enough to show vertical overrides while retaining right alignment."

], table.cell(x: 0, y: 2, align: left + top, stroke: _acdc_border)[#"Left and top"

], table.cell(x: 1, y: 2, align: center + horizon, stroke: _acdc_border)[#"Center and middle"

], table.cell(x: 2, y: 2, align: right + bottom, stroke: _acdc_border)[#"Right and bottom"

], table.cell(x: 3, y: 2, stroke: _acdc_border)[#"This deliberately long cell makes the row tall enough to show combined alignment overrides."

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 14. "#"Cell alignment after spans"]
]
#table(columns: (1fr, 1fr, 1fr), align: (right + top, left + top, center + top), stroke: none, table.cell(x: 0, y: 0, colspan: 2, stroke: _acdc_border)[#"Spans logical columns one and two"

], table.cell(x: 2, y: 0, align: left + bottom, stroke: _acdc_border)[#"Bottom in logical column three"

], table.cell(x: 0, y: 1, rowspan: 2, stroke: _acdc_border)[#"Spans two rows"

], table.cell(x: 1, y: 1, stroke: _acdc_border)[#"First row, logical column two"

], table.cell(x: 2, y: 1, stroke: _acdc_border)[#"First row, logical column three"

], table.cell(x: 1, y: 2, align: right + bottom, stroke: _acdc_border)[#"Bottom in logical column two"

], table.cell(x: 2, y: 2, align: left + top, stroke: _acdc_border)[#"This deliberately long cell makes the second row tall enough to show its first real cell at the bottom."

])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 15. "#"Cell alignment in table sections"]
]
#table(columns: (1fr, 1fr), align: (right + bottom, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, align: center + horizon, stroke: _acdc_header_border)[#tableheader[#"Header center and middle"

]], table.cell(x: 1, y: 0, align: bottom, stroke: _acdc_header_border)[#tableheader[#"Header bottom"

]]), table.cell(x: 0, y: 1, align: left + top, stroke: _acdc_after_header)[#"Body left and top"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"This deliberately long cell makes the body row tall enough to show its first cell at the top."

], table.footer(repeat: false, table.cell(x: 0, y: 2, align: center + bottom, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Footer center and bottom"

], table.cell(x: 1, y: 2, align: top, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Footer top"

]))

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 16. "#"Column cell styles"]
]
#table(columns: (1fr, 1fr, 1fr, 1fr, 1fr, 1fr), align: (left + top, left + top, left + top, left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Default "#strong[#"bold"]#" Ada"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#tableemphasis[#"Emphasis "#strong[#"bold"]#" Ada"

]], table.cell(x: 2, y: 0, stroke: _acdc_border)[#tableheader[#"Header "#emph[#"italic"]#" Ada"

]], table.cell(x: 3, y: 0, stroke: _acdc_border)[#raw(block: false, "Literal *bold* {table-name}")], table.cell(x: 4, y: 0, stroke: _acdc_border)[#tablemonospace[#"Monospace "#strong[#"bold"]#" Ada"

]], table.cell(x: 5, y: 0, stroke: _acdc_border)[#tablestrong[#"Strong "#emph[#"italic"]#" Ada"

]])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 17. "#"Cell style overrides"]
]
#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Default"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#tableemphasis[#"Emphasis"

]], table.cell(x: 2, y: 0, stroke: _acdc_border)[#tableheader[#"Header"

]], table.cell(x: 0, y: 1, stroke: _acdc_border)[#raw(block: false, "Literal *bold* {table-name}")], table.cell(x: 1, y: 1, stroke: _acdc_border)[#tablemonospace[#"Monospace "#strong[#"bold"]#" Ada"

]], table.cell(x: 2, y: 1, stroke: _acdc_border)[#tablestrong[#"Strong "#emph[#"italic"]#" Ada"

]])

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 18. "#"Cell styles in table sections"]
]
#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Header "#strong[#"bold"]#" Ada"

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Header "#emph[#"italic"]#" Ada"

]], table.cell(x: 2, y: 0, stroke: _acdc_header_border)[#tableheader[#"Header "#emph[#"italic"]#" Ada"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#raw(block: false, "Body literal *bold* {table-name}")], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#tableemphasis[#"Body emphasis "#strong[#"bold"]#" Ada"

]], table.cell(x: 2, y: 1, stroke: _acdc_after_header)[#tablestrong[#"Body strong "#emph[#"italic"]#" Ada"

]], table.footer(repeat: false, table.cell(x: 0, y: 2, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#raw(block: false, "Footer literal *bold* {table-name}")], table.cell(x: 1, y: 2, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#tablemonospace[#"Footer monospace "#strong[#"bold"]#" Ada"

]], table.cell(x: 2, y: 2, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#tableheader[#"Footer header "#emph[#"italic"]#" Ada"

]]))

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 19. "#"Literal and monospace whitespace"]
]
#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "Literal  keeps\n  spaces and *marks* {table-name}")], table.cell(x: 1, y: 0, stroke: _acdc_border)[#tablemonospace[#"Monospace collapses spaces and "#strong[#"formats"]#" Ada"

]])
