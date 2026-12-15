#set document(
  title: "Untitled",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Untitled]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#metadata(none)<__indexterm-1>#"function(argument)"

#"Before "#metadata(none)<__indexterm-2>#"function(argument)"#" after."

#metadata(none)<__indexterm-3>

#"Before "#metadata(none)<__indexterm-4>#" after."

#metadata(none)<__indexterm-5>

#"Before "#metadata(none)<__indexterm-6>#" after."

#metadata(none)<__indexterm-7>

#"Before "#metadata(none)<__indexterm-8>#" after."

#"("#metadata(none)<__indexterm-9>#"term"#")"

#"Before ("#metadata(none)<__indexterm-10>#"term"#") after."

#"("#metadata(none)<__indexterm-11>#"term"#")"

#"Before ("#metadata(none)<__indexterm-12>#"term"#") after."

#metadata(none)<__indexterm-13>#"term"

#metadata(none)<__indexterm-14>

#metadata(none)<__indexterm-15>#"term >> literal"

#metadata(none)<__indexterm-16>

#metadata(none)<__indexterm-17>#"function(argument)"#" and "#metadata(none)<__indexterm-18>#"function(argument)"#")"

#metadata(none)<__indexterm-19>

#metadata(none)<__indexterm-20>

#metadata(none)<__indexterm-21>

#metadata(none)<__indexterm-22>

#metadata(none)<__indexterm-23>

#"Unclosed ((term and indexterm:[target stay literal."

#"Empty (()) and indexterm:[] stay literal."

#metadata(none)<__indexterm-24>#"array[x"#"]"

#"Before "#metadata(none)<__indexterm-25>#"array[x"#"]"#" after."

#metadata(none)<__indexterm-26>#"\"quoted"#" tail\"))"

#"Before "#metadata(none)<__indexterm-27>#"\"quoted"#" tail\")) after."

#metadata(none)<__indexterm-28>#" tail\")))"

#"Before "#metadata(none)<__indexterm-29>#" tail\"))) after."

#metadata(none)<__indexterm-30>#" tail\"]"

#"Before "#metadata(none)<__indexterm-31>#" tail\"] after."

#metadata(none)<__indexterm-32>#"term >>"#" and "#metadata(none)<__indexterm-33>

#"Text after the index terms."
