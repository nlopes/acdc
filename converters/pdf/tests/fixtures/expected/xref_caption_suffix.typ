#set document(
  title: "Caption separators",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Caption separators]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_table_color = rgb("#dddddd")
#let _acdc_border = 0.5pt + _acdc_table_color
#let _acdc_divider = 1.25pt + _acdc_table_color
#let _acdc_header_border = (rest: _acdc_border, bottom: _acdc_divider)
#let _acdc_after_header = (rest: _acdc_border, top: _acdc_divider)
#let _acdc_cell = table.cell.with(stroke: _acdc_border)
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Caption separators"]
]
#v(1em)

#"Full: "#link(<id-666967757265>)[#"Figure 9"#", “"#"Figure "#emph[#"title"]#"”"]#"; "#link(<id-7461626c65>)[#"Exhibit 7"#", “"#"Table "#strong[#"title"]#"”"]#"; "#link(<id-6578616d706c65>)[#"Résumé 2"#", “"#"Example title"#"”"]#"; "#link(<id-6c697374696e67>)[#"Code A"#", “"#"Listing title"#"”"]#"."

#"Short: "#link(<id-666967757265>)[#"Figure 9"]#"; "#link(<id-7461626c65>)[#"Exhibit 7"]#"; "#link(<id-6578616d706c65>)[#"Résumé 2"]#"; "#link(<id-6c697374696e67>)[#"Code A"]#"."

#"Basic: "#link(<id-7461626c65>)[#"Table "#strong[#"title"]]#"."

#"Overrides: "#link(<id-7461626c65>)[#"Written label."]#"; "#link(<id-6c6162656c6c6564>)[#"Chosen. "]#"; "#link(<id-6c6162656c6c6564>)[#"Chosen. "]#"."

#"Exact suffix: "#link(<id-7265706561746564>)[#"Exhibit. "]#"; "#link(<id-7265706561746564>)[#"Exhibit. "#", “"#"Repeated suffix"#"”"]#"; "#link(<id-736570617261746f72>)[#""]#"; "#link(<id-736570617261746f72>)[#""#", “"#"Separator only"#"”"]#"."

#"Other endings: "#link(<id-706572696f64>)[#"Exhibit."]#"; "#link(<id-706572696f64>)[#"Exhibit."#", “"#"Period only"#"”"]#"; "#link(<id-737061636573>)[#"Exhibit.  "]#"; "#link(<id-737061636573>)[#"Exhibit.  "#", “"#"Two spaces"#"”"]#"; "#link(<id-636f6c6f6e>)[#"Exhibit: "]#"; "#link(<id-636f6c6f6e>)[#"Exhibit: "#", “"#"Colon suffix"#"”"]#"."

#"Empty caption: "#link(<id-656d707479>)[#"Empty caption"]#"; "#link(<id-656d707479>)[#"Empty caption"]#"."

#metadata(none) <id-666967757265>
#block(width: 100%, breakable: false)[
#docimage("/images/de454d7e4e1cfda7.svg", alt: "Figure", width: 30pt)
#imagecaption[#"Figure 9. "#"Figure "#emph[#"title"]]
]

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7461626c65>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Exhibit 7. "#"Table "#strong[#"title"]]
]
#table(columns: (1fr), align: (left + top), stroke: none, _acdc_cell[#"Cell"

])

#metadata(none) <id-6578616d706c65>
#blocktitle[#"Résumé 2. "#"Example title"]
#examplebox[
#"Body."

]

#metadata(none) <id-6c697374696e67>
#blocktitle[#"Code A. "#"Listing title"]
#raw(block: true, "Code.")

#metadata(none) <id-6c6162656c6c6564>
#blocktitle[#"Exhibit 8. "#"Labelled title"]
#examplebox[
#"Body."
]

#metadata(none) <id-7265706561746564>
#blocktitle[#"Exhibit. . "#"Repeated suffix"]
#examplebox[
#"Body."
]

#metadata(none) <id-736570617261746f72>
#blocktitle[#". "#"Separator only"]
#examplebox[
#"Body."
]

#metadata(none) <id-706572696f64>
#blocktitle[#"Exhibit."#"Period only"]
#examplebox[
#"Body."
]

#metadata(none) <id-737061636573>
#blocktitle[#"Exhibit. "#"Two spaces"]
#examplebox[
#"Body."
]

#metadata(none) <id-636f6c6f6e>
#blocktitle[#"Exhibit: "#"Colon suffix"]
#examplebox[
#"Body."
]

#metadata(none) <id-656d707479>
#blocktitle[#"Empty caption"]
#examplebox[
#"Body."
]

#metadata(none) <id-67656e65726963>
#blocktitle[#"Document 3. "#"Document caption"]
#examplebox[
#"Body."
]

#"Document full: "#link(<id-67656e65726963>)[#"Document 3"#", “"#"Document caption"#"”"]#"."

#"Document short: "#link(<id-67656e65726963>)[#"Document 3"]#"; "#link(<id-7461626c65>)[#"Exhibit 7"]#"."

#"Default: "#link(<id-7461626c65>)[#"Table "#strong[#"title"]]#"."
