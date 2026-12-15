#set document(
  title: "Quote whitespace(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Quote whitespace(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show regex("[`´]"): set text(features: ("mark": 0))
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
#align(center)[
#text(size: 22pt, weight: "bold")[#"Quote whitespace(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"quote-whitespace - constrained formatting boundaries"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"Q01 *bold *."

#"Q02 _italic _."

#"Q03 #mark #."

#"Q04 `code `."

#"Q05 *bold *."

#"Q06 *first *."

#"Q07 "#strong[#"bold *; tail"]#"."

#"Q08 "#emph[#"italic _; tail"]#"."

#"Q09 "#highlight[#"mark #; tail"]#"."

#"Q10 "#raw("code `; tail")#"."

#"Q11 "#strong[#"first *; tail"]#"."

#"Q12 "#strong[#"bold "]#"."

#"Q13 "#emph[#"italic "]#"."

#"Q14 "#highlight[#"mark "]#"."

#"Q15 "#raw("code ")#"."

#"Q16 "#strong[#"nonbreaking "]#"."

#"Q17 "#strong[#"wide "]#"."

#"Q18 "#strong[#" leading"]#"."

#"Q19 "#strong[#" leading"]#"."

#"Q20 [.red]*bold *."

#"Q21 "#text(fill: rgb("#bf0000"))[#strong[#"bold *; tail"]]#"."

#"Q22 "#strong[#"outer "#emph[#"inner _; tail"]]#"."

#"Q23 "#link("https://example.org")[#"*label *"]#"."

#"Q24 "#link("https://example.org")[#strong[#"label *; tail"]]#"."

#"Q25 "#counter(footnote).update(0)#footnote[#"*note *"]#"."

#"Q26 "#counter(footnote).update(1)#footnote[#strong[#"note *; tail"]]#"."

#"Q27 "#"*passed *"#"."

#"Q28 "#strong[#"passed *; tail"]#"."

#"Q29 * leading*."

#"Q30 * leading*."

#"Q31 * leading*."

#"Q32 "#strong[#"first "]#"."

#"Q33 "#emph[#"first "]#"."

#"Q34 "#highlight[#"first "]#"."

#"Q35 "#raw("first ")#"."

#"Q36 "#strong[#"One sentence. "]#" Another sentence."

#"Q37 "#emph[#"One sentence. "]#" Another sentence."

#"Q38 "#raw("One sentence. ")#" Another sentence."
