#set document(
  title: "Collapsible examples",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Collapsible examples]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)
#let captiontext(body) = {
  show strong: set text(fill: rgb("#333333"), weight: 700, style: "normal")
  show emph: it => text(style: "italic", it.body)
  text(size: 0.91em, weight: 400, style: "italic", fill: rgb("#333333"), body)
}
#let blocktitle(body) = {
  block(width: 100%, above: 19.15pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let imagecaption(body) = {
  block(height: 8pt, above: 0pt, below: 0pt)
  block(width: 100%, above: 0pt, below: 19.15pt, align(left, captiontext(body)))
}
#let admonitiontitle(body) = {
  block(width: 100%, above: 0pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let abstract(body) = block(width: 100%, text(size: 13.75pt, style: "italic", fill: rgb("#4b5563"), body))
#let abstracttitle(body) = block(width: 100%, below: 0.5em, align(center, text(size: 12pt, weight: 700, fill: rgb("#000000"), body)))
#let blockquote(body) = block(width: 100%, inset: (left: 12pt), stroke: (left: 3pt + rgb("#d1d5db")), text(style: "italic", fill: rgb("#4b5563"), body))
#let examplebox(body) = block(width: 100%, fill: rgb("#f3f4f6"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebarbox(body) = block(width: 100%, fill: rgb("#f3f4f6"), stroke: 0.75pt + rgb("#e5e7eb"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebartitle(body) = align(center, text(weight: "bold", body))
#let verse(body) = block(inset: (left: 12pt), text(fill: rgb("#4b5563"), body))
#let attribution(body) = block(inset: (left: 12pt), above: 0.6em, text(size: 0.9em, fill: rgb("#4b5563"))[— #body])
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Collapsible examples"]
]
#v(1em)

#blocktitle[#"Example 1. "#"Before"]
#examplebox[
#"Normal example before the disclosures."

]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Collapsed block"]])
#block(inset: (left: 1em), above: 0.3em)[
#"Collapsed content remains visible in PDF."


]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Open block"]])
#block(inset: (left: 1em), above: 0.3em)[
#"The open option produces the same expanded PDF content."


]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Details"]])
#block(inset: (left: 1em), above: 0.3em)[
#"An untitled disclosure uses the Details label."


]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Explicit options and caption"]])
#block(inset: (left: 1em), above: 0.3em)[
#"The caption override is ignored for a disclosure."


]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Details"]])
#block(inset: (left: 1em), above: 0.3em)[
#"Collapsible paragraph without a title."
]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Collapsed paragraph"]])
#block(inset: (left: 1em), above: 0.3em)[
#"Collapsible paragraph with a title."
]
]

#block(width: 100%, below: 0.8em)[
#grid(columns: (0.8em, 1fr), column-gutter: 0.2em, align: top, [#box(width: 0.8em, height: 0.8em, baseline: 0.1em, align(center + horizon, rotate(90deg, origin: center, text(weight: "bold", size: 0.8em, ">"))))], [#captiontext[#"Styled open block"]])
#block(inset: (left: 1em), above: 0.3em)[
#"An example-styled open block is also a disclosure."


]
]

#blocktitle[#"Ordinary open block"]
#"The option does not turn an ordinary open block into an example."

#blocktitle[#"Example 2. "#"Style, not option"]
#examplebox[
#"The collapsible style remains a normal example."

]

#blocktitle[#"Example 3. "#"After"]
#examplebox[
#"Normal example after the disclosures."

]
