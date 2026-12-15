#set document(
  title: "Highlighted indexes",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Highlighted indexes]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_autofit_code(source, body, language: none, extra-width: 0em) = layout(size => {
  let available = calc.max(0pt, size.width - 20pt)
  let decoration-width = measure(h(extra-width)).width
  let widest = source.split("\n").map(line => {
    let code = if language == none { raw(line) } else { raw(line, lang: language) }
    measure(text(size: 1em, code)).width + decoration-width
  }).fold(0pt, calc.max)
  let scale = if widest > available { available / widest } else { 1.0 }
  text(size: calc.max(0.7499999999999999, scale) * 1em, body)
})

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"Highlighted indexes"]
]
#v(1em)

#{
  let index-anchors = (
    [#metadata(none)<__indexterm-1>],
    [#metadata(none)<__indexterm-2>],
  )
  let numbers = (1, 2, )
  let highlighted = (false, true, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = index-anchors.at(index, default: []) + box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "let x = \"HighlightedTerm\";\nlet y = 2;  (1)")
}

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"Highlighted callout."],
)

#_acdc_autofit_code("AutofitTerm", extra-width: 1.4em)[
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-3>],
  )
  let numbers = (1, )
  let highlighted = (false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = index-anchors.at(index, default: []) + box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, "AutofitTerm")
}

]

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
#par(hanging-indent: 1em)[#text("AutofitTerm")#_acdc_index_pages((<__indexterm-3>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("ConcealedTerm")#_acdc_index_pages((<__indexterm-2>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"H"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("HighlightedTerm")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
