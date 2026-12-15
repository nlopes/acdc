#set document(
  title: "url-semantic-boundaries(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[url-semantic-boundaries(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"url-semantic-boundaries(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"url-semantic-boundaries - inspect URLs following inline content"

#heading(level: 1)[#"Cases"] <id-5f6361736573>

#"E01 "#strong[#"Prefix"]#link("https://example.org/e01")[#"https://example.org/e01"]

#"E02 "#"X"#"https://example.org/e02"

#"E03 "#"“"#link("https://example.org/e03")[#"https://example.org/e03"]#"”"

#"E04 "#"‘"#link("https://example.org/e04")[#"https://example.org/e04"]#"’"

#"E05 "#link("https://example.org/e05-one")[#"One"]#link("https://example.org/e05-two")[#"Two"]

#"E06 "#strong[#"Prefix"]#link("https://example.org/e06")[#"Site"]

#"E07 "#" "#"https://example.org/e07"

#"E08 "#"*"#"https://example.org/e08"

#"E09 "#strong[#"Bold"]#link("https://example.org/e09")[#"https://example.org/e09"]

#"E10 "#strong[#"Bold"]#link("https://example.org/e10")[#"Site"]

#"E11 Xhttps://example.org/e11"

#"E12 "#strong[#"Bold"]#link("https://example.org/e12")[#"https://example.org/e12"]

#"E13 "#strong[#"Bold"]#link("https://example.org/e13")[#"https://example.org/e13"]

#"E14 "#strong[#"Bold"]#" "#link("https://example.org/e14")[#"https://example.org/e14"]

#"E15 "#strong[#"Bold"]#";"#link("https://example.org/e15")[#"https://example.org/e15"]

#"E16 "#link("https://example.org/e16")[#"https://example.org/e16"]

#"E17 "#"*Bold*tail"#"https://example.org/e17"

#heading(level: 1)[#"End"] <id-5f656e64>
