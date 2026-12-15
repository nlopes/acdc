#set document(
  title: "Ordered list nesting",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Ordered list nesting]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Ordered list nesting"]
]
#v(1em)

#heading(level: 1)[#"Automatic styles"] <id-5f6175746f6d617469635f7374796c6573>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Level 1 one"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #block(width: 100%)[#"Level 2 one"

        #[
        #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("i.", ..numbers.pos())))
          + #block(width: 100%)[#"Level 3 one"

            #[
            #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("A.", ..numbers.pos())))
              + #block(width: 100%)[#"Level 4 one"

                #[
                #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("I.", ..numbers.pos())))
                  + #block(width: 100%)[#"Level 5 one"

                    #[
                    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
                      + #block(width: 100%)[#"Level 6 one"

                        #[
                        #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
                          + #"Level 7 one"
                          + #"Level 7 two"
                        ]

                      ]
                      + #"Level 6 two"
                    ]

                  ]
                  + #"Level 5 two"
                ]

              ]
              + #"Level 4 two"
            ]

          ]
          + #"Level 3 two"
        ]

      ]
      + #"Level 2 two"
    ]

  ]
  + #"Level 1 two"
]

#heading(level: 1)[#"Explicit parent"] <id-5f6578706c696369745f706172656e74>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("A.", ..numbers.pos())))
  + #block(width: 100%)[#"Parent one"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #"Child one"
      + #"Child two"
    ]

  ]
  + #"Parent two"
]
