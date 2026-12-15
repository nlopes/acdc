#set document(
  title: "Source line options",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Source line options]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Source line options"]
]
#v(1em)

#heading(level: 1)[#"Number forms"] <id-5f6e756d6265725f666f726d73>

#{
  let numbers = (1, 2, )
  let highlighted = (false, false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn positional() {}\nfn second() {}")
}

#{
  let numbers = (10, 11, )
  let highlighted = (false, false, )
  let gutter = 1.2em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn ten() {}\nfn eleven() {}")
}

#{
  let numbers = (1, )
  let highlighted = (false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn invalid_start() {}")
}

#heading(level: 1)[#"Highlight selectors"] <id-5f686967686c696768745f73656c6563746f7273>

#{
  let numbers = none
  let highlighted = (false, true, false, true, )
  let gutter = 0.0em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn one() {}\nfn two() {}\nfn three() {}\nfn four() {}")
}

#{
  let numbers = (20, 21, 22, )
  let highlighted = (true, false, true, )
  let gutter = 1.2em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn twenty() {}\nfn twenty_one() {}\nfn twenty_two() {}")
}

#{
  let numbers = none
  let highlighted = (true, false, true, true, )
  let gutter = 0.0em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn range_one() {}\nfn range_two() {}\nfn range_three() {}\nfn range_four() {}")
}

#{
  let numbers = none
  let highlighted = (false, false, true, true, )
  let gutter = 0.0em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn open_one() {}\nfn open_two() {}\nfn open_three() {}\nfn open_four() {}")
}

#heading(level: 1)[#"Source forms"] <id-5f736f757263655f666f726d73>

#{
  let numbers = (1, 2, )
  let highlighted = (false, true, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, "plain one\nplain two")
}

#{
  let numbers = (1, 2, )
  let highlighted = (false, true, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn paragraph_one() {}\nfn paragraph_two() {}")
}

#{
  let numbers = (1, 2, )
  let highlighted = (false, true, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn callout_one() {} (1)\nfn callout_two() {} (2)")
}

#grid(columns: (auto, 1fr), column-gutter: 0.5em, row-gutter: 0.5em, align: (x, _) => if x == 0 { right + top } else { left + top },
[#"(1)"], [#"First callout."],
[#"(2)"], [#"Second callout."],
)

#heading(level: 1)[#"Document options"] <id-5f646f63756d656e745f6f7074696f6e73>

#{
  let numbers = (1, 2, )
  let highlighted = (false, false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn global_one() {}\nfn global_two() {}")
}

#raw(block: true, lang: "rust", "fn after_unset() {}")

#heading(level: 1)[#"Wrapping"] <id-5f7772617070696e67>

#{
  let numbers = (1, none, )
  let highlighted = (true, true, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn a_very_long_function_name_that_wraps_but_keeps_one_number_and_a_highlighted_con\ntinuation() {}")
}

#{
  let numbers = (1, none, )
  let highlighted = (false, false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn local_nowrap_is_ignored_by_the_pdf_backend_and_this_line_still_wraps_across_mul\ntiple_visual_lines() {}")
}

#{
  let numbers = (1, none, )
  let highlighted = (false, false, )
  let gutter = 0.6em
  show raw.line: line => {
    let index = line.number - 1
    let marked = highlighted.at(index, default: false)
    let code-width = if numbers == none { 100% } else { 100% - gutter - 0.8em }
    let code = box(width: code-width, fill: if marked { rgb("#374151") } else { none }, line.body)
    if numbers == none {
      code
    } else {
      let number = numbers.at(index, default: none)
      box(width: gutter, align(right + top, if number == none { [] } else { text(fill: rgb("#9ca3af"), str(number)) })) + h(0.8em) + code
    }
  }
  raw(block: true, lang: "rust", "fn global_nowrap_is_ignored_by_the_pdf_backend_and_this_line_still_wraps_across_mu\nltiple_visual_lines() {}")
}
