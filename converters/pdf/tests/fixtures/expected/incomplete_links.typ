#set document(
  title: "incomplete-links(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[incomplete-links(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"incomplete-links(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"incomplete-links - preserve unfinished links as text"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#"L01 "#"link:https://unfinished.example"

#"L02 "#"link:https://unfinished.example"#"[Unfinished"

#"L03 "#"link:https://unfinished.example"#"[Escaped\\]"

#"L04 "#link("https://complete.example")[#"Complete"]

#"L05 "#link("https://bare.example")[#"https://bare.example"]

#"L06 link: "#link("https://separate.example")[#"Label"]

#"L07 x"#"link:https://unfinished.example"

#"L08 Link:https://boundary.example"

#"L09 "#"link:http://unfinished.example"

#"L10 "#"link:ftp://unfinished.example"

#"L11 "#"link:irc://unfinished.example"

#"L12 "#"link:mailto:user@example.org"

#"L13 "#"link:user@example.org"

#"L14 \\"#"link:https://unfinished.example"#"[Unfinished"

#"L15 "#"link:\\https://unfinished.example"

#"L16 "#link("https://suffix.example")[#"path"]#"suffix"

#"L17 "#"link:https://unfinished.example"#"[Unfinished "#link("https://inner.example")[#"Inner"]

#"L18 "#strong[#"link:https://unfinished.example"]

#"L19 "#"link:https://unfinished.example"#"["#strong[#"Bold"]#" text"

#"L20 "#link("https://implicit.example")[#"https://implicit.example"]#"[Unfinished"

#"L21 "#link("https://angle.example")[#"https://angle.example"]

#"L22 link:"#link("https://angle.example")[#"https://angle.example"]

#"L23 "#"link:https://user@unfinished.example"#"[Unfinished"

#"L24 link:école.html[Unfinished"

#"L25 "#"link:manual.html"#"[Unfinished "#link("https://inner.example")[#"Inner"]

#"L26 "#"link:https://unfinished.example"#"[Unfinished"

#"L27 "#"link:https://unfinished.example"#"[Unfinished still unfinished"

#"L28 "#"link:https://unfinished.example"#"[Unfinished "#strong[#"bold"]#" and "#link("https://other.example")[#"https://other.example"]#"."

#"L29 "#"link:https://unfinished.example"#"[Unfinished "#link("mailto:inner@example.org")[#"Mail"]#"."

#"L30 "#"link:https://unfinished.example"#"[Unfinished "#metadata(none)<__indexterm-1>#"Term"#" "#counter(footnote).update(0)#footnote[#"Only note."]<id-666f6f746e6f74653a6f6e65>

#"Reuse "#footnote(<id-666f6f746e6f74653a6f6e65>)#"."

#"L31 "#"link:\\\\https://unfinished.example"#"[Unfinished"

#"L32 \\\\"#"link:https://unfinished.example"#"[Unfinished"
