#set document(
  title: "Silent Metadata",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Silent Metadata]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show regex("[`´]"): set text(features: ("mark": 0))
#show heading: set text(font: ("IBM Plex Serif", "Noto Color Emoji"), weight: 700, fill: rgb("#000000"))
#show heading.where(level: 1): set text(size: 24pt)
#show heading.where(level: 2): set text(size: 18pt)
#show heading.where(level: 3): set text(size: 14pt)
#show heading.where(level: 4): set text(size: 12pt)
#show heading.where(level: 5): set text(size: 11pt)
#show heading.where(level: 6): set text(size: 10pt)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#show raw: set text(font: ("IBM Plex Mono", "Noto Color Emoji"))
#set raw(theme: "/assets/highlight.tmTheme")
#show raw.where(block: false): set text(fill: rgb("#000000"))
#let tablemonospace(body) = text(font: ("IBM Plex Mono", "Noto Color Emoji"), fill: rgb("#000000"), body)
#show raw.where(block: true): it => block(width: 100%, fill: rgb("#1e1e1e"), radius: 4pt, inset: 10pt, text(fill: rgb("#d4d4d4"), it))
#let captiontext(body) = {
  show strong: set text(fill: rgb("#333333"), weight: 700, style: "normal")
  show emph: it => text(style: "italic", it.body)
  text(size: 0.91em, weight: 400, style: "italic", fill: rgb("#333333"), body)
}
#let blocktitle(body) = {
  block(width: 100%, above: 19.15pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let imagecaption(body) = {
  block(height: 8pt, above: 0pt, below: 0pt)
  block(width: 100%, above: 0pt, below: 19.15pt, align(left, captiontext(body)))
}
#let admonitiontitle(body) = {
  block(width: 100%, above: 0pt, below: 0pt, align(left, captiontext(body)))
  block(height: 8pt, above: 0pt, below: 0pt)
}
#let abstract(body) = block(width: 100%, text(size: 13.75pt, style: "italic", fill: rgb("#4b5563"), body))
#let abstracttitle(body) = block(width: 100%, below: 0.5em, align(center, text(size: 12pt, weight: 700, fill: rgb("#000000"), body)))
#let blockquote(body) = block(width: 100%, inset: (left: 12pt), stroke: (left: 3pt + rgb("#d1d5db")), text(style: "italic", fill: rgb("#4b5563"), body))
#let examplebox(body) = block(width: 100%, fill: rgb("#f3f4f6"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebarbox(body) = block(width: 100%, fill: rgb("#f3f4f6"), stroke: 0.75pt + rgb("#e5e7eb"), radius: 4pt, inset: (x: 12pt, y: 10pt), body)
#let sidebartitle(body) = align(center, text(weight: "bold", body))
#let verse(body) = block(inset: (left: 12pt), text(fill: rgb("#4b5563"), body))
#let attribution(body) = block(inset: (left: 12pt), above: 0.6em, text(size: 0.9em, fill: rgb("#4b5563"))[— #body])
#let callout(kind, body) = pad(left: 0pt, block(width: 100%, inset: (x: 12pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: 12pt, align: (x, _) => if x == 0 { center + horizon } else { left + top }, text(fill: rgb("#111111"), weight: 700, upper(kind)), grid.cell(stroke: (left: 0.75pt + rgb("#e5e7eb")), inset: (left: 12pt), body))))
#let checkbox(checked) = box(height: 0.85em, width: 0.85em, baseline: 0.15em, radius: 2pt, stroke: 0.75pt + rgb("#9ca3af"), fill: if checked { rgb("#374151") } else { white })
#let hr() = block(above: 1.2em, below: 1.2em, line(length: 100%, stroke: 0.75pt + rgb("#e5e7eb")))
#let docimage(path, alt: none, width: none, ratio: none, destination: none) = block(width: 100%, radius: 4pt, clip: true, layout(size => {
  let resolved-width = if ratio != none { ratio * size.width } else if width != none { calc.min(width, size.width) } else { auto }
  let content = image(path, alt: alt, width: resolved-width)
  if destination == none { content } else { link(destination, content) }
}))
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])
#set table(stroke: (_, y) => (bottom: 0.75pt + rgb("#e5e7eb")), inset: (x: 0.6em, y: 0.45em))
#let tableemphasis(body) = {
  show strong: set text(style: "normal")
  text(style: "italic", body)
}
#let tablestrong(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}
#let tableheader(body) = {
  show emph: set text(weight: 400)
  text(weight: 700, body)
}

