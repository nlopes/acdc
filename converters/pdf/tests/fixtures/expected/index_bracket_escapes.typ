#set document(
  title: "index-escapes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[index-escapes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"index-escapes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"index-escapes - escaped brackets"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#"Index terms."

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#metadata(none)<__indexterm-1>#"Standalone "#"\\]"#" term"

#metadata(none)<__indexterm-2>#"Repeated "#"\\\\]"#" term"

#metadata(none)<__indexterm-3>#"Opening "#"\\["#" term"

#metadata(none)<__indexterm-4>

#metadata(none)<__indexterm-5>#"Named "#"]"#" visible"

#metadata(none)<__indexterm-6>

#link("https://example.org")[#metadata(none)<__indexterm-7>#"Linked "#"]"#" term"]

#text(fill: rgb("#006000"))[#link("https://example.org")[#metadata(none)<__indexterm-8>#"Quoted "#"]"#" term"]]

#metadata(none)<__indexterm-9>#"Plain ] control"

#metadata(none)<__indexterm-10>#"Named repeated "#"\\]"#" visible"

#metadata(none)<__indexterm-11>#"Named opening "#"\\["#" visible"

#link("https://example.org")[#metadata(none)<__indexterm-12>#"Nested named "#"]"#" visible"]

#metadata(none)<__indexterm-13>

#metadata(none)<__indexterm-14>#"Alias "#"\\]"#" label"

#metadata(none)<__indexterm-15>

#link("https://example.org")[#metadata(none)<__indexterm-16>#"Nested opening "#"\\["#" visible"]

#metadata(none)<__indexterm-17>#"Escaped "#"[[id]]"#" anchor"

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
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Alias ")#text("\\]")#text(" label") (see #text("Target ")#text("\\]")#text(" label"))]
#v(0.75em)
#text(weight: "bold")[#"E"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Escaped \\[[id]] anchor")#_acdc_index_pages((<__indexterm-17>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"H"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Hidden ")#text("\\]")#text(" primary")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Hidden ")#text("\\]")#text(" secondary")#_acdc_index_pages((<__indexterm-4>,), "term")]]
#v(0.75em)
#text(weight: "bold")[#"L"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Linked ")#text("\\]")#text(" term")#_acdc_index_pages((<__indexterm-7>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"N"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Named ")#text("]")#text(" hidden")#_acdc_index_pages((<__indexterm-6>,), "term")]
#par(hanging-indent: 1em)[#text("Named ")#text("]")#text(" visible")#_acdc_index_pages((<__indexterm-5>,), "term")]
#par(hanging-indent: 1em)[#text("Named alias ")#text("]")#text(" label") (see #text("Named target ")#text("]")#text(" label"))]
#par(hanging-indent: 1em)[#text("Named opening ")#text("\\[")#text(" visible")#_acdc_index_pages((<__indexterm-11>,), "term")]
#par(hanging-indent: 1em)[#text("Named repeated ")#text("\\]")#text(" visible")#_acdc_index_pages((<__indexterm-10>,), "term")]
#par(hanging-indent: 1em)[#text("Nested named ")#text("\\]")#text(" visible")#_acdc_index_pages((<__indexterm-12>,), "term")]
#par(hanging-indent: 1em)[#text("Nested opening ")#text("\\[")#text(" visible")#_acdc_index_pages((<__indexterm-16>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"O"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Opening ")#text("\\[")#text(" term")#_acdc_index_pages((<__indexterm-3>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"P"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Plain ] control")#_acdc_index_pages((<__indexterm-9>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"Q"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Quoted ")#text("\\]")#text(" term")#_acdc_index_pages((<__indexterm-8>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"R"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Repeated ")#text("\\\\]")#text(" term")#_acdc_index_pages((<__indexterm-2>,), "term")]
#par(hanging-indent: 1em)[#text("Root ")#text("\\]")#text(" label")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Branch ")#text("\\[")#text(" label")]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#text("Leaf ")#text("\\\\]")#text(" label")#_acdc_index_pages((<__indexterm-13>,), "term")]]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Standalone ")#text("\\]")#text(" term")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
