#set document(
  title: "mailto-query(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[mailto-query(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"mailto-query(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"mailto-query - email subjects and bodies"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#"Email links."

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#link("mailto:subject@example.org?subject=Test%20subject")[#"Subject"]

#link("mailto:both@example.org?subject=Test%20subject&body=Message%20body")[#"Both"]

#link("mailto:fallback@example.org?subject=Test%20subject&body=Message%20body")[#"fallback@example.org"]

#link("mailto:body@example.org?subject=&body=Message%20body")[#"Body"]

#link("mailto:empty@example.org?subject=&body=")[#"Empty"]

#link("mailto:quoted@example.org?subject=Hello%2C%20world&body=Say%20%22hello%22%2C%20please")[#"Quoted"]

#link("mailto:unicode@example.org?subject=Caf%C3%A9%20%26%20tea%3F%20%2B%2050%25%20%231%20~&body=x%3Dy%20%2F%20caf%C3%A9")[#"Unicode"]

#text(fill: rgb("#006000"))[#link("mailto:named@example.org")[#"Named"]]

#link("mailto:named-only@example.org")[#"Named only"]

#link("mailto:query@example.org?cc=copy@example.org&subject=New%20subject&body=New%20body")[#"Query"]

#link("mailto:escape@example.org?subject=Subject%5D&body=Body%5D")[#"Escape"]

#link("mailto:control@example.org")[#"Control"]

#link("mailto:trailing@example.org?subject=")[#"Trailing"]

#link("mailto:unquoted@example.org?subject=&body=Body")[#"Unquoted"]

#link("mailto:numeric@example.org")[#"Numeric"]

#metadata(none)<id-6d61696c>#text(fill: rgb("#006000"))[#link("mailto:attributes@example.org?subject=Subject&body=Body")[#"Styled"]]

#link("mailto:single@example.org?subject=It%27s%20fine&body=Say%20%22hello%22")[#"Single"]

#link("mailto:passarg@example.org?subject=one%2Ctwo&body=%2B")[#"Pass argument"]

#link("mailto:empty-target@example.org")[#"empty-target@example.org"]

#link("mailto:plain@example.org?subject=%2ABold%2A%20%3Ctag%3E%20%28C%29&body=a%20-%3E%20b")[#"Plain text"]

#"mailto:literal@example.org[Literal,Subject,Body]"
