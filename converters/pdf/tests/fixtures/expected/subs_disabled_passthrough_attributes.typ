#set document(
  title: "passthrough-attributes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[passthrough-attributes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let _acdc_cell = table.cell.with(stroke: _acdc_border)
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"passthrough-attributes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"passthrough-attributes - apply enabled attributes to literal macro syntax"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"D01 +café+ | ++café++ | +++café+++ | pass:[café] | pass:a[café]."

#"D02 "#raw("+café+")#" | "#raw("pass:[café]")#" | "#raw("++café++")#"."

#"D03 +café+ | ++café++ | +++café+++ | pass:[café] | pass:q[*Bold*]."

#"D04 "#raw("+café+")#" | "#raw("pass:[café]")#" | "#raw("++café++")#"."

#"D05 +{word}+ | pass:[{word}] | pass:a[{word}] | pass:normal[{word}]."

#"D06 +{word}+ | pass:[{word}] | pass:a[{word}] | pass:normal[{word}]."

#"D07 "#"{word}"#" | "#"{word}"#" | "#"{word}"#" | "#"{word}"#" | "#"café"#"."

#"D08 "#raw("{word}")#" | "#raw("{word}")#" | "#raw("{word}")#"."

#"D09 \\+café+ | \\++café++ | \\+++café+++ | \\pass:[café]."

#"D10 ++ | ++++ | pass:[] | + +."

#"D11 +"#"{word}"#"+ | pass:["#"{word}"#"] | +"#"{word}"#"+ | pass:["#"{word}"#"]."

#"D12 +{unknown}+ | pass:[{unknown}] | pass:a[{unknown}]."

#raw(block: true, "D13 +café+ | ++café++ | +++café+++ | pass:[café].")

#raw(block: true, "D14 +café+ | pass:[café].")

#"D15 pass:[] | pass:a[] | pass:normal[] | pass:unknown[café]."

#"D16 pass:[one [nested café]] | pass:[café | +café."

#"D17 +"#strong[#"Bold"]#"+ | pass:["#strong[#"Bold"]#"]."

#"D18 +*Bold*+ | pass:[*Bold*]."

#"D19 +"#"<"#"café"#">"#"+ | pass:["#"&"#"café] | ++"#"*"#"café++."

#"D20 ++{word}+ "#"©"#"+ | pass:[+{word}+ "#"©"#"]."

#"D21 +anchor:target[]footnote:[Note.]indexterm2:[Term]+ | pass:[anchor:target[]footnote:[Note.]indexterm2:[Term]]."

#"D22 "#"{word}"#" | "#"{word}"#" | "#"café"#"."

#"D23 "#"{word}"#" | "#"{word}"#" | "#"café"#"."

#"D24 +"#strong[#"café"]#"+ | pass:["#emph[#"café"]#"]."

#"D25 +https://example.org[café]+ | pass:[https://example.org[café]]."

#"D26 +café+"#strong[#"End"]#" | pass:"#strong[#"End"]#"."

#"D27 ++café café++ | pass:[café café]."

#"D28 +late+ | pass:[late]."

#table(columns: (1fr), align: (left + top), stroke: none, _acdc_cell[#"D29 +late+ and pass:[late]."

])

#"D30 +late+ | pass:[late]."
