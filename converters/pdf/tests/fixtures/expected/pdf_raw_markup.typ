#set document(
  title: "Raw markup controls",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Raw markup controls]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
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
#text(size: 22pt, weight: "bold")[#"Raw markup controls"]
]
#v(1em)

#"P01 "#"<em>single protected</em>"#"."

#"P02 "#"<em>double protected</em>"#"."

#"P03 "#"<em>raw emphasis</em>"#"."

#"P04 "#"<strong>raw strong</strong>"#"."

#"P05 "#"<em>outer <strong>nested</strong></em>"#"."

#"P06 "#"<widget>unknown</widget>"#"."

#"P07 "#"<em>unclosed"#"."

#"P08 "#"</em>unopened"#"."

#"P09 "#"<em></em>"#"."

#"P10 A "#""#" B."

#"P11 "#"&lt;em&gt;encoded&lt;/em&gt;"#"."

#"P12 "#"+"#"<em>escaped</em>"#"+"#"."

#"P13 "#"<em>"#"expanded"#"</em>"#"."

#"P14 "#"<em>{word}</em>"#"."

#"P15 "#"<em>"#strong[#"AsciiDoc bold"]#"</em>"#"."

#"P16 "#"<em>"#"expanded"#"</em>"#"."

#"P17 "#"<em>{word}</em>"#"."

#metadata(none) <id-6e6174697665>
#"P18 "#text(fill: rgb("#bf0000"))[#"<em>styled</em>"]#"."

#"P19 "#context link(query(<id-6e6174697665>).first().location())[#"[native]"]#"."

#"P20 "#"<a id=\"html-only\" href=\"https://example.org/raw\">raw link</a>"#"."

#"P21 "#link("https://example.org/native")[#"Native link"]#"."

#"P22 "#"#panic(\"literal Typst\")"#"."

#metadata(none) <id-626c6f636b2d616e63686f72>
#block(width: 100%)[#raw(block: false, "B01 <em>block raw</em>")]

#block(width: 100%)[#raw(block: false, "B02 <strong>pass style</strong>")]

#block(width: 100%)[#raw(block: false, "B03 <em>expanded</em>")]

#block(width: 100%)[#raw(block: false, "B04 <em>AsciiDoc bold expanded</em>")]

#"B05 "#context link(query(<id-626c6f636b2d616e63686f72>).first().location())[#"[block-anchor]"]#"."
