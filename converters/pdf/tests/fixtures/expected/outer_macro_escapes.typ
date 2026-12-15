#set document(
  title: "macro-escapes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[macro-escapes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"macro-escapes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"macro-escapes - outer macro escapes"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#strong[#"macro-escapes"]

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"E01 "#"indexterm2:[One]"#" and \\"#"indexterm2:[Two]"#" and \\\\"#"indexterm2:[Three]"#"."

#"E02 "#"xref:target[One]"#" and \\"#"xref:target[Two]"#" and \\\\"#"xref:target[Three]"#"."

#"E03 "#"footnote:[One]"#" and \\"#"footnote:[Two]"#" and \\\\"#"footnote:[Three]"#"."

#"E04 "#"anchor:unused[One]"#" and \\"#"anchor:unused[Two]"#" and \\\\"#"anchor:unused[Three]"#"."

#"E05 \\indexterm2:[Incomplete"

#"E06 \\xref:target[Incomplete"

#"E07 \\footnote:[Incomplete"

#"E08 \\anchor:unused[Incomplete"

#"E09 \\"#link("https://example.org")[#"One"]#" and \\\\"#link("https://example.org")[#"Two"]#" and \\\\\\"#link("https://example.org")[#"Three"]#"."

#"E10 "#"https://example.org[One]"#" and "#"\\\\https://example.org[Two]"#" and "#"\\\\\\https://example.org[Three]"#"."

#"E11 "#link("https://example.org")[#"Label"]#" and "#"link:manual.html[File]"#" and "#"link:mailto:user@example.org[Mail]"#"."

#"E12 "#"mailto:user@example.org[One]"#" and \\"#"mailto:user@example.org[Two]"#"."

#"E13 "#"<<target>>"#" and \\"#"<<target>>"#" and "#"((Visible))"#" and \\"#"((Visible))"#"."

#"E14 "#"image:missing.png[Alt]"#" and \\"#"image:missing.png[Alt]"#" and \\image:missing.png[Incomplete"

#"E15 Ordinary \\\\ and \\[brackets\\] and "#"*"#"literal*."

#"E16 \\indexterm2:[Incomplete \\] label"

#"E17 \\xref:target[Incomplete \\] label"

#"E18 \\footnote:[Incomplete \\] label"

#"E19 \\unknown:[Text] and \\word[Text] and \\((Incomplete."

#"E20 "#"indexterm2:["#strong[#"Bold"]#"]"#" and \\"#"indexterm2:["#strong[#"Bold"]#"]"#"."

#"E21 "#metadata(none)<__indexterm-1>#"Active"#" and "#context link(query(<id-746172676574>).first().location())[#"Active"]#" and "#counter(footnote).update(0)#footnote[#"Active note."]#"."

#"E22 "#"footnote:[]"#"."

#"E23 "#"link:[]"#"."

#"E24 "#"link:[Label]"#"."

#"E25 \\indexterm2:[]."

#"E26 \\xref:[]."

#"E27 \\anchor:[]."

#"E28 \\image:[]."

#"E29 \\kbd:[Ctrl+C] and \\btn:[Save] and \\menu:File[Open] and \\[[ ]] and \\[[]]."

#metadata(none) <id-746172676574>
#"Target paragraph."
