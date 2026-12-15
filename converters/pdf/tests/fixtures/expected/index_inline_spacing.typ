#set document(
  title: "index-spacing(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[index-spacing(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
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
#text(size: 22pt, weight: "bold")[#"index-spacing(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"index-spacing - index terms preserve surrounding text"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#strong[#"index-spacing"]

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 x"#metadata(none)<__indexterm-1>#"Term"#"y."

#"P02 x"#metadata(none)<__indexterm-2>#"y."

#"P03 ("#metadata(none)<__indexterm-3>#"Named"#")tail."

#"P04 x|"#metadata(none)<__indexterm-4>#"|y."

#"P05 "#metadata(none)<__indexterm-5>#"One"#metadata(none)<__indexterm-6>#"Two"#metadata(none)<__indexterm-7>#metadata(none)<__indexterm-8>#"Three"#"."

#"P06 x "#metadata(none)<__indexterm-9>#"Spaced"#" y."

#"P07 "#strong[#"x"#metadata(none)<__indexterm-10>#"Bold"#"y"]#" and "#emph[#"x"#metadata(none)<__indexterm-11>#"y"]#"."

#"P08 "#metadata(none)<__indexterm-12>#"Punctuation"#", "#metadata(none)<__indexterm-13>#"!"

#"P09 "#link("https://example.org")[#"x"#metadata(none)<__indexterm-14>#"Linked"#"y"]#"."

#"P10 Note"#counter(footnote).update(0)#footnote[#"x"#metadata(none)<__indexterm-15>#"Footnote"#"y."]#"."

#"P11 café"#metadata(none)<__indexterm-16>#"Élan"#"fin."

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"P12 x"#metadata(none)<__indexterm-17>#"Cell"#"y."

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"P13 x"#metadata(none)<__indexterm-18>#"y."

])

#pagebreak(weak: true)

#"P14 "#metadata(none)<__indexterm-19>#"SecondPage"#" at the next page."

#"P15 "#metadata(none)<__indexterm-20>#"EndMarker."

#pagebreak(weak: true)

#heading(level: 1)[#"Catalog"] <id-5f636174616c6f67>

#let _acdc_index_pages(targets, sequence) = context {
  let occurrences = targets
    .map(target => {
      let location = query(target).last().location()
      (location, counter(page).at(location).first())
    })
    .sorted(key: occurrence => occurrence.first().page())
  if sequence == "page" or sequence == "range" {
    occurrences = occurrences.dedup(key: occurrence => occurrence.last())
  }
  let linked = occurrence => link(
    occurrence.first(),
    counter(page).display(at: occurrence.first()),
  )
  let pages = if sequence == "range" {
    let ranges = ()
    for occurrence in occurrences {
      if ranges.len() > 0 and occurrence.last() == ranges.last().last().last() + 1 {
        let previous = ranges.pop()
        ranges.push((previous.first(), occurrence))
      } else {
        ranges.push((occurrence, occurrence))
      }
    }
    ranges.map(range => if range.first().last() == range.last().last() {
      linked(range.first())
    } else {
      linked(range.first()) + [-] + linked(range.last())
    })
  } else {
    occurrences.map(linked)
  }
  if pages.len() > 0 {
    [, ] + pages.join[, ]
  }
}
#columns(2, gutter: 12pt)[
#text(weight: "bold")[#"B"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Bold")#_acdc_index_pages((<__indexterm-10>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Cell")#_acdc_index_pages((<__indexterm-17>,), "term")]
#par(hanging-indent: 1em)[#text("CellHidden")#_acdc_index_pages((<__indexterm-18>,), "term")]
#par(hanging-indent: 1em)[#text("Concealed")#_acdc_index_pages((<__indexterm-4>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"F"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Footnote")#_acdc_index_pages((<__indexterm-15>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"H"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Hidden")#_acdc_index_pages((<__indexterm-2>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"I"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("ItalicHidden")#_acdc_index_pages((<__indexterm-11>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"L"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Linked")#_acdc_index_pages((<__indexterm-14>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"M"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Middle")#_acdc_index_pages((<__indexterm-7>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"N"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Named")#_acdc_index_pages((<__indexterm-3>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"O"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("One")#_acdc_index_pages((<__indexterm-5>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"P"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("PageEnd")#_acdc_index_pages((<__indexterm-20>,), "term")]
#par(hanging-indent: 1em)[#text("Punctuation")#_acdc_index_pages((<__indexterm-12>,), "term")]
#par(hanging-indent: 1em)[#text("PunctuationHidden")#_acdc_index_pages((<__indexterm-13>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("SecondPage")#_acdc_index_pages((<__indexterm-19>,), "term")]
#par(hanging-indent: 1em)[#text("Spaced")#_acdc_index_pages((<__indexterm-9>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"T"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Term")#_acdc_index_pages((<__indexterm-1>,), "term")]
#par(hanging-indent: 1em)[#text("Three")#_acdc_index_pages((<__indexterm-8>,), "term")]
#par(hanging-indent: 1em)[#text("Two")#_acdc_index_pages((<__indexterm-6>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"É"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Élan")#_acdc_index_pages((<__indexterm-16>,), "term")]
]
