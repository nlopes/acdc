#set document(
  title: "callout-prefixes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[callout-prefixes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_autofit_code(source, body, language: none, extra-width: 0em) = layout(size => {
  let available = calc.max(0pt, size.width - 20pt)
  let decoration-width = measure(h(extra-width)).width
  let widest = source.split("\n").map(line => {
    let code = if language == none { raw(line) } else { raw(line, lang: language) }
    measure(text(size: 1em, code)).width + decoration-width
  }).fold(0pt, calc.max)
  let scale = if widest > available { available / widest } else { 1.0 }
  text(size: calc.max(0.7499999999999999, scale) * 1em, body)
})

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"callout-prefixes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"callout-prefixes - block comment prefixes"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#raw(block: true, "C01 custom (1)\nC02 other // (1)\nC03 adjacent (1)\nC04 double space %  (1)\nC05 repeated %(1)\nC06 escaped % <1>\nC07 adjacent markers (1)(2)\nC08 nontrailing % <1> (2)\nC09 bare marker (1)\nC10 trailing text % <1> tail")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"First."],
[#"(2)"], [#"Second."],
)

#raw(block: true, "C11 empty // (1)\nC12 empty -- (1)\nC13 empty # (1)\nC14 empty ;; (1)\nC15 empty XML <!--1-->")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Empty disables prefix removal."],
)

#raw(block: true, "C16 quoted empty // (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Quoted empty prefix."],
)

#raw(block: true, "C17 café (1)\nC18 unrelated % (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Unicode prefix."],
)

#raw(block: true, "C19 authored space (1)\nC20 optional extra space (1)\nC21 missing authored space //(1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Prefix with trailing space."],
)

#raw(block: true, "C22 literal pattern (1)\nC23 not a pattern abc (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Regex characters are literal."],
)

#raw(block: true, "C24 literal (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Literal block."],
)

#raw(block: true, "C25 literal paragraph (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Literal paragraph."],
)

#raw(block: true, "C26 source paragraph (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Source paragraph."],
)

#raw(block: true, "C27 fenced (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Fenced source."],
)

#raw(block: true, "C28 restored (1)\nC29 default XML (1)\nC30 default XML (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Default behavior returns."],
)

#raw(block: true, "C31 document attribute % (1)\nC32 document attribute (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Only block attributes select the prefix."],
)

#raw(block: true, "C33 no icons (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"PDF prefix removal does not depend on icons."],
)

#raw(block: true, "C34 positional attribute (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"A positional word does not set the prefix."],
)

#raw(block: true, "C35 tab %   (1)\nC36 nonbreaking space % (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Only an ASCII space can follow the prefix."],
)

#_acdc_autofit_code("C37 fitted (1)\nC38 numbered (1)")[
#raw(block: true, "C37 fitted (1)\nC38 numbered (1)")

]

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Line options and fitted code keep the same prefix policy."],
)
