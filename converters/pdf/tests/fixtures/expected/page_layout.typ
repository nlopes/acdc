#set document(
  title: "Page layouts",
)
#set page(paper: "a4", margin: (top: 72pt, right: 36pt, bottom: 54pt, left: 18pt), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Page layouts]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Page layouts"]
]
#v(1em)

#heading(level: 1)[#"Portrait introduction"] <id-5f706f7274726169745f696e74726f64756374696f6e>

#"FirstPageMarker."

#"See "#context link(query(<id-77696465>).first().location())[#"Landscape section"]#" and "#context link(query(<id-726573746f726564>).first().location())[#"Restored portrait"]#"."

#pagebreak(weak: true)

#set page(flipped: true)

#heading(level: 1)[#"Landscape section"] <id-77696465>

#"SecondPageMarker."

  - #"A list on the landscape page."

#table(columns: (1fr, 2fr), align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Column"

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Content"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"Layout"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"Landscape"

])

#pagebreak(weak: true)

#heading(level: 1)[#"Landscape continued"] <id-5f6c616e6473636170655f636f6e74696e756564>

#"ThirdPageMarker."

#"A plain page break keeps the current layout."

#pagebreak(weak: true)

#pagebreak(weak: true)

#set page(flipped: false)

#heading(level: 1)[#"Restored portrait"] <id-726573746f726564>

#"FourthPageMarker."

#"The layout change replaces the empty page."

#pagebreak(weak: true)

#set page(flipped: true)

#heading(level: 1)[#"Attribute precedence"] <id-5f6174747269627574655f707265636564656e6365>

#"FifthPageMarker."

#"The layout attribute takes precedence over the role."

#pagebreak(weak: true)

#set page(flipped: false)

#heading(level: 1)[#"Last matching role"] <id-5f6c6173745f6d61746368696e675f726f6c65>

#"SixthPageMarker."

#"The last matching role selects portrait."
