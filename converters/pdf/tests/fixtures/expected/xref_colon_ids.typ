#set document(
  title: "colon-xrefs(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[colon-xrefs(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"colon-xrefs(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"colon-xrefs - colon-containing local targets"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#strong[#"colon-xrefs"]

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"C01 "#context link(query(<id-3a636f6c6f6e>).first().location())[#"Leading colon"]#" and "#context link(query(<id-3a636f6c6f6e>).first().location())[#"Leading label"]#" and "#context link(query(<id-3a636f6c6f6e>).first().location())[#"Leading macro"]#" and "#context link(query(<id-3a636f6c6f6e>).first().location())[#"Leading fragment"]#"."

#"C02 "#context link(query(<id-612d622e633a64>).first().location())[#"Mixed ID"]#" and "#context link(query(<id-612d622e633a64>).first().location())[#"Mixed shorthand"]#" and "#link("a-b.c:d")[#"a-b.c:d"]#" and "#link("a-b.c:d")[#"Mixed macro"]#" and "#context link(query(<id-612d622e633a64>).first().location())[#"Mixed fragment"]#"."

#"C03 "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Topic One"]#" and "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Topic One"]#" and "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Topic fragment"]#"."

#"C04 "#context link(query(<id-687474703a6c6f63616c>).first().location())[#"Scheme-like local"]#" and "#context link(query(<id-687474703a6c6f63616c>).first().location())[#"Scheme-like ID"]#"."

#"C05 "#"[missing:one]"#" and "#"Missing macro"#" and "#"Missing fragment"#"."

#"C06 "#link("guide.pdf#topic:one")[#"Other document"]#" and "#link("https://example.org/guide.pdf#topic:one")[#"External URL"]#"."

#"C07 "#context link(query(<id-5f636861707465725f64657461696c73>).first().location())[#"Chapter: Details"]#" and "#context link(query(<id-6f7264696e617279>).first().location())[#"Ordinary"]#"."

#metadata(none)<id-3a636f6c6f6e>#"Leading target."

#metadata(none) <id-612d622e633a64>
#"Mixed target."

#metadata(none) <id-746f7069633a6f6e65>
#"Topic target."

#metadata(none) <id-687474703a6c6f63616c>
#"Scheme-like target."

#metadata(none) <id-6f7264696e617279>
#"Ordinary target."

#heading(level: 1)[#"Chapter: Details"] <id-5f636861707465725f64657461696c73>

#"C08 "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Topic One"]#" and "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Backward macro"]#"."

#"C09 "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Attribute"]#" and "#context link(query(<id-746f7069633a6f6e65>).first().location())[#"Passthrough"]#" and <<"#"a-b.c:d"#",Passed shorthand>>."

#"C10 "#"xref:topic:one[Escaped]"#" and "#"<<topic:one>>"#" and xref:topic:one[unfinished."

#"C11 "#"Directory dot"#" and "#"Missing dotted shorthand"#" and "#link("missing.id")[#"External file"]#"."
