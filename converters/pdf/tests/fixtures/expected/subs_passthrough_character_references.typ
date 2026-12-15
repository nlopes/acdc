#set document(
  title: "char-refs(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[char-refs(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"char-refs(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"char-refs - passthrough character references"

#heading(level: 1)[#"SYNOPSIS"] <id-5f73796e6f70736973>

#"Character references follow substitution order."

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"P01 "#"©"#" "#"©"#" "#"©"#" "#"©"

#"P02 "#"&#169;"#" "#"&#xA9;"#" "#"&#000169;"#" "#"&#x000A9;"

#"P03 "#"©"#" "#"<"#"tag"#">"#" "#"&"

#"P04 "#"&#169;"#" "#"<"#"tag"#">"#" "#"&"

#"P05 "#"&#169;"#" \\"#"&#169;"#" \\\\"#"&#169;"

#"P06 "#"&#169;"#" \\"#"&#169;"

#"P07 "#"&#9;"#" "#"&#x9;"#" "#"&#0000169;"#" "#"&#X00A9;"#" "#"&#x0000A9;"#" "#"&#bad;"#" "#"&a;"#" "#"&ab123;"#" "#"&ab1c;"

#"P08 "#"&#169; &lt;tag&gt; &amp;"

#"P09 "#"©"

#"P10 "#"&#169;"#" "#"&lt;"#"tag"#"&gt;"#" "#"&amp;"

#"P11 "#"©"

#"P12 "#"©"

#"P13 "#"©"

#"P14 "#"©"

#"P15 "#"&#169;"

#"P16 "#"©"

#"P17 "#strong[#"©"]

#"P18 "#"pass:q,c,r[*&#169;*]"

#"P19 "#link("https://example.org")[#"https://example.org"]#"["#"©"#"]"

#"P20 "#"pass:m,c,r[https://example.org[&#169;]"#"]"

#"P21 "#"café "#"©"#"Ω "#"©"#"©"

#"P22 "#"©"#" — "#"tail"

#"P23 "#"head"#" — "#"©"

#"P24 "#"&amp;#169;"#" "#"&amp;"

#"P25 "#"&amp;#169;"

#raw(block: true, "C01 © <tag> &\nC02 &#169; <tag> &\nC03 &#169; \\&#169;\nC04 &#9; &#x9; &#0000169; &#X00A9;")

#raw(block: true, "D01 pass:c,r[&#169;]")
