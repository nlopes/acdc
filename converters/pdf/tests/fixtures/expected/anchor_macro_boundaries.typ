#set document(
  title: "Anchor macros",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Anchor macros]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Anchor macros"]
]
#v(1em)

#metadata(none)<id-636166c3a9>#"Unicode. "#metadata(none)<id-e69db1e4baac>#"More Unicode."

#metadata(none)<id-63616665cc81>#"Combining mark. "#metadata(none)<id-61e280bf62>#"Connector punctuation."

#metadata(none)<id-3a636f6c6f6e>#metadata(none)<id-5f756e646572>#metadata(none)<id-612d622e633a64>#"Targets."

#"before"#metadata(none)<id-6a6f696e6564>#"after."

#"Before"#metadata(none)<id-73686f727468616e64>#"after."

#metadata(none)<id-636f6d6d61>#metadata(none)<id-71756f746564>#metadata(none)<id-657175616c73>#"Labels are text."

#metadata(none)<id-627261636b6574>#metadata(none)<id-6f70656e>#"Bracket labels."

#"See "#context link(query(<id-636166c3a9>).first().location())[#"Cafe"]#", "#context link(query(<id-e69db1e4baac>).first().location())[#"Tokyo"]#", "#context link(query(<id-63616665cc81>).first().location())[#"Decomposed"]#", "#context link(query(<id-61e280bf62>).first().location())[#"Connector"]#", "#context link(query(<id-3a636f6c6f6e>).first().location())[#"Colon"]#", "#context link(query(<id-5f756e646572>).first().location())[#"Underscore"]#", "#context link(query(<id-612d622e633a64>).first().location())[#"Punctuation"]#", "#context link(query(<id-6a6f696e6564>).first().location())[#"Joined"]#", "#context link(query(<id-636f6d6d61>).first().location())[#"Plain, label"]#", "#context link(query(<id-71756f746564>).first().location())[#"\"Quoted\""]#", "#context link(query(<id-657175616c73>).first().location())[#"reftext=Literal,role=red"]#", "#context link(query(<id-627261636b6574>).first().location())[#"Close ] label"]#", "#context link(query(<id-6f70656e>).first().location())[#"Open [ bracket"]#"."

#"anchor:escaped[Escaped]"#" \\"#"anchor:twice[Twice]"#" \\anchor:1bad[Invalid]."

#"anchor:[] anchor:1bad[Digit] anchor:bad/id[Slash] anchor:bad id[Space] anchor:bad@id[At] anchor:bad%id[Percent] anchor:bad,id[Comma] anchor:bad#id[Hash]"

#"anchor:unfinished[Unclosed"

#"anchor:wrapped[Two lines]End."

#"anchor:single[Single]"#" "#"anchor:double[Double]"#" "#"anchor:raw[Raw"#"]"

#raw(block: true, "anchor:code[Code]Literal.")

#raw(block: true, "anchor:indented[Indented]Literal.")

#metadata(none)<id-746f706963f09f9a80>#"Symbol in an ID. "#metadata(none)<id-61c2b762>#"Punctuation in an ID."

#metadata(none)<id-61e2808d62>#"Join control in an ID."

#"See "#context link(query(<id-746f706963f09f9a80>).first().location())[#"Rocket"]#", "#context link(query(<id-61c2b762>).first().location())[#"Middle dot"]#", and "#context link(query(<id-61e2808d62>).first().location())[#"Joiner"]#"."

#"anchor:🚀bad[Symbol start] anchor:bad id[Nonbreaking space]Remain literal."
