#set document(
  title: "Ordered list sequence scope",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Ordered list sequence scope]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Ordered list sequence scope"]
]
#v(1em)

#heading(level: 1)[#"Start stays with its list"] <id-5f73746172745f73746179735f776974685f6974735f6c697374>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("i.", ..numbers.pos())), start: 5)
  + #"Five"
  + #block(width: 100%)[#"Six"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: auto, reversed: false)
      + #"Child A"
      + #"Child B"
      + #"Child C"
    ]

  ]
  + #"Seven"
]

#heading(level: 1)[#"Reversed stays with its list"] <id-5f72657665727365645f73746179735f776974685f6974735f6c697374>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())), reversed: true)
  + #block(width: 100%)[#"Two"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: auto, reversed: false)
      + #"Child A"
      + #"Child B"
    ]

  ]
  + #"One"
]

#heading(level: 1)[#"Nested lists keep their own sequence"] <id-5f6e65737465645f6c697374735f6b6565705f74686569725f6f776e5f73657175656e6365>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())), start: 3)
  + #block(width: 100%)[#"Three"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: auto, reversed: true)
      + #"Child B"
      + #"Child A"
    ]

  ]
  + #"Four"
]

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())), reversed: true)
  + #block(width: 100%)[#"Two"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), start: 4, reversed: false)
      + #"Child D"
      + #"Child E"
    ]

  ]
  + #"One"
]

#heading(level: 1)[#"Deeper lists reset too"] <id-5f6465657065725f6c697374735f72657365745f746f6f>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())), start: 7)
  + #block(width: 100%)[#"Seven"

      - #block(width: 100%)[#"Bullet"

        #[
        #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("i.", ..numbers.pos())), start: auto, reversed: false)
          + #"Grandchild i"
          + #"Grandchild ii"
        ]

      ]

  ]
  + #"Eight"
]

#heading(level: 1)[#"Later lists start fresh"] <id-5f6c617465725f6c697374735f73746172745f6672657368>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"One"
  + #"Two"
]
