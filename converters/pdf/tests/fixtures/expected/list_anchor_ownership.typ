#set document(
  title: "List anchor ownership",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[List anchor ownership]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"List anchor ownership"]
]
#v(1em)

#text(size: 1.25em)[#"See "#context link(query(<id-61667465722d6465736372697074696f6e>).first().location())[#"Following paragraph"]#", "#context link(query(<id-6e6578742d6465736372697074696f6e>).first().location())[#"Next description list"]#", "#context link(query(<id-6e65737465642d756e6f726465726564>).first().location())[#"Nested bullets"]#", "#context link(query(<id-6e65737465642d6f726465726564>).first().location())[#"Nested steps"]#", "#context link(query(<id-61667465722d6174746163686564>).first().location())[#"After attached paragraph"]#", "#context link(query(<id-6174746163686564>).first().location())[#"Attached paragraph"]#", and "#context link(query(<id-706172616772617068>).first().location())[#"Second paragraph"]#"."]

#heading(level: 1)[#"Description paragraph boundary"] <id-5f6465736372697074696f6e5f7061726167726170685f626f756e64617279>

#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description text."]
]

#metadata(none) <id-61667465722d6465736372697074696f6e>
#"Following paragraph."

#heading(level: 1)[#"Description list boundary"] <id-5f6465736372697074696f6e5f6c6973745f626f756e64617279>

#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"First"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"First description."]
]

#metadata(none) <id-6e6578742d6465736372697074696f6e>
#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Next"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Second description."]
]

#heading(level: 1)[#"Nested unordered list"] <id-5f6e65737465645f756e6f7264657265645f6c697374>

#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description before nested bullets."

#metadata(none) <id-6e65737465642d756e6f726465726564>
    - #"Nested bullet."

]
]

#heading(level: 1)[#"Nested ordered list after a blank"] <id-5f6e65737465645f6f7264657265645f6c6973745f61667465725f615f626c616e6b>

#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Description before nested steps."

#metadata(none) <id-6e65737465642d6f726465726564>
  #[
  #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
    + #"Nested step."
  ]

]
]

#heading(level: 1)[#"Attached paragraph boundary"] <id-5f61747461636865645f7061726167726170685f626f756e64617279>

#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Term"]
#block(above: 0pt, below: 0pt, inset: (left: 1.5em))[#"Principal text."

#"Attached paragraph."

]
]

#metadata(none) <id-61667465722d6174746163686564>
#"Following paragraph outside the list."

#heading(level: 1)[#"Explicit continuation"] <id-5f6578706c696369745f636f6e74696e756174696f6e>

  - #block(width: 100%)[#"Principal text."

#metadata(none) <id-6174746163686564>
#"Attached paragraph with its own ID."

  ]

#heading(level: 1)[#"Ordinary paragraph boundary"] <id-5f6f7264696e6172795f7061726167726170685f626f756e64617279>

#"First paragraph."

#metadata(none) <id-706172616772617068>
#"Second paragraph."

#heading(level: 1)[#"Preserved list anchors"] <id-5f7072657365727665645f6c6973745f616e63686f7273>

  - #"Principal text. "#metadata(none)<id-707265736572766564>#" Continued principal text."

#"See "#context link(query(<id-707265736572766564>).first().location())[#"Preserved target"]#"."

#heading(level: 1)[#"Inline and escaped controls"] <id-5f696e6c696e655f616e645f657363617065645f636f6e74726f6c73>

  - #metadata(none)<id-696e6c696e65>#"Principal text. "#metadata(none)<id-696e6c696e652d776974682d74657874>#"More principal text. "#"[[escaped]]"

#"See "#context link(query(<id-696e6c696e65>).first().location())[#"Inline target"]#" and "#context link(query(<id-696e6c696e652d776974682d74657874>).first().location())[#"[inline-with-text]"]#"."

#heading(level: 1)[#"Verbatim control"] <id-5f766572626174696d5f636f6e74726f6c>

#raw(block: true, "Before.\n[[literal-anchor]]\nAfter.")
