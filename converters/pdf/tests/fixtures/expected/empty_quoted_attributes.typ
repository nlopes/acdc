#set document(
  title: "empty-quotes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[empty-quotes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"empty-quotes(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"empty-quotes - formatting around empty attribute references"

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"Q01 Before "#strong[]#" after."

#"Q02 Before "#emph[]#" after."

#"Q03 Before "#raw("")#" after."

#"Q04 Before "#highlight[]#" after."

#"Q05 Before "#super[]#" after."

#"Q06 Before "#sub[]#" after."

#"Q07 Before "#strong[]#" after."

#"Q08 Before "#emph[]#" after."

#"Q09 Before "#raw("")#" after."

#"Q10 Before "#highlight[]#" after."

#"Q11 Before "#strong[#emph[]]#" after."

#"Q12 Before "#emph[#"**"]#" after."

#"Q13 Before "#strong[]#" after."

#"Q14 Before "#metadata(none)<id-656d7074792d6964>#strong[]#" after."

#"Q15 Before "#"“"#"”"#" and "#"‘"#"’"#" after."

#"Q16 Before "#strong[]#" and "#emph[]#" after."

#"Q17 Before "#strong[#"text"]#" and "#strong[#"text"]#" after."

#"Q18 Before **, __, ##, ^^ and ~~ after."

#"Q19 Before "#"*"#"* and "#strong[#"{missing}"]#" after."

#"Q20 Before *introduced* after."

#"Q21 Before "#link("https://example.com")[#strong[]]#" after."

#"Q22 Before x"#strong[]#"y and x**y after."

#"Q23 Before é** and **é after."

#"Q24 Before "#strong[#emph[]]#" after."

#"Q25 Before "#strong[]#" and "#strong[#"text"]#" after."

#"Q26 Before "#strong[#"**"]#" after."

#"Q27 See "#context link(query(<id-656d7074792d6964>).first().location())[#"Empty target"]#"."

#"Q28 Before "#super[#strong[]]#" and "#sub[#emph[]]#" after."
