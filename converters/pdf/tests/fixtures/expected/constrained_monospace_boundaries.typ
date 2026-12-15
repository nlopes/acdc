#set document(
  title: "mono-boundaries(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[mono-boundaries(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show regex("[`´]"): set text(features: ("mark": 0))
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
#text(size: 22pt, weight: "bold")[#"mono-boundaries(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"mono-boundaries - adjacent inline formatting"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 "#raw("Code")#strong[#"End"]#"."

#"P02 "#raw("Code")#strong[#"End"]#"."

#"P03 `Code`"#emph[#"End"]#"."

#"P04 `Code`"#emph[#"End"]#"."

#"P05 "#raw("Code")#highlight[#"End"]#"."

#"P06 "#raw("Code")#highlight[#"End"]#"."

#"P07 "#raw("Code")#sub[#"End"]#"."

#"P08 "#raw("Code")#super[#"End"]#"."

#"P09 "#strong[#"Start"]#raw("Code")#"."

#"P10 "#strong[#"Start"]#raw("Code")#"."

#"P11 "#emph[#"Start"]#"`Code`."

#"P12 "#highlight[#"Start"]#raw("Code")#"."

#"P13 "#raw("Code``Next")#"."

#"P14 `Code`word."

#"P15 word`Code`."

#"P16 ` Code`"#strong[#"End"]#"."

#"P17 `Code `"#strong[#"End"]#"."

#"P18 `Code"#"’"#"."

#"P19 "#raw("Code")#"*"#"End*."

#"P20 "#raw("Code")#":End."

#"P21 "#raw("Code")#"😀."

#"P22 é`Code`."

#"P23 `Code`é."

#"P24 `Code`"#emph[#"suffix"]#"."

#"P25 `Code`_suffix."

#"P26 "#raw("Code")#"*suffix."

#"P27 "#strong[#"Start "#raw("Code")]#"."

#"P28 "#emph[#"Start `Code`"]#"."

#"P29 "#highlight[#"Start "#raw("Code")]#"."

#"P30 "#strong[#raw("Bold")]#raw("")#strong[#"End"]#"."

#"P31 "#raw("")#strong[#"End"]#"."

#"P32 "#metadata(none)<id-656d7074792d746172676574>#raw("")#strong[#"End"]#"."

#"P33 "#link("https://example.org")[#raw("Site")]#raw("")#strong[#"End"]#"."

#"P34 "#text(fill: rgb("#bf0000"))[#raw("Code")]#strong[#"End"]#"."

#"P35 "#strong[#"Start"]#text(fill: rgb("#bf0000"))[#raw("Code")]#"."

#"P36 "#raw("Code")#" "#strong[#"End"]#"."

#"P37 "#raw("Code")#strong[#"End"]#"."

#"P38 "#"`"#"Code`"#strong[#"End"]#"."

#"P39 "#"`Code`**End**"#"."

#"P40 "#raw("Code")#" "#strong[#"End"]#"."

#"P41 "#raw("Code")#"#suffix."

#"P42 `Code`"#emph[#"End"]#strong[#"Tail"]#"."

#"P43 "#raw("Code")#strong[#"End"]#raw("Next")#"."

#"P44 "#raw("Code")#"\\End."

#"P45 "#raw("Code")#"=End."

#"P46 "#raw("Code")#"%End."

#"P47 prefix;`Code`"#strong[#"End"]#"."

#"P48 prefix}`Code`"#strong[#"End"]#"."

#"P49 prefix:`Code`"#strong[#"End"]#"."

#"P50 "#"<del>&amp;*bold*&amp;</del>"#"."

#"P51 `Code`\"End."
