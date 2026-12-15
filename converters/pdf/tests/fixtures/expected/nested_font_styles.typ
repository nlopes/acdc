#set document(
  title: "nested-fonts(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[nested-fonts(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"nested-fonts(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"nested-fonts - combined PDF font styles"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#strong[#"BoldLeft "#emph[#"BothOne"]#" BoldRight"]#" PlainEnd."

#emph[#"ItalicLeft "#strong[#"BothTwo"]#" ItalicRight"]#" PlainEnd."

#raw("MonoLeft ")#strong[#raw("MonoBold")]#raw(" ")#emph[#raw("MonoItalic")]#raw(" ")#strong[#emph[#raw("MonoBoth")]]#raw(" MonoRight")#" PlainEnd."

#strong[#"BoldOuter "#raw("MonoInBold")#" BoldTail"]#" PlainEnd."

#emph[#"ItalicOuter "#raw("MonoInItalic")#" ItalicTail"]#" PlainEnd."

#strong[#"BoldWide "#emph[#"BothWide"]#" BoldWideTail"]#" PlainEnd."

#strong[#"BoldLink "#link("https://example.org")[#emph[#"LinkBoth"]]#" BoldLinkTail"]#" PlainEnd."

#raw("MonoLink ")#strong[#emph[#link("https://example.org/code")[#raw("CodeLinkBoth")]]]#raw(" MonoLinkTail")#" PlainEnd."

#raw("MonoTarget ")#metadata(none)<id-7374796c6564>#strong[#raw("BoldTarget ")]#strong[#emph[#raw("BothTarget")]]#strong[#raw(" TargetTail")]#raw(" MonoTargetTail")#" PlainEnd."

#raw("Empty ")#metadata(none)<id-656d707479>#raw("after")#" PlainEnd."

#raw("Literal . # <tag> {text} \\path")#" PlainEnd."

#"Footnote "#counter(footnote).update(0)#footnote[#strong[#"NoteBold "#emph[#"NoteBoth"]#" NoteTail"]]<id-666f6f746e6f74653a6e6f7465>#"."

#heading(level: 1)[#"Heading "#emph[#"HeadingBoth"]#" "#raw("HeadingCode")] <id-5f68656164696e675f68656164696e67626f74685f68656164696e67636f6465>

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#strong[#"CellBold "#emph[#"CellBoth"]#" CellTail"]

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#emph[#"CellItalic "#strong[#"CellReverse"]#" CellEnd"]

])

#"See "#context link(query(<id-7374796c6564>).first().location())[#"Styled"]#", "#context link(query(<id-656d707479>).first().location())[#"Empty"]#"."
