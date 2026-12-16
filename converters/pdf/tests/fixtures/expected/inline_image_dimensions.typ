#set document(
  title: "Inline image dimensions",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Inline image dimensions]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Inline image dimensions"]
]
#v(1em)

#"No dimensions: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Intrinsic"))#" after."

#"Positional width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Numeric", width: 90pt))#" after."

#"Named width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Named", width: 90pt))#" after."

#"Percentage width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Percentage", width: 40%))#" after."

#"Width and height: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Both", width: 90pt))#" after."

#"Named width and height: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Named both", width: 90pt))#" after."

#"Height only: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Height"))#" after."

#"Unit-suffixed width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Units"))#" after."

#"Oversized percentage: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Oversized", width: 100%))#" after."

#"Zero width: before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Zero", width: 0pt))#" after."
