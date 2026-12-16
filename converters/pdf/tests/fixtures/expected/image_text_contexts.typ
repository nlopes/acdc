#set document(
  title: "Image text contexts",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Image text contexts]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Image text contexts"]
]
#v(1em)

#"["#"©"#" "#"→"#" — "#"]"#" | bird.png"

#"©"#" "#"→"#" --"#"."

#"["#"*Literal* footnote:unused[Note] & <tag>"#" — "#"]"#" | bird.png"

#"["#strong[#"Formatted"]#" "#"→"#" — "#"]"#" | bird.png"

#"["#"π ] "#"©"#" "#"→"#" — "#"]"#" | bird.png"

#"["#"Expanded π "#"©"#" "#"→"#" — "#"]"#" | bird.png"

#"["#"π "#"©"#" "#"→"#" — "#"]"#" | bird.png"

#"."

#"["#"bird"#"]"#" | bird.png"

#"["#"]"#" | bird.png"
