#set document(
  title: "table-plain-paragraphs(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[table-plain-paragraphs(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"table-plain-paragraphs(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"table-plain-paragraphs - preserve plain cell paragraph boundaries"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"P01 Before. //// P01 Inside. //// P01 After."

#"P01 Second paragraph."

], table.cell(x: 0, y: 1, stroke: _acdc_border)[#"P02 Before. ---- P02 Listing-looking text. ---- [source] P02 After. * P02 List-looking text. == P02 Heading-looking text. image::example.png[Example] P02 End."

], table.cell(x: 0, y: 2, stroke: _acdc_border)[#"[comment] P03 Visible paragraph."

], table.cell(x: 0, y: 3, stroke: _acdc_border)[#"NOTE: P04 Ordinary paragraph text."

], table.cell(x: 0, y: 4, stroke: _acdc_border)[#".P05 Block-looking title P05 Ordinary paragraph text."

], table.cell(x: 0, y: 5, stroke: _acdc_border)[#"P06 Before. ==== P06 Example-looking text. ==== "#"…"#". P06 Literal-looking text. "#"…"#". "#emph[#"__"]#" P06 Quote-looking text. "#emph[#"__"]#" — "#"P06 Open-looking text."#" — "#"P06 End."

], table.cell(x: 0, y: 6, stroke: _acdc_border)[#"P07 Before. P07 After."

], table.cell(x: 0, y: 7, stroke: _acdc_border)[#"P08 Before."

#" P08 Indented paragraph."

])

#table(columns: (1fr, 1fr, 1fr, 1fr), align: (left + top, left + top, left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#tablestrong[#"S09 Before. //// S09 Inside. //// S09 After."

#"S09 Second paragraph."

]], table.cell(x: 1, y: 0, stroke: _acdc_border)[#tableemphasis[#"E10 Before. ---- E10 Inside. ---- E10 After."

]], table.cell(x: 2, y: 0, stroke: _acdc_border)[#tablemonospace[#"M11 Before. "#"…"#". M11 Inside. "#"…"#". M11 After."

]], table.cell(x: 3, y: 0, stroke: _acdc_border)[#tableheader[#"H12 Before. "#emph[#"__"]#" H12 Inside. "#emph[#"__"]#" H12 After."

]])

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#raw(block: false, "L13 Before.\n////\nL13 Visible.\n////\n\nL13 After.")], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"A14 Before."

#"A14 After."

])

#"P15 Outside."
