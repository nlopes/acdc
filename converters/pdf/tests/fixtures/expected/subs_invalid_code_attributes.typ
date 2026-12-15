#set document(
  title: "code-attributes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[code-attributes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"code-attributes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"code-attributes - expand attributes beside invalid code delimiters"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"B01 A`café`B."

#"B02 A`café`."

#"B03 `café`B."

#"B04 é`café`日."

#"B05 "#emph[#"`café`"]#"."

#"B06 :`café`; ;`café`; }`café`."

#"B07 `café `."

#"B08 ` café`."

#"B09 "#"`"#"café`."

#"B10 "#"`"#"café`."

#"B11 `café`\"."

#"B12 "#raw("\"café\"")#"."

#"B13 A``B | A` `B | A`{unknown}`B."

#"B14 A`"#"{word}"#"`B | A`"#"{word}"#"`B."

#"B15 A"#raw("café")#"B."

#"B16 "#raw("")#" | "#raw(" ")#" | "#raw("café ")#"."

#"B17 "#raw("café`B then *Bold*")#"."

#"B18 "#raw("café ` then *Bold*")#"."

#"B19 A`café` then "#raw("café")#"."

#"B20 A`"#"{word}"#raw("B | A")#"{word}"#"`B."

#"B21 "#raw("café ` then {word}")#"."

#"B22 "#raw("{word}")#" | "#raw("{word}")#"."

#"B23 "#text(fill: rgb("#bf0000"))[#raw("café`X | [red]")]#"café`."

#"B24 "#strong[#"A`café`B"]#" | "#emph[#"A`café`B"]#"."

#"B25 A`café`B | "#raw("café ` | `café")#"."

#"B26 A`café`B | "#raw("café ` | \\")#"café`."

#"B27 A`{word}`B."

#"B28 A`café`B."

#"B29 A`café more`B."

#"B30 <tag>"#raw("café")#" | «"#raw("café")#"» | ("#raw("café")#")."

#"B31 "#strong[#raw("café")]#" | "#emph[#"`café`"]#" | "#text(fill: rgb("#bf0000"))[#raw("café")]#"."

#"B32 A`{word}`B | `{word} ` | \\`{word}`."

#"B33 A`café`B."

#"B34 A`café`B."

#"B35 A`"#raw("B | A")#" `B."

#"B36 A``B | A` `B."

#"B37 "#link("https://example.org")[#"A`café`B"]#"."

#"B38 "#counter(footnote).update(0)#footnote[#"A`café`B"]#"."

#"B39 "#metadata(none)<id-746172676574>#"See "#context link(query(<id-746172676574>).first().location())[#"A`café`B"]#"."

#blocktitle[#"A`café`B"]
#"Example with a title."

#heading(level: 1)[#"B40 A`café`B"] <id-5f6234305f61636166c3a962>

#raw(block: true, "B41 A`café`B | café | `café `.")

#raw(block: true, "B42 A`café`B | café.")

#table(columns: (1fr), align: (left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"B43 A`café`B."

])

#"B44 A`late`B."
