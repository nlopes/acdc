#set document(
  title: "callouts(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[callouts(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"callouts(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"callouts - test standalone callouts"

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#heading(level: 2)[#"Mixed"] <id-5f6d69786564>

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
[#"(3)"], [#"Gamma."],
[#"(4)"], [#"Delta."],
)

#heading(level: 2)[#"Out of order"] <id-5f6f75745f6f665f6f72646572>

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
[#"(3)"], [#"Gamma."],
[#"(4)"], [#"Delta."],
)

#heading(level: 2)[#"Large number"] <id-5f6c617267655f6e756d626572>

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
)

#heading(level: 2)[#"After listing"] <id-5f61667465725f6c697374696e67>

#raw(block: true, "code (1) (2)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
)

#heading(level: 2)[#"Intervening paragraph"] <id-5f696e74657276656e696e675f706172616772617068>

#raw(block: true, "code (1) (2)")

#"Prose."

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
)

#heading(level: 2)[#"Intervening blank code"] <id-5f696e74657276656e696e675f626c616e6b5f636f6465>

#raw(block: true, "code (1)")

#raw(block: true, "no markers")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
)

#heading(level: 2)[#"Two listings"] <id-5f74776f5f6c697374696e6773>

#raw(block: true, "first (1)")

#raw(block: true, "second (2)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."],
[#"(2)"], [#"Beta."],
)

#heading(level: 2)[#"Nested catalog"] <id-5f6e65737465645f636174616c6f67>

#raw(block: true, "outer (1) (2)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Alpha."

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Inner."],
)

],
[#"(2)"], [#"Beta."],
)
