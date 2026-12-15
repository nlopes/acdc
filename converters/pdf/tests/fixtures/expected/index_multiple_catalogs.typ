#set document(
  title: "Multiple index catalogs",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Multiple index catalogs]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Multiple index catalogs"]
]
#v(1em)

#heading(level: 1)[#"Before"] <id-5f6265666f7265>

#metadata(none)<__indexterm-1>#"Cat"#". "#metadata(none)<__indexterm-2>#" "#metadata(none)<__indexterm-3>

#heading(level: 1)[#"First Index"] <id-5f66697273745f696e646578>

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
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Animal")#_acdc_index_pages((<__indexterm-3>,), "term")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[(see also #link(<__indextermdef-43617400237465787428224361742229>)[#text("Cat")])]]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#metadata(none) <__indextermdef-43617400237465787428224361742229>
#par(hanging-indent: 1em)[#text("Cat")#_acdc_index_pages((<__indexterm-1>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"F"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Feline") (see #link(<__indextermdef-43617400237465787428224361742229>)[#text("Cat")])]
]
#heading(level: 1)[#"Between"] <id-5f6265747765656e>

#metadata(none)<__indexterm-4>#"Dog"#". "#metadata(none)<__indexterm-5>

#heading(level: 1)[#"Second Index"] <id-5f7365636f6e645f696e646578>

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
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Animal")#_acdc_index_pages((<__indexterm-3>,), "term")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[(see also #link(<__indextermdef-2-43617400237465787428224361742229>)[#text("Cat")])]]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Canine") (see #link(<__indextermdef-2-446f670023746578742822446f672229>)[#text("Dog")])]
#metadata(none) <__indextermdef-2-43617400237465787428224361742229>
#par(hanging-indent: 1em)[#text("Cat")#_acdc_index_pages((<__indexterm-1>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"D"]
#v(0.25em)
#metadata(none) <__indextermdef-2-446f670023746578742822446f672229>
#par(hanging-indent: 1em)[#text("Dog")#_acdc_index_pages((<__indexterm-4>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"F"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Feline") (see #link(<__indextermdef-2-43617400237465787428224361742229>)[#text("Cat")])]
]
