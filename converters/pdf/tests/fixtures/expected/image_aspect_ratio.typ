#set document(
  title: "Image aspect ratios",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Image aspect ratios]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Image aspect ratios"]
]
#v(1em)

#heading(level: 1)[#"Block SVG"] <id-5f626c6f636b5f737667>

#"Generic width only:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "SVG width", width: 90pt)

#"Generic width and ignored height:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "SVG width and height", width: 90pt)

#"Ignored height only:"

#docimage("/images/de454d7e4e1cfda7.svg", alt: "SVG height")

#"PDF width only:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "SVG PDF width", width: 90pt)]

#heading(level: 1)[#"Block raster"] <id-5f626c6f636b5f726173746572>

#"Generic width only:"

#docimage("/images/fe563ee2ab8c4caa.jpg", alt: "Raster width", width: 90pt)

#"Generic width and ignored height:"

#docimage("/images/fe563ee2ab8c4caa.jpg", alt: "Raster width and height", width: 90pt)

#"PDF width only:"

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/fe563ee2ab8c4caa.jpg", alt: "Raster PDF width", width: 90pt)]

#heading(level: 1)[#"Inline SVG"] <id-5f696e6c696e655f737667>

#"Width only: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "SVG width", width: 90pt))#" after."

#"Width and ignored height: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "SVG width and height", width: 90pt))#" after."

#"Ignored height only: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "SVG height"))#" after."

#"PDF width only: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "SVG PDF width", width: 90pt))#" after."

#heading(level: 1)[#"Inline raster"] <id-5f696e6c696e655f726173746572>

#"Width only: before "#box(image("/images/fe563ee2ab8c4caa.jpg", alt: "Raster width", width: 90pt))#" after."

#"Width and ignored height: before "#box(image("/images/fe563ee2ab8c4caa.jpg", alt: "Raster width and height", width: 90pt))#" after."

#"PDF width only: before "#box(image("/images/fe563ee2ab8c4caa.jpg", alt: "Raster PDF width", width: 90pt))#" after."
