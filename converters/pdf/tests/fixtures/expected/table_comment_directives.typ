#set document(
  title: "table-comment-directives(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[table-comment-directives(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"table-comment-directives(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"table-comment-directives - keep directives active in table buffers"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#"T01 Plain table cell."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"//// VISIBLE TABLE INCLUDE ////"

])

#"T02 Literal table cell."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "////\nVISIBLE TABLE INCLUDE\n////")])

#"T03 AsciiDoc cell comment."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A03 Visible cell content."

])

#"T04 Mixed cell styles."

#table(columns: (1fr, 1fr, 1fr), align: (left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"M04 Plain cell. //// VISIBLE TABLE INCLUDE ////"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#raw(block: false, "M04 Literal cell.\n////\nVISIBLE TABLE INCLUDE\n////")], table.cell(x: 2, y: 0, stroke: _acdc_border)[#"M04 AsciiDoc cell."

#"M04 Visible content."

])

#"T05 Nested table."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "////\nVISIBLE TABLE INCLUDE\n////")])

#"N05 Visible outer cell content."

])

#"T06 Listing control."

#raw(block: true, "////\nVISIBLE TABLE INCLUDE\n////")

#"T07 Visible after a real body comment."

#"T08 Visible after a commented table fence."

#"T09 Included literal cell."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "////\nVISIBLE TABLE INCLUDE\n////")])

#"T10 Included plain cell with selected lines."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"//// VISIBLE TABLE INCLUDE ////"

])

#"T11 Included AsciiDoc cell comment."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"A11 Visible after the included comment."

])

#"T12 Included listing content."

#raw(block: true, "////\nVISIBLE TABLE INCLUDE\n////")

#"T13 Table fences across source files."

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "////\nVISIBLE TABLE INCLUDE\n////")])

#"T13 Visible after the included table fences."
