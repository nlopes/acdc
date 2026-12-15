#set document(
  title: "Unindented cross-type list nesting",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Unindented cross-type list nesting]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Unindented cross-type list nesting"]
]
#v(1em)

#heading(level: 1)[#"Ordered parent"] <id-5f6f7264657265645f706172656e74>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Ordered parent"

      - #"Unordered child one"
      - #"Unordered child two"

  ]
  + #"Ordered parent two"
]

#heading(level: 1)[#"Unordered parent with immediate child metadata"] <id-5f756e6f7264657265645f706172656e745f776974685f696d6d6564696174655f6368696c645f6d65746164617461>

  - #block(width: 100%)[#"Unordered parent"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #"Ordered child one"
      + #"Ordered child two"
    ]

  ]
  - #"Unordered parent two"

#heading(level: 1)[#"Metadata after a blank line"] <id-5f6d657461646174615f61667465725f615f626c616e6b5f6c696e65>

  - #"Unordered list"

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
  + #"Ordered list"
]

#heading(level: 1)[#"Alternating levels"] <id-5f616c7465726e6174696e675f6c6576656c73>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Level one"

      - #block(width: 100%)[#"Level two"

        #[
        #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
          + #"Level three"
        ]

      ]
      - #"Level two sibling"

  ]
  + #"Level one sibling"
]

#heading(level: 1)[#"Checklist children"] <id-5f636865636b6c6973745f6368696c6472656e>

#[
#set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("1.", ..numbers.pos())))
  + #block(width: 100%)[#"Ordered parent"

      - #checkbox(true) #"Checked child"
      - #checkbox(false) #"Unchecked child"

  ]
  + #"Ordered parent two"
]