#let _acdc_table_color = rgb("#dddddd")
#let _acdc_border = 0.5pt + _acdc_table_color
#let _acdc_divider = 1.25pt + _acdc_table_color
#let _acdc_header_border = (rest: _acdc_border, bottom: _acdc_divider)
#let _acdc_after_header = (rest: _acdc_border, top: _acdc_divider)
#let _acdc_image_callout(label, body) = pad(left: 0pt, block(width: 100%, inset: (x: 12pt, y: 4pt), grid(columns: (auto, 1fr), column-gutter: 12pt, align: (x, _) => if x == 0 { center + horizon } else { left + top }, label, grid.cell(stroke: (left: 0.75pt + rgb("#e5e7eb")), inset: (left: 12pt), body))))
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Silent Metadata"]
]
#v(1em)

#page(header: none, footer: none)[
#heading(outlined: false, bookmarked: false)[#"Table of Contents"]
#let _acdc_toc_leader(width) = box(width: width, pdf.artifact({
  // Shape one run of dots and distribute the spare width between them.
  // Leave very short runs and the 1000-copy limit to Typst's repeat.
  let dot = measure([.]).width
  let count = if dot > 0pt { calc.floor(width / dot) } else { 0 }
  if count >= 2 and count <= 1000 {
    let gap = (width - count * dot) / (count - 1)
    text(kerning: false, ligatures: false, tracking: gap, "." * count)
  } else {
    repeat[.]
  }
}))
#let _acdc_toc_entry(width, target, depth, body, simple: true) = link(target, {
  let indent = depth * 1.25em
  let number = counter(page).display(at: target)
  // Reserve two half-em gutters. Keep the grid for rich, tall or wrapping titles.
  let space = if simple {
    let title = measure(body)
    let page = measure(number)
    if title.height == page.height {
      width - title.width - (indent + 1em).to-absolute() - page.width
    }
  }
  if space != none and space > (1em).to-absolute() {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader(space)
      h(0.5em)
      number
    })
  } else {
    pad(left: indent, grid(
      columns: (auto, 1fr, auto),
      column-gutter: 0.5em,
      body, repeat[.], number,
    ))
  }
})
#let _acdc_toc(rows, count) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry for long lists so the following pages
  // start close to their final positions. With the default article theme
  // the 24th row starts a second page.
  if query(here()).len() > 0 {
    rows(region.width)
  } else if count >= 24 {
    block[0] * count
  }
})
#_acdc_toc(width => [
#_acdc_toc_entry(width, <id-5f6275696c745f696e5f7061726167726170685f726f6c6573>, 0, [#"Built-in paragraph roles"])
#_acdc_toc_entry(width, <id-5f6c6973745f6d61726b65725f7374796c6573>, 0, [#"List marker styles"])
#_acdc_toc_entry(width, <id-5f61646d6f6e6974696f6e5f69636f6e5f6f76657272696465>, 0, [#"Admonition icon override"])
#_acdc_toc_entry(width, <id-5f696d6167655f73697a696e675f616e645f66697474696e67>, 0, [#"Image sizing and fitting"])
#_acdc_toc_entry(width, <id-5f736f757263655f686967686c69676874696e675f66616c6c6261636b>, 0, [#"Source highlighting fallback"])
#_acdc_toc_entry(width, <id-5f627265616b61626c655f7461626c65>, 0, [#"Breakable table"])
#_acdc_toc_entry(width, <id-5f706167655f6c61796f75745f6368616e676573>, 0, [#"Page layout changes"])
], 7)
#pagebreak()

]

#heading(level: 1)[#"Built-in paragraph roles"] <id-5f6275696c745f696e5f7061726167726170685f726f6c6573>

#text(size: 1.2em)[#"Big paragraph role."]

#text(size: 0.8em)[#"Small paragraph role."]

#text(size: 0.8em, style: "italic", fill: rgb("#999999"))[#"Subtitle paragraph role."]

#underline[#"Underlined paragraph role."]

#strike[#"Struck paragraph role."]

#"Inline pre-wrap keeps "#"two ​ spaces ​ together"#" and "#raw("two ​ monospace ​ spaces")#"."

#heading(level: 1)[#"List marker styles"] <id-5f6c6973745f6d61726b65725f7374796c6573>

#[
#set list(marker: depth => if depth == 0 { box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))) } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) })
  - #block(width: 100%)[#"Disc marker"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested default circle marker"
    ]

  ]
]

#[
#set list(marker: depth => if depth == 0 { box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))) } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) })
  - #block(width: 100%)[#"Circle marker"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested default circle marker"
    ]

  ]
]

#[
#set list(marker: depth => if depth == 0 { box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280"))) } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) })
  - #block(width: 100%)[#"Square marker"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested default circle marker"
    ]

  ]
]

#[
#set list(marker: depth => if depth == 0 { box(width: 0.28em)[] } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) })
  - #block(width: 100%)[#"Unordered item without a marker"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested item with the default circle marker"
    ]

  ]
]

#[
#set list(marker: depth => if depth == 0 { none } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) })
  - #block(width: 100%)[#"Unordered item without a marker"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested item with the default circle marker"
    ]

  ]
]

