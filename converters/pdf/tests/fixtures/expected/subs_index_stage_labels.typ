#set document(
  title: "Index label substitution stages",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Index label substitution stages]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show raw: set text(font: ("IBM Plex Mono", "Noto Color Emoji"))
#set raw(theme: "/assets/highlight.tmTheme")
#show raw.where(block: false): set text(fill: rgb("#000000"))
#let tablemonospace(body) = text(font: ("IBM Plex Mono", "Noto Color Emoji"), fill: rgb("#000000"), body)
#show raw.where(block: true): it => block(width: 100%, fill: rgb("#1e1e1e"), radius: 4pt, inset: 10pt, text(fill: rgb("#d4d4d4"), it))
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Index label substitution stages"]
]
#v(1em)

#text(size: 1.25em)[#"Late "#metadata(none)<__indexterm-1>#"Copyright "#"©"#" A"#" — "#"B "#"…"#"."]

#"Early "#metadata(none)<__indexterm-2>#"Copyright "#"©"#" A"#" — "#"B "#"…"#"."

#{
  let index-anchors = (
    [#metadata(none)<__indexterm-3>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Code Copyright © A — B ….")
}
#"Escaped "#metadata(none)<__indexterm-4>#"*"#"Literal*"#" and "#metadata(none)<__indexterm-5>#"Start "#"{name}"#" "#strong[#"bold"]#"."

#"Literal "#"((Start Expanded "#strong[#"bold"]#"))"#" and "#"indexterm2:[Named "#strong[#"bold"]#"]"#"."

#"Early literal "#"((Start Expanded "#strong[#"bold"]#"))"#"."

#"Link "#metadata(none)<__indexterm-6>#"Link "#link("https://example.org")[#"Caption"]#" and "#metadata(none)<__indexterm-7>#"Cross "#context link(query(<id-746172676574>).first().location())[#"Target"]#"."

#"Nested "#metadata(none)<__indexterm-8>#"Note "#counter(footnote).update(0)#footnote[#"One"]#" after "#counter(footnote).update(1)#footnote[#"Two"]#"."

#"Body "#counter(footnote).update(2)#footnote[#metadata(none)<__indexterm-9>#"Note {name}"#" and *literal* (C)"]#"."

#"Protected "#metadata(none)<__indexterm-10>#"Start "#"Expanded"#" "#strong[#"bold"]#"."

#"Early body "#counter(footnote).update(3)#footnote[#strong[#"bold"]#" "#metadata(none)<__indexterm-11>#"Early {name}"]#"."

#heading(level: 1)[#"Target"] <id-746172676574>

#"Normal "#metadata(none)<__indexterm-12>#"Ordinary "#strong[#"bold"]#" term"#" and "#metadata(none)<__indexterm-13>#"Normal "#link("https://example.org")[#"Caption"]#"."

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
#text(weight: "bold")[#"@"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("\\*Literal*")#_acdc_index_pages((<__indexterm-4>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Copyright (C) A -- B ...")#_acdc_index_pages((<__indexterm-1>,<__indexterm-3>,), "term")]
#par(hanging-indent: 1em)[#text("Copyright ")#text("©")#text(" A")#text(" — ")#text("B ")#text("…")#_acdc_index_pages((<__indexterm-2>,), "term")]
#par(hanging-indent: 1em)[#text("Cross xref:target[Target]")#_acdc_index_pages((<__indexterm-7>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"E"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Early {name}")#_acdc_index_pages((<__indexterm-11>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"L"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Link https://example.org[Caption]")#_acdc_index_pages((<__indexterm-6>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"N"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Normal https://example.org[Caption]")#_acdc_index_pages((<__indexterm-13>,), "term")]
#par(hanging-indent: 1em)[#text("Note footnote:[One]")#_acdc_index_pages((<__indexterm-8>,), "term")]
#par(hanging-indent: 1em)[#text("Note {name}")#_acdc_index_pages((<__indexterm-9>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"O"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Ordinary ")#strong[#text("bold")]#text(" term")#_acdc_index_pages((<__indexterm-12>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Start \\{name} *bold*")#_acdc_index_pages((<__indexterm-5>,), "term")]
#par(hanging-indent: 1em)[#text("Start ")#text("Expanded")#text(" *bold*")#_acdc_index_pages((<__indexterm-10>,), "term")]
]
