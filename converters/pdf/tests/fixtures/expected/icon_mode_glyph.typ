#set document(
  title: "Built-in glyph icon mode",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Built-in glyph icon mode]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Built-in glyph icon mode"]
]
#v(1em)

#"Supported glyphs: "#"♥"#" "#"←"#"."

#"Default size: "#"♥"#"."

#"One times: "#"♥"#"."

#"Two times: "#text(size: 2em)[#"♥"]#"."

#"Three times: "#text(size: 3em)[#"♥"]#"."

#"Four times: "#text(size: 4em)[#"♥"]#"."

#"Five times: "#text(size: 5em)[#"♥"]#"."

#"Large: "#text(size: 1.333em)[#"♥"]#"."

#"Fixed width: A"#box(width: 1em)[#align(center)[#"←"]]#"B."

#"Named size: "#text(size: 3em)[#"♥"]#"."

#"Title is HTML-only: "#"♥"#"."

#"Unsupported glyph: "#"["#"Missing"#"]"#"."
