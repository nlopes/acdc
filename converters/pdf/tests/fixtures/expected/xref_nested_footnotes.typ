#set document(
  title: "Footnotes in cross-reference labels",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Footnotes in cross-reference labels]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Footnotes in cross-reference labels"]
]
#v(1em)

#heading(level: 1)[#"Target"] <id-746172676574>

#link(<id-746172676574>)[#"Before "#counter(footnote).update(0)#footnote[#"Square note."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(1)#footnote[#"Angle note."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(2)#footnote[#"Shared note."]<id-666f6f746e6f74653a736861726564>#" after"]

#link(<id-746172676574>)[#"Before "#footnote(<id-666f6f746e6f74653a736861726564>)#" after"]

#link(<id-746172676574>)[#"Before "#footnote(<id-666f6f746e6f74653a736861726564>)#" after"]

#link(<id-746172676574>)[#"Before "#footnote(<id-666f6f746e6f74653a736861726564>)#" after"]

#link(<id-746172676574>)[#counter(footnote).update(3)#footnote[#"First note."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(4)#footnote[#"Last note."]]

#link(<id-746172676574>)[#footnote(<id-666f6f746e6f74653a736861726564>)]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(5)#footnote[#"One."]#counter(footnote).update(6)#footnote[#"Two."]#" after"]

#link(<id-746172676574>)[#"Before "#strong[#"bold "#counter(footnote).update(7)#footnote[#"Bold note."]#" after"]#" tail"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(8)#footnote[#"Note with [nested] brackets."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(9)#footnote[#"Note for Éva."]#" after"]

#link(<id-746172676574>)[#"Éva \"quoted\" "#counter(footnote).update(10)#footnote[#"Note Éva, with commas."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(11)#footnote[#"First line second line."]#" after"]

#link(<id-746172676574>)[#"Before "#counter(footnote).update(12)#footnote[#"A "#link("https://example.org")[#"site"]#" and "#metadata(none)<__indexterm-1>#"IndexEntry"#"."]#" after"]

#link("other.pdf#there")[#"Before "#footnote(<id-666f6f746e6f74653a736861726564>)#" after"]

#link(<id-746172676574>)[#"Before "#"[missing]"#" after"]

#link(<id-746172676574>)[#"Before "#"footnote:[Escaped note.]"#" after"]

#link(<id-746172676574>)[#"Before literal "#"]"#" bracket after"]

#link(<id-746172676574>)[#"Before [ordinary"]#" after]"

#link(<id-746172676574>)[#"Before xref:target[inner"]#" after]"

#link(<id-746172676574>)[#"Before footnote:["]#" after]"

#link(<id-746172676574>)[#"Target"]
