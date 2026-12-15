#set document(
  title: "Block image dimensions",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Block image dimensions]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Block image dimensions"]
]
#v(1em)

#heading(level: 1)[#"Intrinsic syntax"] <id-5f696e7472696e7369635f73796e746178>

#docimage("/images/7e994247ede781e7.svg", alt: "Intrinsic syntax")

#heading(level: 1)[#"Numeric width"] <id-5f6e756d657269635f7769647468>

#docimage("/images/7e994247ede781e7.svg", alt: "Numeric width", width: 90pt)

#heading(level: 1)[#"Named numeric width"] <id-5f6e616d65645f6e756d657269635f7769647468>

#docimage("/images/7e994247ede781e7.svg", alt: "Named numeric width", width: 90pt)

#heading(level: 1)[#"Percentage width"] <id-5f70657263656e746167655f7769647468>

#docimage("/images/7e994247ede781e7.svg", alt: "Percentage width", ratio: 0.4)

#heading(level: 1)[#"Width and height"] <id-5f77696474685f616e645f686569676874>

#docimage("/images/7e994247ede781e7.svg", alt: "Width and height", width: 90pt)

#heading(level: 1)[#"Named width and height"] <id-5f6e616d65645f77696474685f616e645f686569676874>

#docimage("/images/7e994247ede781e7.svg", alt: "Named width and height", width: 90pt)

#heading(level: 1)[#"Height only"] <id-5f6865696768745f6f6e6c79>

#docimage("/images/7e994247ede781e7.svg", alt: "Height only")

#heading(level: 1)[#"Invalid unit"] <id-5f696e76616c69645f756e6974>

#docimage("/images/7e994247ede781e7.svg", alt: "Invalid unit")

#heading(level: 1)[#"Oversized width"] <id-5f6f76657273697a65645f7769647468>

#docimage("/images/7e994247ede781e7.svg", alt: "Oversized width", width: 750pt)
