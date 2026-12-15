#set document(
  title: "Source code whitespace",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Source code whitespace]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Source code whitespace"]
]
#v(1em)

#heading(level: 1)[#"Listing whitespace"] <id-5f6c697374696e675f77686974657370616365>

#raw(block: true, "  leading spaces\nrepeated    spaces\na  value\n\nafter blank\n")

#heading(level: 1)[#"Literal whitespace"] <id-5f6c69746572616c5f77686974657370616365>

#raw(block: true, "  leading literal\nliteral    spaces\n\nafter literal blank\n")

#heading(level: 1)[#"Source whitespace and block tab size"] <id-5f736f757263655f776869746573706163655f616e645f626c6f636b5f7461625f73697a65>

#raw(block: true, lang: "rust", "  let value    = 5;\na     value\n\nprintln!(\"after blank\");\n")

#heading(level: 1)[#"Styled paragraphs"] <id-5f7374796c65645f70617261677261706873>

#raw(block: true, lang: "rust", "  source indentation    stays")

#raw(block: true, "  listing indentation    stays")

#raw(block: true, "  literal indentation    stays")

#heading(level: 1)[#"Long lines"] <id-5f6c6f6e675f6c696e6573>

#raw(block: true, "space-separated content that is deliberately long enough to cross the usable \nwidth of an A4 page and confirm that the PDF wraps at spaces without clipping any \nwords from the source line\nunbroken_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJK\nLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcde\nfghijklmnopqrstuvwxyz0123456789")

#raw(block: true, lang: "rust", "fn highlighted_line_with_no_breaks() { let token = \n\"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRS\nTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789\"; }")
