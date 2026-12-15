#set document(
  title: "profile-edges(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[profile-edges(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"profile-edges(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"profile-edges - retained attribute profile edge cases"

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"before prefix "#strong[#"Éva"]#" / "#emph[#"Italic"]#" suffix after"#" / "#"*Literal*"#" / "#strong[#"Éva"]#" / "#"https://example.org[Protected] before "#strong[#"Éva"]#" / "#emph[#"Italic"]#" after"#" / {bold} / "#"https://example.org[Literal]"#" / "#strong[#"Éva"]#" / "#"https://example.org[Literal]"#" / "#strong[#"Éva"]#"."

#" / "#strong[#"{missing}"]#" / "#strong[#"{name}"]#" / "#strong[#"Early"]#"."

#link("https://example.org")[#"Site"]#" / "#counter(footnote).update(0)#footnote[#"Anonymous note."]#" / "#counter(footnote).update(1)#footnote[#"Anonymous note."]#" / "#counter(footnote).update(2)#footnote[#"Named note."]<id-666f6f746e6f74653a6e>#" / "#footnote(<id-666f6f746e6f74653a6e>)#" / "#footnote(<id-666f6f746e6f74653a6e>)#"."

#"pass:q,c[*Escaped*]"#" / "#"pass:a,c[{bold}]"#" / "#"pass:typo[*Unknown*]"#"."
