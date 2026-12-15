#set document(
  title: "Block Attribute Parity",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Block Attribute Parity]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show regex("[`´]"): set text(features: ("mark": 0))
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
#let callout(kind, body) = pad(left: 0pt, block(width: 100%, inset: (x: 12pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: 12pt, align: (x, _) => if x == 0 { center + horizon } else { left + top }, text(fill: rgb("#111111"), weight: 700, upper(kind)), grid.cell(stroke: (left: 0.75pt + rgb("#e5e7eb")), inset: (left: 12pt), body))))
#let checkbox(checked) = box(height: 0.85em, width: 0.85em, baseline: 0.15em, radius: 2pt, stroke: 0.75pt + rgb("#9ca3af"), fill: if checked { rgb("#374151") } else { white })
#let hr() = block(above: 1.2em, below: 1.2em, line(length: 100%, stroke: 0.75pt + rgb("#e5e7eb")))
#let docimage(path, alt: none, width: none, ratio: none, destination: none) = block(width: 100%, radius: 4pt, clip: true, layout(size => {
  let resolved-width = if ratio != none { ratio * size.width } else if width != none { calc.min(width, size.width) } else { auto }
  let content = image(path, alt: alt, width: resolved-width)
  if destination == none { content } else { link(destination, content) }
}))
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])
#set table(stroke: (_, y) => (bottom: 0.75pt + rgb("#e5e7eb")), inset: (x: 0.6em, y: 0.45em))
#let tableemphasis(body) = {
  show strong: set text(style: "normal")
  text(style: "italic", body)
}
#let tablestrong(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}
#let tableheader(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Block Attribute Parity"]
]
#v(1em)

#heading(level: 1)[#"Delimiters and slots"] <id-5f64656c696d69746572735f616e645f736c6f7473>

#blockquote[
#"Balanced brackets."


#text(style: "normal")[
#attribution[#"A [x] B"#", "#"Notes"]

]
]

#blockquote[
#"Unmatched opening bracket."


#text(style: "normal")[
#attribution[#"A [x"#", "#"Notes"]

]
]

#blockquote[
#"Extra closing bracket."


#text(style: "normal")[
#attribution[#"A ] B"#", "#"Notes"]

]
]

#blockquote[
#"Unquoted comma."


#text(style: "normal")[
#attribution[#"https://example.com[Someone"#", "#"Part 1]"]

]
]

#blockquote[
#"Quoted comma."


#text(style: "normal")[
#attribution[#"https://example.com[Someone, Part 1]"#", "#"Final"]

]
]

#blockquote[
#"Quote-delimited slot."


#text(style: "normal")[
#attribution[#"Quoted author"#", "#"Adjacent citation"]

]
]

#blockquote[
#"Empty slot."

]

#blockquote[
#"Named slot."

]

#blockquote[
#"Named author."


#text(style: "normal")[
#attribution[#"Named Author"#", "#"Positional Citation"]

]
]

#blockquote[
#"Named citation."


#text(style: "normal")[
#attribution[#"Positional Author"#", "#"Named Citation"]

]
]

#blockquote[
#"Both fields named."


#text(style: "normal")[
#attribution[#"Named Author"#", "#"Named Citation"]

]
]

#blockquote[
#"Unset None value."

]

#blockquote[
#"Quoted None value."


#text(style: "normal")[
#attribution[#"None"#", "#"Quoted Literal"]

]
]

#blockquote[
#"Positional None value."


#text(style: "normal")[
#attribution[#"None"#", "#"Positional Literal"]

]
]

#blockquote[
#"Spaced equals signs."


#text(style: "normal")[
#attribution[#"Comma, Author"#", "#"Work"]

]
]

#blockquote[
#"Expanded slots."


#text(style: "normal")[
#attribution[#"Ada Lovelace"#", "#"Notes"]

]
]

#heading(level: 1)[#"Stacked lists"] <id-5f737461636b65645f6c69737473>

#blockquote[
#"Named-only stack."


#text(style: "normal")[
#attribution[#"Original Author"#", "#"Named Citation"]

]
]

#blockquote[
#"Positional overlay stack."


#text(style: "normal")[
#attribution[#"Replacement Author"#", "#"Original Citation"]

]
]

#verse[#"Style replacement stack."]

#attribution[#"Replacement Poet"#", "#"Replacement Poem"]

#heading(level: 1)[#"Substitutions"] <id-5f737562737469747574696f6e73>

#blockquote[
#"Unquoted values."


#text(style: "normal")[
#attribution[#"Ada *Lovelace*"#", "#"`Notes`"]

]
]

#blockquote[
#"Double-quoted values."


#text(style: "normal")[
#attribution[#"Grace *Hopper*"#", "#"`Compiler`"]

]
]

#blockquote[
#"Single-quoted formatting."


#text(style: "normal")[
#attribution[#"Margaret "#strong[#"Hamilton"]#", "#raw("Apollo")]

]
]

#blockquote[
#"Escaped single quote."


#text(style: "normal")[
#attribution[#"A"#"’"#"B"#", "#"Notes"]

]
]

#blockquote[
#"Unquoted macros."


#text(style: "normal")[
#attribution[#"https://example.com[Literal Author]"#", "#"https://example.org[Literal Work]"]

]
]

#blockquote[
#"Single-quoted macros."


#text(style: "normal")[
#attribution[#link("https://example.com")[#"Linked Author"]#", "#link("https://example.org")[#"Linked Work"]]

]
]

#blockquote[
#"Named substitutions."


#text(style: "normal")[
#attribution[#"Named "#strong[#"Author"]#", "#raw("Named Work")]

]
]

#heading(level: 1)[#"Quote and verse forms"] <id-5f71756f74655f616e645f76657273655f666f726d73>

#blockquote[
#"Styled quote paragraph."
#text(style: "normal")[
#attribution[#"Paragraph "#strong[#"Author"]#", "#raw("Paragraph Work")]

]
]

#blockquote[
#"Citation-only quote paragraph."]

#verse[#"Styled verse paragraph."]

#attribution[#"Paragraph "#strong[#"Poet"]#", "#raw("Paragraph Poem")]

#verse[#"Delimited verse block."]

#attribution[#"Block "#strong[#"Poet"]#", "#raw("Block Poem")]

#heading(level: 1)[#"Styles and context slots"] <id-5f7374796c65735f616e645f636f6e746578745f736c6f7473>

#metadata(none) <id-7374796c65642d71756f7465>
#blockquote[
#"Adjacent shorthand."


#text(style: "normal")[
#attribution[#"Ada"]

]
]

#"Spaces disable shorthand."

#"Bracketed unknown style."

#"[[not an anchor]] Double-bracket anchor syntax with spaces remains text."

#metadata(none) <id-6f6e6c792d6964>
#text(size: 1.25em)[#"Shorthand-only metadata."]

#raw(block: true, "fn main() {}")

#raw(block: true, "slot three is not a language")

#raw(block: true, "empty language slot")

#raw(block: true, "puts \"styled source paragraph\"")

#block[#"sqrt(4) = 2"]