#[
#set list(marker: depth => if depth == 0 { none } else { let markers = (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))); markers.at(calc.rem(depth, markers.len())) }, body-indent: 0pt)
  - #block(width: 100%)[#"Unordered item without a marker or marker indentation"

    #[
    #set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))), body-indent: 0.5em)
      - #"Nested item with the default circle marker"
    ]

  ]
]

#[
#set enum(numbering: (..numbers) => none)
  + #block(width: 100%)[#"Ordered item without a marker"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #"Nested item with default lower-alpha numbering"
    ]

  ]
]

#[
#set enum(numbering: (..numbers) => none)
  + #block(width: 100%)[#"Ordered item without a marker or marker indentation"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #"Nested item with default lower-alpha numbering"
    ]

  ]
]

#[
#set enum(numbering: (..numbers) => none, body-indent: 0pt)
  + #block(width: 100%)[#"Ordered item without a marker or marker indentation"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())), body-indent: 0.5em)
      + #"Nested item with default lower-alpha numbering"
    ]

  ]
]

#[
#set enum(numbering: (..numbers) => box(width: 0.5em)[])
  + #block(width: 100%)[#"Ordered item with empty marker spacing"

    #[
    #set enum(numbering: (..numbers) => text(fill: rgb("#9ca3af"), numbering("a.", ..numbers.pos())))
      + #"Nested item with default lower-alpha numbering"
    ]

  ]
]

#heading(level: 1)[#"Admonition icon override"] <id-5f61646d6f6e6974696f6e5f69636f6e5f6f76657272696465>

#_acdc_image_callout(image("/images/de454d7e4e1cfda7.svg", width: 36pt, alt: "note"))[
#"This admonition uses a block-specific image icon."

]

#heading(level: 1)[#"Image sizing and fitting"] <id-5f696d6167655f73697a696e675f616e645f66697474696e67>

#block(width: 100%, radius: 4pt, clip: false)[#context layout(size => { let body = scale(x: 50%, y: 50%, reflow: true, image("/images/de454d7e4e1cfda7.svg", alt: "Intrinsic scale")); let body-width = measure(body).width; if body-width > size.width { let factor = size.width / body-width * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } })]

#block(width: 100%, radius: 4pt, clip: false)[#context layout(size => { let body = scale(x: 1000%, y: 1000%, reflow: true, image("/images/de454d7e4e1cfda7.svg", alt: "Oversized intrinsic scale capped to the available width")); let body-width = measure(body).width; if body-width > size.width { let factor = size.width / body-width * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } })]

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Content width percentage", width: 40%)]

#block(width: 100%, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Physical print width", width: 72pt)]

#context layout(available => move(dx: -here().position().x, block(width: 595.276pt, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Page-aligned viewport image", width: 595.276pt)]
))

#sidebarbox[
#context layout(available => move(dx: -here().position().x, block(width: 595.276pt, radius: 4pt, clip: false)[#image("/images/de454d7e4e1cfda7.svg", alt: "Page-aligned image with nested content width", width: 1 * available.width)]
))

]

#"Inline intrinsic scale "#box(context layout(size => { let body = scale(x: 25%, y: 25%, reflow: true, image("/images/de454d7e4e1cfda7.svg", alt: "Inline scale")); let body-width = measure(body).width; if body-width > size.width { let factor = size.width / body-width * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } }))#" and inline content width "#box(image("/images/de454d7e4e1cfda7.svg", alt: "Inline content width", width: 20%))#"."

#"Inline line fit "#box(context layout(size => { let body = image("/images/de454d7e4e1cfda7.svg", alt: "Line fit"); let body-height = measure(body).height; let line-height = measure(box(height: 1em)).height; let target-height = calc.min(size.height, line-height); if body-height > target-height { let factor = target-height / body-height * 100%; scale(x: factor, y: factor, reflow: true, body) } else { body } }))#" and inline unrestricted fit "#box(image("/images/de454d7e4e1cfda7.svg", alt: "No fit"))#"."

#heading(level: 1)[#"Source highlighting fallback"] <id-5f736f757263655f686967686c69676874696e675f66616c6c6261636b>

#raw(block: true, lang: "php", "<p><?php echo \"mixed mode\"; ?></p>")

#heading(level: 1)[#"Breakable table"] <id-5f627265616b61626c655f7461626c65>

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-627265616b61626c652d7461626c65>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Caption kept with the first row"]
]
#table(columns: (1fr), align: (left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"First row"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"Second row"

])

#heading(level: 1)[#"Page layout changes"] <id-5f706167655f6c61796f75745f6368616e676573>

#pagebreak(weak: true)

#set page(flipped: true)

#"The landscape request changes the following pages to landscape."

#pagebreak(weak: true)

#set page(flipped: false)

#"The portrait request restores portrait for the following pages."
