#set document(
  title: "attribute-values(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[attribute-values(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show heading: set text(font: ("IBM Plex Serif", "Noto Color Emoji"), weight: 700, fill: rgb("#000000"))
#show heading.where(level: 1): set text(size: 24pt)
#show strong: set text(fill: rgb("#000000"), weight: 700)

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"attribute-values(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"attribute-values - literal backslashes and continuations"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#strong[#"attribute-values"]

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"A01 Single [\\]."

#"A02 Spaces [\\] and tab [\\]."

#"A03 Path [C:\\tmp\\] and repeated [\\\\]."

#"A04 Soft [Alpha Beta]."

#"A05 Hard [Alpha"#linebreak()#" Beta]."

#"A06 Empty [] and ordinary control."

#"A07 This paragraph must remain outside the declaration."

#"A08 Body value [\\]."

#"A09 Body continuation [body continuation]."

#"A10 After unset [{body}]."

#"A11 Colon-prefixed continuation [First :literal: Still value text]."
