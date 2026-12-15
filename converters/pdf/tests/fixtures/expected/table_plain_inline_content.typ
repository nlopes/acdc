#set document(
  title: "table-plain-inline-content(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[table-plain-inline-content(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"table-plain-inline-content(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"table-plain-inline-content - keep inline content and cell boundaries"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"I01 Hello World: "#strong[#"bold"]#", "#emph[#"italic"]#", "#raw("code")#". //// I01 "#link("https://example.org/table")[#"Visit"]#". ////"

#"I01 Second paragraph with "#counter(footnote).update(0)#footnote[#"Plain cell note."]#"."

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"A02 Before."

#"A02 Second paragraph."

], table.cell(x: 0, y: 1, stroke: _acdc_border)[#"[role=example] I03 Visible metadata-looking text. :value: cell I03 value=outer."

], table.cell(x: 1, y: 1, stroke: _acdc_border)[#"A04 Paragraph with "#link("https://example.org/nested")[#"Nested"]#"."

#"A04 Second paragraph."

], table.cell(x: 0, y: 2, stroke: _acdc_border)[#"I05 Before. "#metadata(none)<id-706c61696e2d63656c6c2d746172676574>#" I05 Target and "#metadata(none)<__indexterm-1>#"Plain cell term"#"."

#"I05 After."

], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"A06 Before."

  - #"A06 List item."
  - #"A06 Other item."

#"A06 After."

])

#"I07 Outside value=outer; "#context link(query(<id-706c61696e2d63656c6c2d746172676574>).first().location())[#"Target"]#"."
