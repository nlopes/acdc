#set document(
  title: "Reference title emphasis",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Reference title emphasis]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#page(header: none, footer: none)[
#v(30%)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Reference title emphasis"]
]
]

#set page(numbering: "1")
#counter(page).update(1)
#pagebreak(weak: true)

#heading(level: 1)[#"Preface"] <id-5f70726566616365>

#"Default: "#context link(query(<id-63686170746572>).first().location())[#"Chapter "#strong[#"bold"]]#"; "#context link(query(<id-706c61696e>).first().location())[#"Unnumbered chapter"]#"; "#context link(query(<id-617070656e646978>).first().location())[#"Appendix"]#"."

#"Basic: "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#emph[#"Appendix"]]#"."

#"Short: "#context link(query(<id-63686170746572>).first().location())[#"Chapter 1"]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#"Appendix A"]#"."

#"Full: "#context link(query(<id-63686170746572>).first().location())[#"Chapter 1"#", "#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#"Appendix A"#", "#emph[#"Appendix"]]#"."

#"Fallback: "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"."

#"Explicit: "#context link(query(<id-63686170746572>).first().location())[#"Custom "#strong[#"label"]]#"; "#context link(query(<id-6c6162656c6c6564>).first().location())[#"Reference "#strong[#"label"]]#"."

#"Document basic: "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#emph[#"Appendix"]]#"; "#context link(query(<id-73656374696f6e>).first().location())[#"Ordinary section"]#"; "#context link(query(<id-6c6162656c6c6564>).first().location())[#"Reference "#strong[#"label"]]#"."

#"Document note."#counter(footnote).update(0)#footnote[#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"."]

#"Script: "#super[#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]]#"."

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Table"

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]

])

#"Document short: "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"."

#"Document full: "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-63686170746572>).first().location())[#"Chapter 1"#", "#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-617070656e646978>).first().location())[#emph[#"Appendix"]]#"."

#"Unset: "#context link(query(<id-63686170746572>).first().location())[#"Chapter "#strong[#"bold"]]#"; "#context link(query(<id-706c61696e>).first().location())[#"Unnumbered chapter"]#"; "#context link(query(<id-617070656e646978>).first().location())[#"Appendix"]#"."

#"Empty: "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#emph[#"Appendix"]]#"."

#"Unknown: "#context link(query(<id-63686170746572>).first().location())[#emph[#"Chapter "#strong[#"bold"]]]#"; "#context link(query(<id-706c61696e>).first().location())[#emph[#"Unnumbered chapter"]]#"; "#context link(query(<id-617070656e646978>).first().location())[#emph[#"Appendix"]]#"."

#pagebreak(weak: true)

#heading(level: 1)[#"Chapter 1. "#"Chapter "#strong[#"bold"]] <id-63686170746572>

#heading(level: 2)[#"1.1. "#"Ordinary section"] <id-73656374696f6e>

#pagebreak(weak: true)

#heading(level: 1)[#"Unnumbered chapter"] <id-706c61696e>

#pagebreak(weak: true)

#heading(level: 1)[#"Chapter 2. "#"Labelled chapter"] <id-6c6162656c6c6564>

#pagebreak(weak: true)

#heading(level: 1)[#"Appendix A: "#"Appendix"] <id-617070656e646978>
