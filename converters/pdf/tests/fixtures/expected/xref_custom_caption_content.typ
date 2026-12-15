#set document(
  title: "Custom caption references",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Custom caption references]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Custom caption references"]
]
#v(1em)

#"Forward: "#context link(query(<id-637573746f6d>).first().location())[#strong[#"First"]]#" / "#context link(query(<id-637573746f6d>).first().location())[#strong[#"First"]#", “"#"An "#emph[#"example"]#"”"]#" / "#context link(query(<id-637573746f6d>).first().location())[#"An "#emph[#"example"]]#"."

#metadata(none) <id-637573746f6d>
#blocktitle[#strong[#"First"]#". "#"An "#emph[#"example"]]
#examplebox[
#"Body."

]

#"Backward: "#context link(query(<id-637573746f6d>).first().location())[#strong[#"First"]]#" / "#context link(query(<id-637573746f6d>).first().location())[#strong[#"First"]#", “"#"An "#emph[#"example"]#"”"]#"."

#block(sticky: true, above: 0pt, below: 0pt)[
#metadata(none) <id-7461626c65>
]
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#strong[#"Table prefix"]#". "#"A table"]
]
#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Cell"

])

#"Table: "#context link(query(<id-7461626c65>).first().location())[#strong[#"Table prefix"]]#" / "#context link(query(<id-7461626c65>).first().location())[#strong[#"Table prefix"]#", “"#"A table"#"”"]#"."

#metadata(none) <id-6c697374696e67>
#blocktitle[#strong[#"Code prefix"]#". "#"A listing"]
#raw(block: true, "code")

#"Listing: "#context link(query(<id-6c697374696e67>).first().location())[#strong[#"Code prefix"]]#" / "#context link(query(<id-6c697374696e67>).first().location())[#strong[#"Code prefix"]#", “"#"A listing"#"”"]#"."

#metadata(none) <id-70756e6374756174696f6e>
#blocktitle[#strong[#"Keep."]#" "#"Styled period"]
#examplebox[
#"Body."

]

#"Punctuation: "#context link(query(<id-70756e6374756174696f6e>).first().location())[#strong[#"Keep."]#" "]#" / "#context link(query(<id-70756e6374756174696f6e>).first().location())[#strong[#"Keep."]#" "#", “"#"Styled period"#"”"]#"."

#metadata(none) <id-726177>
#blocktitle[#strong[#"Raw"]#" "#"."#" "#"Separate suffix"]
#examplebox[
#"Body."

]

#"Raw suffix: "#context link(query(<id-726177>).first().location())[#strong[#"Raw"]#" "]#" / "#context link(query(<id-726177>).first().location())[#strong[#"Raw"]#" "#", “"#"Separate suffix"#"”"]#"."

#metadata(none) <id-7261772d726f6c65>
#blocktitle[#underline[#"Keep. "]#"Attributed raw suffix"]
#examplebox[
#"Body."

]

#"Raw role: "#context link(query(<id-7261772d726f6c65>).first().location())[#underline[#"Keep. "]]#" / "#context link(query(<id-7261772d726f6c65>).first().location())[#underline[#"Keep. "]#", “"#"Attributed raw suffix"#"”"]#"."

#metadata(none) <id-6c6162656c6c6564>
#blocktitle[#strong[#"Unused"]#". "#"A title"]
#examplebox[
#"Body."

]

#"Label: "#context link(query(<id-6c6162656c6c6564>).first().location())[#"Chosen "#emph[#"label"]]#" / "#context link(query(<id-6c6162656c6c6564>).first().location())[#"Chosen "#emph[#"label"]]#"."

#metadata(none) <id-6e6573746564>
#blocktitle[#strong[#"See"]#" "#context link(query(<id-637573746f6d>).first().location())[#"An "#emph[#"example"]]#". "#"Nested reference"]
#examplebox[
#"Body."

]

#"Nested: "#context link(query(<id-6e6573746564>).first().location())[#strong[#"See"]#" "#"[custom]"]#" / "#context link(query(<id-6e6573746564>).first().location())[#strong[#"See"]#" "#"[custom]"#", “"#"Nested reference"#"”"]#"."

#metadata(none) <id-6c696e6b6564>
#blocktitle[#strong[#"Visit"]#" "#link("https://example.org")[#"site"]#". "#"External link"]
#examplebox[
#"Body."

]

#"Linked: "#context link(query(<id-6c696e6b6564>).first().location())[#strong[#"Visit"]#" "#link("https://example.org")[#"site"]]#" / "#context link(query(<id-6c696e6b6564>).first().location())[#strong[#"Visit"]#" "#link("https://example.org")[#"site"]#", “"#"External link"#"”"]#"."

#metadata(none) <id-72656769737465726564>
#blocktitle[#metadata(none)<id-63617074696f6e2d6d61726b>#strong[#"Mark"]#" "#counter(footnote).update(0)#footnote[#"One note"]<id-666f6f746e6f74653a63617074696f6e2d6e6f7465>#". "#"Registered content"]
#examplebox[
#"Body."

]

#"Registered: "#context link(query(<id-72656769737465726564>).first().location())[#strong[#"Mark"]#" "#super[1]]#" / "#context link(query(<id-72656769737465726564>).first().location())[#strong[#"Mark"]#" "#super[1]#", “"#"Registered content"#"”"]#"."

#"Buffered: "#super[#context link(query(<id-637573746f6d>).first().location())[#strong[#"First"]]]#"."

#{
  // Slice highlighted text without discarding its syntax styles.
  let code-slice(body, start, end) = {
    if body.has("text") {
      let size = body.text.len()
      (text(body.text.slice(calc.min(start, size), calc.min(end, size))), size)
    } else if body.has("children") {
      let offset = 0
      let parts = []
      for child in body.children {
        let (part, size) = code-slice(child, calc.max(0, start - offset), calc.max(0, end - offset))
        parts += part
        offset += size
      }
      (parts, offset)
    } else if body.has("child") {
      let (child, size) = code-slice(body.child, start, end)
      (body.func()(child, body.styles), size)
    } else {
      ([], 0)
    }
  }
  let links = (
    ((0, 5, body => context link(query(<id-637573746f6d>).first().location(), body)), (8, 31, body => context link(query(<id-637573746f6d>).first().location(), body)), ),
    ((0, 6, body => context link(query(<id-70756e6374756174696f6e>).first().location(), body)), (9, 36, body => context link(query(<id-70756e6374756174696f6e>).first().location(), body)), ),
  )
  let code-links(line) = {
    let start = 0
    let body = []
    for (from, to, make-link) in links.at(line.number - 1, default: ()) {
      body += code-slice(line.body, start, from).first()
      body += make-link(code-slice(line.body, from, to).first())
      start = to
    }
    body + code-slice(line.body, start, line.text.len()).first()
  }
  show raw.line: line => code-links(line)
  raw(block: true, "First / First, “An example”\nKeep.  / Keep. , “Styled period”")
}
