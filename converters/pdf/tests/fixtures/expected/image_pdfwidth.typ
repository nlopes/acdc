#set document(
  title: "Image pdfwidth",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Image pdfwidth]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let docimage(path, alt: none, width: none, ratio: none, destination: none) = block(width: 100%, radius: 4pt, clip: true, layout(size => {
  let resolved-width = if ratio != none { ratio * size.width } else if width != none { calc.min(width, size.width) } else { auto }
  let content = image(path, alt: alt, width: resolved-width)
  if destination == none { content } else { link(destination, content) }
}))
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Image pdfwidth"]
]
#v(1em)

#heading(level: 1)[#"Block images"] <id-5f626c6f636b5f696d61676573>

#"No local dimensions; the document attribute does not provide a default:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Document attribute only")

#"Generic positional width, 40px:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Generic positional", width: 30pt)

#"Generic named width, 40px:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Generic named", width: 30pt)

#"PDF width, 40pt:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "PDF points", width: 40pt)]

#"PDF width overrides generic width:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Precedence", width: 60pt)]

#"Generic percentage, capped at the content width:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Generic percentage", ratio: 1)

#"PDF percentage, allowed to exceed the content width:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "PDF percentage", width: 200%)]

#"Generic unit-suffixed width is ignored:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Generic units")

#"PDF width accepts CSS pixels:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "PDF pixels", width: 30pt)]

#"PDF width accepts physical units:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "PDF inches", width: 72pt)]

#"PDF width can scale the intrinsic width:"

#block(width: 100%, radius: 4pt, clip: false)[#context layout(size => { let body = scale(x: 50%, y: 50%, reflow: true, image("/images/de454d7e4e1cfda7.svg", alt: "Intrinsic ratio")); let body-width = measure(body).width; if body-width > size.width { let factor = size.width / body-width * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } })]

#"PDF width can use the page width:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Viewport ratio", width: 297.638pt)]

#"An invalid PDF width still overrides the generic width:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Invalid PDF width", width: 0pt)]

#heading(level: 1)[#"Inline images"] <id-5f696e6c696e655f696d61676573>

#"No local dimensions: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Document attribute only"))#" after."

#"Generic positional width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Generic positional", width: 30pt))#" after."

#"Generic named width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Generic named", width: 30pt))#" after."

#"PDF width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "PDF points", width: 40pt))#" after."

#"PDF width overrides generic width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Precedence", width: 60pt))#" after."

#"Generic oversized percentage: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Generic percentage", width: 100%))#" after."

#"PDF oversized percentage: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "PDF percentage", width: 100%))#" after."

#"Generic unit-suffixed width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Generic units"))#" after."

#"PDF width in CSS pixels: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "PDF pixels", width: 30pt))#" after."

#"PDF width in inches: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "PDF inches", width: 72pt))#" after."

#"PDF intrinsic ratio: before "#box(context layout(size => { let body = scale(x: 50%, y: 50%, reflow: true, image("/images/de454d7e4e1cfda7.svg", alt: "Intrinsic ratio")); let body-width = measure(body).width; if body-width > size.width { let factor = size.width / body-width * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } }))#" after."

#"Inline PDF viewport units fall back to points: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Viewport fallback", width: 50pt))#" after."

#"Invalid PDF width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Invalid PDF width", width: 0pt))#" after."
