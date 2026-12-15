#set document(
  title: "Checklist contexts",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Checklist contexts]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let checkbox(checked) = box(height: 0.85em, width: 0.85em, baseline: 0.15em, radius: 2pt, stroke: 0.75pt + rgb("#9ca3af"), fill: if checked { rgb("#374151") } else { white })
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Checklist contexts"]
]
#v(1em)

#heading(level: 1)[#"Nested checklist states"] <id-5f6e65737465645f636865636b6c6973745f737461746573>

  - #block(width: 100%)[#checkbox(false) #"Unchecked parent"

      - #checkbox(true) #"Lowercase checked child"
      - #checkbox(true) #"Uppercase checked child"
      - #checkbox(true) #"Star checked child"

  ]
  - #checkbox(true) #"Checked sibling"

#heading(level: 1)[#"Checklist nested under an ordered item"] <id-5f636865636b6c6973745f6e65737465645f756e6465725f616e5f6f7264657265645f6974656d>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Ordered parent"

      - #block(width: 100%)[#checkbox(false) #"Unchecked child"

          - #checkbox(true) #"Checked grandchild"

      ]
      - #checkbox(true) #"Checked sibling"

  ]
  + #"Ordered sibling"
]

#heading(level: 1)[#"Ordered list nested under a checklist item"] <id-5f6f7264657265645f6c6973745f6e65737465645f756e6465725f615f636865636b6c6973745f6974656d>

  - #block(width: 100%)[#checkbox(true) #"Checklist parent"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
      + #block(width: 100%)[#"Ordered child"

        #[
        #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
          + #"[x] Literal lowercase marker"
          + #"[X] Literal uppercase marker"
          + #"[*] Literal star marker"
          + #"[ ] Literal unchecked marker"
        ]

      ]
    ]

  ]
  - #checkbox(false) #"Checklist sibling"

#heading(level: 1)[#"Ordinary bullet nested under a checklist item"] <id-5f6f7264696e6172795f62756c6c65745f6e65737465645f756e6465725f615f636865636b6c6973745f6974656d>

  - #block(width: 100%)[#checkbox(true) #"Checklist parent"

      - #block(width: 100%)[#"Ordinary bullet"

          - #checkbox(false) #"Nested checklist"

      ]

  ]

#heading(level: 1)[#"Checklist-like markers in an ordered list"] <id-5f636865636b6c6973745f6c696b655f6d61726b6572735f696e5f616e5f6f7264657265645f6c697374>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #"[ ] Literal unchecked marker"
  + #"[x] Literal lowercase marker"
  + #"[X] Literal uppercase marker"
  + #"[*] Literal star marker"
]
