#set document(
  title: "prepared-attributes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[prepared-attributes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"prepared-attributes(1)"]
]
#v(1em)

#heading(level: 1)[#"NAME"] <id-5f6e616d65>

#"prepared-attributes - formatted document attributes"

#heading(level: 1)[#"SYNOPSIS"] <id-5f73796e6f70736973>

#strong[#"prepared-attributes"]

#heading(level: 1)[#"DESCRIPTION"] <id-5f6465736372697074696f6e>

#"Frozen: "#strong[#"Early"]#" / "#strong[#"Early"]#" / "#strong[#"Early"]#" "#"©"#" / "#strong[#"Late"]#"."

#"Alias: "#strong[#"Bold"]#" / "#strong[#"Early"]#" / "#counter(footnote).update(0)#footnote[#"Anonymous body."]#" / "#strong[#"Body"]#" / "#counter(footnote).update(1)#footnote[#"Anonymous body."]#" / "#counter(footnote).update(2)#footnote[#"Anonymous body."]#"."

#"Macros: "#link("https://example.org")[#"Site"]#" / "#metadata(none)<__indexterm-1>#"Term"#" / "#counter(footnote).update(3)#footnote[#"Named body."]<id-666f6f746e6f74653a6e>#" / "#footnote(<id-666f6f746e6f74653a6e>)#"."

#"Empty: "#"**"#" / "#strong[]#". Escaped: "#strong[#"{name}"]#"."

#"Order: "#"pass:q,c[*Escaped*]"#" / "#"pass:m,c[https://example.org[Escaped site]]"#". Partial: prefix pass:q[*Literal*]."

#table(columns: (1fr, 1fr), align: (left + top, left + top), stroke: none, table.cell(x: 0, y: 0, stroke: _acdc_border)[#"Cell: "#strong[#"Early"]#" / "#strong[#"Bold"]#" / "#strong[#"Early"]#" / "#counter(footnote).update(4)#footnote[#"Anonymous body."]#"."

], table.cell(x: 1, y: 0, stroke: _acdc_border)[#"Other: Late / "#strong[#"Body"]#"."

])

#"Unset: {bold} / "#strong[#"Bold"]#" / "#strong[#"Early"]#" / "#counter(footnote).update(5)#footnote[#"Anonymous body."]#"."

#heading(level: 1)[#"Index"] <id-5f696e646578>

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
#text(weight: "bold")[#"T"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Term")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
