#set document(
  title: "Inline IDs and roles",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Inline IDs and roles]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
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
#text(size: 22pt, weight: "bold")[#"Inline IDs and roles"]
]
#v(1em)

#"A "#metadata(none)<id-626f6c642d6964>#strong[#"bold"]#", "#metadata(none)<id-6974616c69632d6964>#emph[#"italic"]#", "#metadata(none)<id-6d6f6e6f2d6964>#raw("mono")#", "#metadata(none)<id-6d61726b2d6964>#"mark"#", "#metadata(none)<id-7375622d6964>#sub[#"sub"]#", "#metadata(none)<id-73757065722d6964>#super[#"super"]#", "#metadata(none)<id-646f75626c652d6964>#"“"#"double"#"”"#", and "#metadata(none)<id-73696e676c652d6964>#"‘"#"single"#"’"#"."

#"See "#context link(query(<id-626f6c642d6964>).first().location())[#"[bold-id]"]#", "#context link(query(<id-6974616c69632d6964>).first().location())[#"italic link"]#", "#context link(query(<id-6d6f6e6f2d6964>).first().location())[#"mono link"]#", "#context link(query(<id-6d61726b2d6964>).first().location())[#"mark link"]#", "#context link(query(<id-7375622d6964>).first().location())[#"sub link"]#", "#context link(query(<id-73757065722d6964>).first().location())[#"super link"]#", "#context link(query(<id-646f75626c652d6964>).first().location())[#"double link"]#", and "#context link(query(<id-73696e676c652d6964>).first().location())[#"single link"]#"."

#highlight[#"plain highlight"]

#metadata(none)<id-6d61726b2d6f70656e2d6964>#underline[#"attributed span with an ID and role"]

#strike[#"line-through"]

#underline[#"underline"]

#overline[#"overline"]

#text(size: 1.2em)[#"big"]

#text(size: 0.8em)[#"small"]

#text(fill: rgb("#606060"))[#"gray"]

#text(fill: rgb("#bfbfbf"))[#"white"]

#highlight(fill: rgb("#000000"))[#"black-background"]

#highlight(fill: rgb("#fa0000"))[#"red-background"]

#metadata(none)<id-6261636b67726f756e642d726f6c652d6964>#highlight(fill: rgb("#fa0000"))[#underline[#"background span with an ID and role"]]

#text(fill: rgb("#bf0000"))[#underline[#"combined known"]]

#"custom role"

#strike[#"mixed role"]

#strong[#"custom bold"]

#underline[#emph[#"mixed italic"]]
