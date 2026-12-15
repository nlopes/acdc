#set document(
  title: "Footnote reuse and recovery",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Footnote reuse and recovery]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Footnote reuse and recovery"]
]
#v(1em)

#"First "#counter(footnote).update(0)#footnote[#"Shared body."]<id-666f6f746e6f74653a736861726564>#" Repeated "#footnote(<id-666f6f746e6f74653a736861726564>)#" Reference "#footnote(<id-666f6f746e6f74653a736861726564>)#". Unknown "#"[missing]"#". Empty footnote:[] and whitespace "#counter(footnote).update(1)#footnote[#" "]#". Later "#counter(footnote).update(2)#footnote[#"Later definition."]<id-666f6f746e6f74653a6d697373696e67>#" Reference "#footnote(<id-666f6f746e6f74653a6d697373696e67>)#". Last "#counter(footnote).update(3)#footnote[#"Last body."]
