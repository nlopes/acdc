#set document(
  title: "quoted-operators(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[quoted-operators(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"quoted-operators(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"quoted-operators - compare quoted operands"

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"Q01 Double-quoted markup matches."

#"Q02 Single-quoted markup matches."

#"Q03 Every embedded operator stays text."

#"Q04 Unequal strings match."

#"Q05 Less-than uses string order."

#"Q06 Less-than-or-equal includes equality."

#"Q07 Greater-than uses string order."

#"Q08 Greater-than-or-equal includes equality."

#"Q09 Brackets remain inside quoted operands."

#"Q10 Attribute references compare with literal markup."

#"Q11 Attribute references preserve operator text."

#"Q12 Both quote styles represent the empty string."

#"Q13 Inner whitespace remains significant."

#"Q14 Outer whitespace does not enter the operand."

#"Q15 Comparison spaces are optional."

#"Q16 The other quote character is literal."

#"Q17 Double quotes inside single quotes stay literal."

#"Q18 Unicode strings compare across quote styles."

#"Q19 Backslashes stay literal, including before a closing quote."

#"Q20 Quoted numbers compare as strings."

#"Q21 Quoted booleans compare as strings."

#"Q22 Quoted arithmetic remains text."

#"Q23 Unquoted numbers still compare as numbers."

#"Q24 Unquoted booleans retain their meaning."

#"Q25 Content after all conditions remains visible."
