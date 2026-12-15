#set document(
  title: "Ordered list starts",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Ordered list starts]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Ordered list starts"]
]
#v(1em)

#heading(level: 1)[#"Arabic"] <id-5f617261626963>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())), start: 5)
  + #"Five"
  + #"Six"
]

#heading(level: 1)[#"Decimal boundary"] <id-5f646563696d616c5f626f756e64617279>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), { let number = numbers.pos().last(); (if number < 10 { "0" } else { "" }) + str(number) + "." }), start: 9)
  + #"Nine"
  + #"Ten"
]

#heading(level: 1)[#"Lower alpha"] <id-5f6c6f7765725f616c706861>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: 3)
  + #"C"
  + #"D"
]

#heading(level: 1)[#"Upper alpha rollover"] <id-5f75707065725f616c7068615f726f6c6c6f766572>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("A.", ..numbers.pos())), start: 26)
  + #"Z"
  + #"AA"
]

#heading(level: 1)[#"Lower Roman"] <id-5f6c6f7765725f726f6d616e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("i.", ..numbers.pos())), start: 4)
  + #"Four"
  + #"Five"
]

#heading(level: 1)[#"Upper Roman"] <id-5f75707065725f726f6d616e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("I.", ..numbers.pos())), start: 9)
  + #"Nine"
  + #"Ten"
]

#heading(level: 1)[#"Lower Greek"] <id-5f6c6f7765725f677265656b>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), { let number = numbers.pos().last(); str.from-unicode(944 + number) + "." }), start: 18)
  + #"Final sigma"
  + #"Sigma"
]

#heading(level: 1)[#"Nested"] <id-5f6e6573746564>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Parent"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: 3)
      + #"Child C"
      + #"Child D"
    ]

  ]
]
