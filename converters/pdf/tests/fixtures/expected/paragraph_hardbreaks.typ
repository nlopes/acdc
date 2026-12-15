#set document(
  title: "Paragraph Hard Breaks",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Paragraph Hard Breaks]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Paragraph Hard Breaks"]
]
#v(1em)

#blocktitle[#"Header document attribute"]
#"Header first"#linebreak()#"Header second"

#blocktitle[#"Default paragraph"]
#"Default first Default second"

#blocktitle[#"Repeated normal spaces"]
#"Repeated normal spaces"

#blocktitle[#"Shorthand option"]
#"Shorthand first"#linebreak()#"Shorthand second"

#blocktitle[#"Named options"]
#"Options first"#linebreak()#"Options second"

#blocktitle[#"Named opts"]
#"Opts first"#linebreak()#"Opts second"

#blocktitle[#"Explicit break"]
#"Explicit first"#linebreak()#"Explicit second"

#blocktitle[#"Formatted content"]
#"Formatted "#strong[#"bold first"#linebreak()#"bold second"]#" and "#emph[#"italic first"#linebreak()#"italic second"]#"."

#blocktitle[#"Role does not enable hard breaks"]
#"Role first Role second"

#blocktitle[#"Style does not enable hard breaks"]
#"Style first Style second"

#blocktitle[#"Empty middle line"]
#"Middle first"#linebreak()#linebreak()#"Middle third"

#blocktitle[#"Leading empty line"]
#linebreak()#"Leading second"

#blocktitle[#"Repeated empty lines"]
#linebreak()#"Repeated second"#linebreak()#linebreak()#"Repeated fourth"

#blocktitle[#"Literal paragraph"]
#raw(block: true, "Literal   paragraph first\nLiteral paragraph second")

#blocktitle[#"Literal block"]
#raw(block: true, "Literal   block first\nLiteral block second")

#blocktitle[#"Listing paragraph"]
#raw(block: true, "Listing   paragraph first\nListing paragraph second")

#blocktitle[#"Listing block"]
#raw(block: true, "Listing   block first\nListing block second")

#blocktitle[#"Source paragraph"]
#raw(block: true, "puts \"source   paragraph first\"\nputs \"source paragraph second\"")

#blocktitle[#"Source block"]
#raw(block: true, "puts \"source   block first\"\nputs \"source block second\"")

#blocktitle[#"Verse paragraph"]
#verse[#"Verse   paragraph first\nVerse paragraph second"]

#blocktitle[#"Verse block"]
#verse[#"Verse   block first\nVerse block second"]

#blocktitle[#"Canonical document attribute"]
#"Canonical first"#linebreak()#"Canonical second"

#blockquote[
#"Nested first"#linebreak()#"Nested second"

]

  - #"List first"#linebreak()#"List second"

#blocktitle[#"Canonical attribute unset"]
#"Canonical unset first Canonical unset second"

#blocktitle[#"Alias with a value"]
#"Alias value first"#linebreak()#"Alias value second"

#blocktitle[#"Compound option does not propagate"]
#blockquote[
#"Compound first Compound second"

]
