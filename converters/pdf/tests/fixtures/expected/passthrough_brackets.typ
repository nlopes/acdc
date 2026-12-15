#set document(
  title: "Passthrough brackets",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Passthrough brackets]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Passthrough brackets"]
]
#v(1em)

#"Before "#link("https://example.org")[#"Label"]#" after."

#"α "#link("https://example.org")[#"é"]#" / "#link("https://example.net")[#"東京"]#" ω."

#metadata(none)<id-746172676574>#"Destination."

#"See "#context link(query(<id-746172676574>).first().location())[#"Destination"]#" and "#context link(query(<id-746172676574>).first().location())[#"Reference"]#"."

#"Note "#counter(footnote).update(0)#footnote[#"Note body."]<id-666f6f746e6f74653a6e6f7465>#"."

#"Reuse "#footnote(<id-666f6f746e6f74653a6e6f7465>)#"."

#"Before "#"one"#"]"#"two"#" after "#"three"#"]"#"four"#"."

#"Before "#strong[#"one"#"]"#"two"]#" after."

#link("https://example.org")[#"Expanded"]

#link("https://example.org")[#"Expanded"]

#link("https://example.org")[#"Label"]

#"link:https://example.org"#"[Label"#"]"

#"one"#"]"#"two "#metadata(none)<__indexterm-1>#"Expanded term"

#link("https://example.org")[#"One"]#" "#link("https://example.net")[#"Two"]

#""#" "#"]"#" "#link("https://example.org")[#"https://example.org"]

#"Unescaped inner closing bracket: "#"link:https://example.org"#"[Label"#"]."

#"Unfinished passthrough: pass:m["#"link:https://example.org"#"[Label\\] after."

#"Escaped passthrough: "#"pass:m[link:https://example.org[Label\\]]"#"."

#"Macros disabled inside: "#"link:https://example.org[Label"#"]"#"."

#"Backslashes: "#"one"#"]"#"two"#" "#"one\\"#"]"#"two"#" "#"one\\\\"#"]"#"two"#" "#"one\\\\\\"#"]"#"two"#"."
