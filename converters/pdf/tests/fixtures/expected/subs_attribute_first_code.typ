#set document(
  title: "Attribute first code(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Attribute first code(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#align(center)[
#text(size: 22pt, weight: "bold")[#"Attribute first code(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"attribute-first-code - code formatting after attribute expansion"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"C01 ``."

#"C02 `code `."

#"C03 ` code`."

#"C04 `code `."

#"C05 ` code`."

#"C06 "#raw("code `; tail")#"."

#"C07 "#raw("")#" "#raw("code ")#" "#raw(" code")#"."

#"C08 "#raw("``")#"."

#"C09 "#raw("code ")#"."

#raw(block: true, "C10 ``.")

#raw(block: true, "C11 `code `.")

#"C12 "#raw("café")#strong[#"End"]#"."

#"C13 "#strong[#"``"]#"."

#"C14 "#strong[#raw("café")]#raw("")#"."

#"C15 "#raw("value")#"."

#"C16 "#raw("café `; café")#strong[#"End"]#"."

#"C17 "#metadata(none)<id-6b657074>#raw("café")#"."

#"C18 [.token#literal]``."

#"C19 "#raw("{word}")#" and "#raw("{word}")#"."

#"C20 "#raw("{word}")#"."

#"C21 "#raw("{word}")#"."

#"C22 "#raw("{word}")#"."

#"C23 "#link("https://example.org")[#raw("café")]#raw("")#"."

#"C24 "#link("https://example.org")[#"``"]#"."

#"C25 "#metadata(none)<id-746172676574>#counter(footnote).update(0)#footnote[#"Only once."]#raw("Term")#"."

#"C26 `café`."

#"C27 "#raw("{word}")#"."

#"C28 "#raw("")#" "#raw("code ")#" "#raw(" code")#"."

#raw(block: true, "C29 ``.")

#"C30 "#raw(" ")#"."

#"C31 ``."

#"C32 "#raw("first `; tail")#"."

#raw(block: true, "C33 ` code`.")

#raw(block: true, "C34 café.")

#"C35 `code `."

#"C36 `café`."

#"C37 "#raw("café ")#"."

#"C38 `"#"{word}"#" `."

#"C39 ` "#strong[#"bold"]#"`."
