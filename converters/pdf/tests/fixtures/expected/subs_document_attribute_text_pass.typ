#set document(
  title: "attribute-text-pass(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[attribute-text-pass(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"attribute-text-pass(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"attribute-text-pass - text-only attribute substitutions"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 Early *Bold*"

#"P02 "#"<"#"x"#">"#" "#"&"#" {name} *Bold*"

#"P03 "#"<"#"raw"#">"#" "#"&"

#"P04 "#"<raw>"#" "#"&"

#"P05 Early "#"<"#"x"#">"#" "#"&"

#"P06 {name} "#"&"

#"P07 {name} {name} {name} \\{name}"

#"P08 pass:[Early]"

#"P09 Before after."

#"P10 Before {not-set} after."

#"P11 Early a\\]b"

#"P12 prefix "#"<"#"x"#">"#" "#"&"#" {name} *Bold* / Early *Bold*"

#"P13 "#"<"#"ordinary"#">"#" "#"&"

#"P14 "#"<"#"ordinary"#">"#" "#"&"

#"P15 "#"<"#"ordinary"#">"#" "#"&"

#"P16 "#"<raw>"#" "#"&"

#"P17 "#"<"#"x"#">"#" "#"&"#" {name} | "#"<"#"x"#">"#" "#"&"#" {name}"

#"P18 "#"©"#" "#"&"

#"P19 café "#"<"#"α"#">"#" "#"&"

#"P20 "#"<>"#"&"

#"P21 "#"<"#"&"#">"

#"P22 pass:c[Early]"

#raw(block: true, "C01 Early *Bold*\nC02 <x> & {name} *Bold*\nC03 <raw> &\nC05 Early <x> &\nC07 {name} {name} {name} \\{name}\nC08 pass:[Early]\nC09 Before  after.\nC10 Before {not-set} after.\nC11 Early a\\]b\nC12 prefix <x> & {name} *Bold* / Early *Bold*\nC13 <ordinary> &\nC14 <ordinary> &\nC15 <ordinary> &\nC17 <x> & {name} | <x> & {name}\nC18 &#169; &amp;\nC19 café <α> &\nC22 pass:c[Early]")

#raw(block: true, "C06 {name} &")

#raw(block: true, "N01 <x> & {name} *Bold*\nN02 <ordinary> &\nN03 &#169; &amp;")

#raw(block: true, "R01 <x> & {name} *Bold*\nR02 <ordinary> &\nR03 &#169; &amp;")

#raw(block: true, "O01 <x> & {name} *Bold*\nO02 <ordinary> &\nO03 &#169; &amp;")

#raw(block: true, "O04 <x> & {name} *Bold*\nO05 <ordinary> &\nO06 &#169; &amp;")

#raw(block: true, "D01 {a} | {c}")

#"I01 "#"&#169;"

#"I02 "#"©"

#"I03 "#"&#169;"
