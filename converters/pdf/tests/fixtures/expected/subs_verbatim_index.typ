#set document(
  title: "Verbatim indexes",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Verbatim indexes]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Verbatim indexes"]
]
#v(1em)

#{
  let index-anchors = (
    [#metadata(none)<__indexterm-1>],
    [#metadata(none)<__indexterm-2>#metadata(none)<__indexterm-3>],
    [#metadata(none)<__indexterm-4>],
    [],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "let x = \"ListingTerm\"; (1)\nNamedVisible\n((EscapedVisible)) (EscapedHidden)\n*not bold* and {name} and \\*escaped*")
}
#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"A callout."],
)

#{
  let index-anchors = (
    [#metadata(none)<__indexterm-5>],
    [],
    [#metadata(none)<__indexterm-6>],
    [#metadata(none)<__indexterm-7>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "  LiteralTerm\n\n  BlankLineTerm\n  concealed term")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-8>],
    [#metadata(none)<__indexterm-9>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Labeled AttributeTerm\nFromAttribute")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-10>],
    [],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Late AttributeTerm\n((FromAttribute))")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-11>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Styled StyledTerm.")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-12>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Literal StyledLiteral.")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-13>],
  )
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + line
  raw(block: true, "Indented IndentedTerm.")
}
#raw(block: true, "((DefaultOff))")

#raw(block: true, "((ExplicitOff))")

#raw(block: true, "((StyledDefaultOff)).")

#raw(block: true, "((StyledExplicitOff)).")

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
#text(weight: "bold")[#"B"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("BlankLineTerm")#_acdc_index_pages((<__indexterm-6>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"E"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("EscapedHidden")#_acdc_index_pages((<__indexterm-4>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"F"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("FromAttribute")#_acdc_index_pages((<__indexterm-9>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"H"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Hidden")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Secondary")#_acdc_index_pages((<__indexterm-2>,), "term")]]
#v(0.75em)
#text(weight: "bold")[#"I"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("IndentedTerm")#_acdc_index_pages((<__indexterm-13>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"L"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Labeled AttributeTerm")#_acdc_index_pages((<__indexterm-8>,), "term")]
#par(hanging-indent: 1em)[#text("Late {name}")#_acdc_index_pages((<__indexterm-10>,), "term")]
#par(hanging-indent: 1em)[#text("ListingTerm")#_acdc_index_pages((<__indexterm-1>,), "term")]
#par(hanging-indent: 1em)[#text("LiteralHidden")#_acdc_index_pages((<__indexterm-7>,), "term")]
#par(hanging-indent: 1em)[#text("LiteralTerm")#_acdc_index_pages((<__indexterm-5>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"N"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("NamedVisible")#_acdc_index_pages((<__indexterm-3>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"S"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("StyledLiteral")#_acdc_index_pages((<__indexterm-12>,), "term")]
#par(hanging-indent: 1em)[#text("StyledTerm")#_acdc_index_pages((<__indexterm-11>,), "term")]
]
