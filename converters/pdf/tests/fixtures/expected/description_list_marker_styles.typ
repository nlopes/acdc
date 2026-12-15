#set document(
  title: "Ordered and unordered description lists",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Ordered and unordered description lists]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Ordered and unordered description lists"]
]
#v(1em)

#heading(level: 1)[#"Ordered style"] <id-5f6f7264657265645f7374796c65>

#metadata(none) <id-6f7264657265642d7465726d73>
#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"First term"#":"] #"First definition."]
  + #block(width: 100%)[#strong[#"Question?"] #"The punctuation is not duplicated."]
  + #block(width: 100%)[#strong[#"Third term"#":"] #"The answer has "#strong[#"strong"]#" and "#raw("code")#" text."]
]

#"See "#context link(query(<id-6f7264657265642d7465726d73>).first().location())[#"Ordered terms"]#"."

#heading(level: 1)[#"Unordered style"] <id-5f756e6f7264657265645f7374796c65>

#[
#set list(marker: box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))))
  - #block(width: 100%)[#strong[#"Alpha"#":"] #"Value A."]
  - #block(width: 100%)[#strong[#"Beta"#":"] #"Value B."]
]

#heading(level: 1)[#"Stacked answer"] <id-5f737461636b65645f616e73776572>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"Stacked term"]#linebreak()
#"The answer starts on the next line."]
  + #block(width: 100%)[#strong[#"Second stacked term"]#linebreak()
#"Another answer."]
]

#heading(level: 1)[#"Stacked custom subject stop"] <id-5f737461636b65645f637573746f6d5f7375626a6563745f73746f70>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"Explicit stop"#";"]#linebreak()
#"The answer is stacked after a semicolon."]
]

#heading(level: 1)[#"Custom subject stop"] <id-5f637573746f6d5f7375626a6563745f73746f70>

#[
#set list(marker: box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))))
  - #block(width: 100%)[#strong[#"Custom stop"#";"] #"The term ends with a semicolon."]
  - #block(width: 100%)[#strong[#"Already punctuated!"] #"The existing punctuation remains."]
]

#heading(level: 1)[#"Ignored alignment role"] <id-5f69676e6f7265645f616c69676e6d656e745f726f6c65>

#[
#set list(marker: box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))))
  - #block(width: 100%)[#strong[#"Left aligned"#":"] #"The ordinary role does not change list alignment."]
]

#heading(level: 1)[#"Shared terms"] <id-5f7368617265645f7465726d73>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"Short name"#":"]#linebreak()#strong[#"Long name"#":"] #"Both terms share this answer."]
]

#heading(level: 1)[#"Attached content"] <id-5f61747461636865645f636f6e74656e74>

#[
#set list(marker: box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))))
  - #block(width: 100%)[#strong[#"Steps"#":"] #"Start here."

  - #"First supporting point"
  - #"Second supporting point"

]
  - #block(width: 100%)[#strong[#"More detail"#":"]

#"An attached paragraph."

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"Nested term"#":"] #"Nested answer."]
]

]
]

#heading(level: 1)[#"Ignored numbering controls"] <id-5f69676e6f7265645f6e756d626572696e675f636f6e74726f6c73>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#strong[#"One"#":"] #"Starts at one."]
  + #block(width: 100%)[#strong[#"Two"#":"] #"Continues at two."]
]
