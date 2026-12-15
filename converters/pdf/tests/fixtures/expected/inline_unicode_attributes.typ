#set document(
  title: "roles(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[roles(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"roles(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"roles - Unicode inline roles and IDs"

#heading(level: 1)[#"Cases"] <id-5f6361736573>

#"R01 "#strong[#"End"]#"."

#"R02 "#strong[#"End"]#"."

#"R03 "#strong[#"End"]#"."

#"R04 "#emph[#"End"]#"."

#"R05 "#emph[#"End"]#"."

#"R06 "#strong[#"End"]#"."

#"R07 "#strong[#"End"]#"."

#"R08 "#strong[#"End"]#"."

#"R09 "#strong[#"End"]#"."

#"R10 "#strong[#"End"]#"."

#"R11 "#strong[#"End"]#"."

#"R12 "#metadata(none)<id-636166c3a9>#strong[#"End"]#"."

#"R13 "#strong[#"End"]#"."

#"R14 "#strong[#"End"]#"."

#"R15 "#strong[#"End"]#"."

#"R16 "#strong[#"End"]#"."

#"R17 "#strong[#"End"]#"."

#"R18 "#strong[#"End"]#"."

#"R19 "#strong[#"End"]#"."

#"R20 "#raw("Code")#"."

#"R21 "#raw("Code")#"."

#"R22 "#"End"#"."

#"R23 "#"End"#"."

#"R24 "#super[#"End"]#"."

#"R25 "#sub[#"End"]#"."

#"R26 "#"“"#"End"#"”"#"."

#"R27 "#"‘"#"End"#"’"#"."

#"R28 "#metadata(none)<id-c3a9636f6c65>#strong[#"End"]#"."

#"R29 "#metadata(none)<id-e69db1e4baac>#strong[#"End"]#"."

#"R30 "#metadata(none)<id-63616665cc81>#strong[#"End"]#"."

#"R31 "#metadata(none)<id-746f706963f09f9a80>#strong[#"End"]#"."

#"R32 "#metadata(none)<id-73696d706c655f6964>#strong[#"End"]#"."

#"R33 "#metadata(none)<id-6f746865722d6964>#strong[#"End"]#"."

#"R34 "#strong[#"End"]#"."

#"R35 \\"#strong[#"End"]#"."

#"R36 "#strong[#"Before "#emph[#"Inside"]#" After"]#"."

#"R37 "#context link(query(<id-636166c3a9>).first().location())[#"First"]#" "#context link(query(<id-c3a9636f6c65>).first().location())[#"Second"]#" "#context link(query(<id-e69db1e4baac>).first().location())[#"Third"]#" "#context link(query(<id-63616665cc81>).first().location())[#"Fourth"]#" "#context link(query(<id-746f706963f09f9a80>).first().location())[#"Fifth"]#"."

#"R38 "#strong[#"End"]#"."

#"R39 "#strong[#"End"]#"."

#"R40 "#strong[#"End"]#"."

#"R41 "#strong[#"End"]#"."

#"R42 "#strong[#"End"]#"."

#"R43 "#strong[#"End"]#"."

#"R44 "#strong[#"End"]#"."

#"R45 "#strong[#"End"]#"."

#"R46 "#strong[#"End"]#"."

#"R47 "#strong[#"End"]#"."

#"R48 "#strong[#"End"]#"."
