#set document(
  title: "brace-escapes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[brace-escapes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en", hyphenate: false)
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show heading: set text(font: ("IBM Plex Serif", "Noto Color Emoji"), weight: 700, fill: rgb("#000000"))
#show heading.where(level: 1): set text(size: 24pt)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#show raw: set text(font: ("IBM Plex Mono", "Noto Color Emoji"))
#set raw(theme: none)
#show raw.where(block: false): set text(fill: rgb("#000000"))

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"brace-escapes(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"brace-escapes - preserve escaped attribute references"

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"E01 "#"{value}"#" / "#"{value}"#" / "#"{value}"#" / Expanded."

#"E02 "#"{missing}"#" / "#"{missing}"#" / "#"{missing}"#"."

#"E03 "#"{empty}"#" / "#"{empty}"#" / "#"{empty}"#" / ."

#"E04 "#"{markup}"#" / "#"{markup}"#" / "#"{markup}"#"."

#"E05 α "#"{value}"#" β "#"{value}"#" γ."

#"E06 "#"{value}"#"{value}"#"Expanded / x"#"{value}"#"y."

#"E07 \\"#"{value}"#" / \\"#"{value}"#" / \\\\"#"{value}"#"."

#"E08 {value\\\\} / \\{value\\\\} / {value\\\\\\}."

#"E09 \\{bad name} / {bad name\\} / \\{bad name\\}."

#"E10 \\{} / {\\} / {unfinished\\."

#"E11 "#strong[#"{value}"#" and "#"{value}"#" and "#"{value}"]#"."

#"E12 "#raw("{value}")#" / "#raw("{value}")#" / "#raw("{value}")#"."

#"E13 "#link("https://example.org")[#"{value}"#" / "#"{value}"#" / "#"{value}"]#"."

#"E14 "#counter(footnote).update(0)#footnote[#"{value}"#" / "#"{value}"#" / "#"{value}"]<id-666f6f746e6f74653a6e>#"."

#"E15 "#metadata(none)<__indexterm-1>#"{value}"#" / "#metadata(none)<__indexterm-2>#"{value}"#" / "#metadata(none)<__indexterm-3>#"{value}"#"."

#"E16 "#"\\{value}"#" / "#"{value\\}"#" / "#"\\{value\\}"#"."

#"E17 "#"\\{value} / {value\\} / \\{value\\}"#"."

#"E18 "#"{value}"#" / "#"{value}"#" / "#"{value}"#" / "#"Expanded"#"."

#"E19 "#"\\{value} / {value\\} / \\{value\\} / {value}"#"."

#"E21 "#"\\{bad name} / {bad name\\} / \\{bad name\\} / \\{}"#"."

#"E22 "#"{_value_}"#" / "#"{_value_}"#" / "#"{_value_}"#"."

#"E20 "#"{value}"#" / "#"{value}"#" / Later."
