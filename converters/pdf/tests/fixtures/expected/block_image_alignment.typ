#set document(
  title: "Block image alignment",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Block image alignment]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Block image alignment"]
]
#v(1em)

#heading(level: 1)[#"Default"] <id-5f64656661756c74>

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Default", width: 90pt)

#heading(level: 1)[#"Named alignment"] <id-5f6e616d65645f616c69676e6d656e74>

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Named left", width: 90pt)

#block(width: 100%, radius: 4pt, clip: true)[#align(center)[#image("/images/de454d7e4e1cfda7.svg", alt: "Named center", width: 90pt)]]

#block(width: 100%, radius: 4pt, clip: true)[#align(right)[#image("/images/de454d7e4e1cfda7.svg", alt: "Named right", width: 90pt)]]

#heading(level: 1)[#"Alignment roles"] <id-5f616c69676e6d656e745f726f6c6573>

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Left role", width: 90pt)

#block(width: 100%, radius: 4pt, clip: true)[#align(center)[#image("/images/de454d7e4e1cfda7.svg", alt: "Center role", width: 90pt)]]

#block(width: 100%, radius: 4pt, clip: true)[#align(right)[#image("/images/de454d7e4e1cfda7.svg", alt: "Right role", width: 90pt)]]

#heading(level: 1)[#"Precedence"] <id-5f707265636564656e6365>

#block(width: 100%, radius: 4pt, clip: true)[#align(center)[#image("/images/de454d7e4e1cfda7.svg", alt: "Named beats role", width: 90pt)]]

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Invalid named alignment", width: 90pt)

#block(width: 100%, radius: 4pt, clip: true)[#align(right)[#image("/images/de454d7e4e1cfda7.svg", alt: "Last role wins", width: 90pt)]]

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Last role wins again", width: 90pt)

#heading(level: 1)[#"No positional alignment"] <id-5f6e6f5f706f736974696f6e616c5f616c69676e6d656e74>

#docimage("/images/de454d7e4e1cfda7.svg", alt: "Fourth positional attribute", width: 90pt)

#heading(level: 1)[#"Inline control"] <id-5f696e6c696e655f636f6e74726f6c>

#"Before "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Inline", width: 30pt))#" after."
