#set document(
  title: "Ordered list styles",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Ordered list styles]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Ordered list styles"]
]
#v(1em)

#heading(level: 1)[#"Default"] <id-5f64656661756c74>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Arabic"] <id-5f617261626963>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Decimal"] <id-5f646563696d616c>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), { let number = numbers.pos().last(); (if number < 10 { "0" } else { "" }) + str(number) + "." }))
  + #"One"
  + #"Two"
  + #"Three"
  + #"Four"
  + #"Five"
  + #"Six"
  + #"Seven"
  + #"Eight"
  + #"Nine"
  + #"Ten"
]

#heading(level: 1)[#"Lower alpha"] <id-5f6c6f7765725f616c706861>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Upper alpha"] <id-5f75707065725f616c706861>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("A.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Lower roman"] <id-5f6c6f7765725f726f6d616e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("i.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Upper roman"] <id-5f75707065725f726f6d616e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("I.", ..numbers.pos())))
  + #"One"
  + #"Two"
]

#heading(level: 1)[#"Lower Greek"] <id-5f6c6f7765725f677265656b>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), { let number = numbers.pos().last(); str.from-unicode(944 + number) + "." }))
  + #"One"
  + #"Two"
  + #"Three"
  + #"Four"
  + #"Five"
  + #"Six"
  + #"Seven"
  + #"Eight"
  + #"Nine"
  + #"Ten"
  + #"Eleven"
  + #"Twelve"
  + #"Thirteen"
  + #"Fourteen"
  + #"Fifteen"
  + #"Sixteen"
  + #"Seventeen"
  + #"Eighteen"
  + #"Nineteen"
  + #"Twenty"
  + #"Twenty-one"
  + #"Twenty-two"
  + #"Twenty-three"
  + #"Twenty-four"
  + #"Twenty-five"
  + #"Twenty-six"
]

#heading(level: 1)[#"Unknown"] <id-5f756e6b6e6f776e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"One"
  + #"Two"
]
