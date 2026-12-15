#set document(
  title: "Index Terms in Repeated Table Headers for Print",
)
#set page(paper: "a5", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Index Terms in Repeated Table Headers for Print]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Index Terms in Repeated Table Headers for Print"]
]
#v(1em)

#text(size: 1.25em)[#"A control term before the table "#metadata(none)<__indexterm-1>#"."]

#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#metadata(none)<__indexterm-2>#"Cataloged table"]
]
#table(columns: (1fr, 3fr), align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Key "#metadata(none)<__indexterm-3>#" "#metadata(none)<__indexterm-4>

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#metadata(none)<__indexterm-5>#"Description with "#metadata(none)<__indexterm-6>#"visible "#strong[#"header"]#", "#metadata(none)<__indexterm-7>#"shared term"#", and related material"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"1"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"The first body row contains "#metadata(none)<__indexterm-8>#" and enough text to exercise normal table-cell wrapping."

], table.cell(x: 0, y: 2, stroke: _acdc_border)[#"2"

], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 3, stroke: _acdc_border)[#"3"

], table.cell(x: 1, y: 3, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 4, stroke: _acdc_border)[#"4"

], table.cell(x: 1, y: 4, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 5, stroke: _acdc_border)[#"5"

], table.cell(x: 1, y: 5, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 6, stroke: _acdc_border)[#"6"

], table.cell(x: 1, y: 6, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 7, stroke: _acdc_border)[#"7"

], table.cell(x: 1, y: 7, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 8, stroke: _acdc_border)[#"8"

], table.cell(x: 1, y: 8, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 9, stroke: _acdc_border)[#"9"

], table.cell(x: 1, y: 9, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 10, stroke: _acdc_border)[#"10"

], table.cell(x: 1, y: 10, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 11, stroke: _acdc_border)[#"11"

], table.cell(x: 1, y: 11, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 12, stroke: _acdc_border)[#"12"

], table.cell(x: 1, y: 12, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 13, stroke: _acdc_border)[#"13"

], table.cell(x: 1, y: 13, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 14, stroke: _acdc_border)[#"14"

], table.cell(x: 1, y: 14, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 15, stroke: _acdc_border)[#"15"

], table.cell(x: 1, y: 15, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 16, stroke: _acdc_border)[#"16"

], table.cell(x: 1, y: 16, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 17, stroke: _acdc_border)[#"17"

], table.cell(x: 1, y: 17, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 18, stroke: _acdc_border)[#"18"

], table.cell(x: 1, y: 18, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 19, stroke: _acdc_border)[#"19"

], table.cell(x: 1, y: 19, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.cell(x: 0, y: 20, stroke: _acdc_border)[#"20"

], table.cell(x: 1, y: 20, stroke: _acdc_border)[#"A deliberately long body row that helps the table continue onto another page while keeping the fixture deterministic."

], table.footer(repeat: false, table.cell(x: 0, y: 21, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Footer "#metadata(none)<__indexterm-9>

], table.cell(x: 1, y: 21, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"The non-repeating footer contains a concealed term."

]))

#"An occurrence after the table "#metadata(none)<__indexterm-10>#"."

#heading(level: 1)[#"Index"] <id-5f696e646578>

#let _acdc_index_pages(targets, sequence) = context {
  let occurrences = targets
    .map(target => {
      let location = query(target).last().location()
      let page = counter(page).at(location).first()
      let physical = location.page()
      let arabic = location.page-numbering() == "1" or (
        _acdc_arabic_page_start != none and physical >= _acdc_arabic_page_start
      )
      let sequence-page = if arabic or (
        _acdc_arabic_page_start != none and physical + 1 == _acdc_arabic_page_start
      ) { physical } else { 0 }
      (location, page, sequence-page)
    })
    .sorted(key: occurrence => occurrence.first().page())
    .dedup(key: occurrence => (occurrence.at(1), occurrence.last()))
  let ranges = ()
  for occurrence in occurrences {
    if ranges.len() > 0 and occurrence.last() == ranges.last().last().last() + 1 {
      let previous = ranges.pop()
      ranges.push((previous.first(), occurrence))
    } else {
      ranges.push((occurrence, occurrence))
    }
  }
  let displayed = occurrence => counter(page).display(at: occurrence.first())
  let pages = ranges.map(range => if range.first().last() == range.last().last() {
    displayed(range.first())
  } else {
    displayed(range.first()) + [-] + displayed(range.last())
  })
  if pages.len() > 0 {
    [, ] + pages.join[, ]
  }
}
#columns(2, gutter: 12pt)[
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("after table")#_acdc_index_pages((<__indexterm-10>,), "print")]
#v(0.75em)
#text(weight: "bold")[#"B"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("before table")#_acdc_index_pages((<__indexterm-1>,), "print")]
#par(hanging-indent: 1em)[#text("body term")#_acdc_index_pages((<__indexterm-8>,), "print")]
#v(0.75em)
#text(weight: "bold")[#"F"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("footer term")#_acdc_index_pages((<__indexterm-9>,), "print")]
#v(0.75em)
#text(weight: "bold")[#"R"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Related header")#_acdc_index_pages((<__indexterm-5>,), "print")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[(see also #text("Tables"))]]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("shared term")#_acdc_index_pages((<__indexterm-4>,<__indexterm-7>,), "print")]
#v(0.75em)
#text(weight: "bold")[#"T"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("table title")#_acdc_index_pages((<__indexterm-2>,), "print")]
#metadata(none) <__indextermdef-5461626c657300237465787428225461626c65732229>
#par(hanging-indent: 1em)[#text("Tables")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Headers")]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#text("concealed")#_acdc_index_pages((<__indexterm-3>,), "print")]]
#v(0.75em)
#text(weight: "bold")[#"V"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("visible ")#strong[#text("header")]#_acdc_index_pages((<__indexterm-6>,), "print")]
]
