#set document(
  title: "Link label brackets",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Link label brackets]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Link label brackets"]
]
#v(1em)

#"Before "#link("https://example.org")[#"One "#"]"#" two"]#" after."

#"Before "#link("https://example.org")[#"One "#"]"#" two"]#" and "#link("mailto:test@example.org")[#"Mail "#"]"#" label"]#"."

#link("guide.html")[#"Relative "#"]"#" label"]

#link("https://example.org")[#strong[#"Bold "#"]"#" label"]#" and "#emph[#"italic"]]

#text(fill: rgb("#006000"))[#link("https://example.org")[#"Label "#"]"#" tail"]]

#text(fill: rgb("#006000"))[#link("https://example.org")[#"Quoted "#"]"#" label"]]

#text(fill: rgb("#006000"))[#link("https://example.org")[#"Quoted "#"]"#" label"]]

#link("https://example.org")[#"Window "#"]"#" label"]

#"α "#link("https://example.org")[#"é "#"]"#" café"]#" ω."

#link("https://example.org")[#"Line "#"]"#" two"]

#link("https://example.org")[#"Expanded "#"]"#" tail"]

#link("https://example.org")[#"Comma, "#"]"#" label"]

#link("https://example.org")[#"]"#"first"]#" and "#link("https://example.org")[#"]"]#"."

#link("https://example.org")[#"One "#"]"#"]"#" two"]

#link("https://example.org")[#"One [two"#"]"#" three"]

#link("https://example.org")[#"One "#"]"#" two"]#" "#link("https://example.org")[#"One "#"\\]"#" two"]#" "#link("https://example.org")[#"One "#"\\\\]"#" two"]#" "#link("https://example.org")[#"One "#"\\\\\\]"#" two"]

#"Unfinished: "#"link:https://example.org"#"[Label \\] tail."

#"Escaped: \\"#link("https://example.org")[#"One "#"]"#" two"]#"."

#"Control: "#link("https://example.org")[#"Plain"]#" and "#link("https://example.org")[#"One [two] three"]#"."

#link("https://example.org")[#"One "#"]"#" "#metadata(none)<__indexterm-1>#"term"#" two"]

#link("https://example.org")[#"One "#"]"#" "#counter(footnote).update(0)#footnote[#"Note body."]<id-666f6f746e6f74653a6e6f7465>#" two"]

#"Reuse "#footnote(<id-666f6f746e6f74653a6e6f7465>)#"."
