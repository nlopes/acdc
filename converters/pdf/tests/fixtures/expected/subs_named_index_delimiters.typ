#set document(
  title: "named-index-subs(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[named-index-subs(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"named-index-subs(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"named-index-subs - keep index delimiters with enabled substitutions"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#{
  let index-anchors = (
    [#metadata(none)<__indexterm-1>],
    [#metadata(none)<__indexterm-2>],
    [#metadata(none)<__indexterm-3>],
  )
  // Slice highlighted text without discarding its syntax styles.
  let code-slice(body, start, end) = {
    if body.has("text") {
      let size = body.text.len()
      (text(body.text.slice(calc.min(start, size), calc.min(end, size))), size)
    } else if body.has("children") {
      let offset = 0
      let parts = []
      for child in body.children {
        let (part, size) = code-slice(child, calc.max(0, start - offset), calc.max(0, end - offset))
        parts += part
        offset += size
      }
      (parts, offset)
    } else if body.has("child") {
      let (child, size) = code-slice(body.child, start, end)
      (body.func()(child, body.styles), size)
    } else {
      ([], 0)
    }
  }
  let links = (
    ((11, 15, body => link("https://example.org/code", body)), ),
    ((11, 14, body => [#counter(footnote).update(0)#footnote[#"Code note."]<id-666f6f746e6f74653a636f6465>]), ),
    (),
  )
  let code-links(line) = {
    let start = 0
    let body = []
    for (from, to, make-link) in links.at(line.number - 1, default: ()) {
      body += code-slice(line.body, start, from).first()
      body += make-link(code-slice(line.body, from, to).first())
      start = to
    }
    body + code-slice(line.body, start, line.text.len()).first()
  }
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + code-links(line)
  raw(block: true, "S01 Before Link after end.\nS02 Before ￼ after end.\nS03  end.")
}
#{
  let index-anchors = (
    [#metadata(none)<__indexterm-4>],
  )
  // Slice highlighted text without discarding its syntax styles.
  let code-slice(body, start, end) = {
    if body.has("text") {
      let size = body.text.len()
      (text(body.text.slice(calc.min(start, size), calc.min(end, size))), size)
    } else if body.has("children") {
      let offset = 0
      let parts = []
      for child in body.children {
        let (part, size) = code-slice(child, calc.max(0, start - offset), calc.max(0, end - offset))
        parts += part
        offset += size
      }
      (parts, offset)
    } else if body.has("child") {
      let (child, size) = code-slice(body.child, start, end)
      (body.func()(child, body.styles), size)
    } else {
      ([], 0)
    }
  }
  let links = (
    ((11, 15, body => [#strong[#link("https://example.org/format", body)]]), ),
  )
  let code-links(line) = {
    let start = 0
    let body = []
    for (from, to, make-link) in links.at(line.number - 1, default: ()) {
      body += code-slice(line.body, start, from).first()
      body += make-link(code-slice(line.body, from, to).first())
      start = to
    }
    body + code-slice(line.body, start, line.text.len()).first()
  }
  show raw.line: line => index-anchors.at(line.number - 1, default: []) + code-links(line)
  raw(block: true, "S04 Before Bold after end.")
}
#raw(block: true, "S05 indexterm2:[Before https://example.org/disabled[Literal] after] end.")

#"S06 indexterm2:[Before https://example.org/none[Literal] after] end."

#"S07 "#metadata(none)<__indexterm-5>#"Before "#link("https://example.org/reordered")[#strong[#"Bold"]]#" after"#" end."

#"S08 "#metadata(none)<__indexterm-6>#"Before "#link("https://example.org/attribute")[#"Expanded"]#" after"#" end."

#"S09 "#metadata(none)<__indexterm-7>#"Before https://example.org/attribute[Expanded] after"#" end."

#"S10 "#metadata(none)<__indexterm-8>#"Before "#link("https://example.org/pass")[#"Link"]#" after"#" end."

#"S11 "#metadata(none)<__indexterm-9>#"Before "#strong[#"Protected"]#" after"#" end."

#"After "#footnote(<id-666f6f746e6f74653a636f6465>)#"."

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
#par(hanging-indent: 1em)[#text("Before footnote:code[Code note.] after")#_acdc_index_pages((<__indexterm-2>,), "term")]
#par(hanging-indent: 1em)[#text("Before https://example.org/attribute[Expanded] after")#_acdc_index_pages((<__indexterm-6>,), "term")]
#par(hanging-indent: 1em)[#text("Before https://example.org/code[Link] after")#_acdc_index_pages((<__indexterm-1>,), "term")]
#par(hanging-indent: 1em)[#text("Before https://example.org/format[")#strong[#text("Bold")]#text("] after")#_acdc_index_pages((<__indexterm-4>,), "term")]
#par(hanging-indent: 1em)[#text("Before https://example.org/pass[Link")#text("]")#text(" after")#_acdc_index_pages((<__indexterm-8>,), "term")]
#par(hanging-indent: 1em)[#text("Before https://example.org/reordered[*Bold*] after")#_acdc_index_pages((<__indexterm-5>,), "term")]
#par(hanging-indent: 1em)[#text("Before ")#strong[#text("Protected")]#text(" after")#_acdc_index_pages((<__indexterm-9>,), "term")]
#par(hanging-indent: 1em)[#text("Before {label} after")#_acdc_index_pages((<__indexterm-7>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Code")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("link:https://example.org/hidden[Hidden, label]")]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#text("Tail")#_acdc_index_pages((<__indexterm-3>,), "term")]]
]
