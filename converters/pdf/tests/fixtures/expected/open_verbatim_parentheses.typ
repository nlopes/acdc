#set document(
  title: "Untitled",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Untitled]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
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
#metadata(none) <id-6e6f726d3a636c6d756c685f6f70>
#block(width: 100%, above: 0pt, below: 0.5em)[
#text(weight: "bold")[#"Operation"]
]

#raw(block: true, "let rs1_val = X(rs1);\nlet rs2_val = X(rs2);\nlet output : xlenbits = 0;\n\nforeach (i from 1 to xlen by 1) {\n   output = if ((rs2_val >> i) & 1)\n            then output ^ (rs1_val >> (xlen - i));\n            else output;\n}\n\nX[rd] = output")

#raw(block: true, "((visible)) (((hidden))) indexterm:[hidden] (1)")

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Parentheses stay literal."],
)

#raw(block: true, "if ((value >> shift) & 1) then f((value));")

#raw(block: true, "if ((value >> shift) & 1) then f((value));")

#"An ordinary open block keeps "#metadata(none)<__indexterm-1>#"visible"#" and "#metadata(none)<__indexterm-2>#" index terms."
