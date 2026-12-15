#set document(
  title: "nested-links(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[nested-links(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#align(center)[
#text(size: 22pt, weight: "bold")[#"nested-links(1)"]
]
#v(1em)

#heading(outlined: false, bookmarked: false)[#"Table of Contents"]
#let _acdc_toc_leader(width) = box(width: width, pdf.artifact({
  // Shape one run of dots and distribute the spare width between them.
  // Leave very short runs and the 1000-copy limit to Typst's repeat.
  let dot = measure([.]).width
  let count = if dot > 0pt { calc.floor(width / dot) } else { 0 }
  if count >= 2 and count <= 1000 {
    let gap = (width - count * dot) / (count - 1)
    text(kerning: false, ligatures: false, tracking: gap, "." * count)
  } else {
    repeat[.]
  }
}))
#let _acdc_toc_entry(width, target, depth, body, simple: true) = link(target, {
  let indent = depth * 1.25em
  let number = counter(page).display(at: target)
  // Reserve two half-em gutters. Keep the grid for rich, tall or wrapping titles.
  let space = if simple {
    let title = measure(body)
    let page = measure(number)
    if title.height == page.height {
      width - title.width - (indent + 1em).to-absolute() - page.width
    }
  }
  if space != none and space > (1em).to-absolute() {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader(space)
      h(0.5em)
      number
    })
  } else {
    pad(left: indent, grid(
      columns: (auto, 1fr, auto),
      column-gutter: 0.5em,
      body, repeat[.], number,
    ))
  }
})
#let _acdc_toc(rows, count) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry for long lists so the following pages
  // start close to their final positions. With the default article theme
  // the 24th row starts a second page.
  if query(here()).len() > 0 {
    rows(region.width)
  } else if count >= 24 {
    block[0] * count
  }
})
#_acdc_toc(width => [
#_acdc_toc_entry(width, <id-5f6e616d65>, 0, [#"Name"])
#_acdc_toc_entry(width, <id-5f73796e6f70736973>, 0, [#"Synopsis"])
#_acdc_toc_entry(width, <id-5f6465736372697074696f6e>, 0, [#"Description"])
#_acdc_toc_entry(width, <id-746172676574>, 1, [#"Target "#link("mailto:title@example.org")[#"Title link"]], simple: false)
#_acdc_toc_entry(width, <id-5f696e646578>, 0, [#"Index"])
], 5)
#pagebreak()

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"nested-links - links inside labels"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#"Nested link examples."

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#link("https://outer.example")[#"Before "#link("mailto:test@example.org")[#"Inner"]#" after"]#"."

#text(fill: rgb("#006000"))[#link("https://quoted.example")[#"Outer "#link("mailto:test@example.org")[#"\\\"Quoted\\\""]#" tail"]]

#link("https://outer.example")[#"Before "#strong[#"bold "#link("mailto:bold@example.org")[#emph[#"inner"]]#" end"]#" after"]#"."

#link("https://outer.example")[#"Before "#link("https://middle.example")[#"Middle "#link("mailto:deep@example.org")[#"Deep"]#" tail"]#" after"]#"."

#link("mailto:outer@example.org")[#"Before "#link("https://inner.example")[#"Inner"]#" after"]#"."

#link("https://outer.example")[#"Before https://bare.example after"]#"."

#link("https://outer.example")[#"Before "#link("mailto:empty@example.org")[#"empty@example.org"]#" after"]#"."

#metadata(none)<id-6f757465722d6964>#text(fill: rgb("#006000"))[#link("https://outer.example")[#link("mailto:first@example.org")[#"First"]#" after"]]

#metadata(none)<id-6f6e6c792d6964>#link("https://outer.example")[#link("mailto:only@example.org")[#"Only"]]

#link("https://outer.example")[#strong[#link("mailto:styled@example.org")[#"Styled only"]]]

#underline[#link("https://outer.example")[#link("mailto:role@example.org")[#"Role only"]]]

#link("https://outer.example")[#"Before "#link("mailto:test@example.org")[#"Inner"]#",after"]#"."

#link("https://outer.example")[#"Before "#link("mailto:test@example.org")[#"Inner"]#strong[#link("https://adjacent.example")[#"Adjacent"]]#" after"]#"."

#link("https://outer.example")[#"Before "#context link(query(<id-746172676574>).first().location())[#"Explicit"]#" and "#context link(query(<id-746172676574>).first().location())[#"Target "#link("mailto:title@example.org")[#"Title link"]]#" after"]#"."

#context link(query(<id-746172676574>).first().location())[#"Before "#link("mailto:ref@example.org")[#"Inner"]#" after"]

#link("https://outer.example")[#"Before "#counter(footnote).update(0)#footnote[#"Footnote with "#link("https://note.example")[#"Note"]#"."]<id-666f6f746e6f74653a6e6573746564>#" "#metadata(none)<id-6c6162656c2d616e63686f72>#link("mailto:test@example.org")[#"Inner"]#" after"]#"."

#link("https://outer.example")[#"Début "#link("https://unicode.example")[#"Été & soleil"]#" fin"]#"."

#heading(level: 2)[#"Target "#link("mailto:title@example.org")[#"Title link"]] <id-746172676574>

#"See "#context link(query(<id-746172676574>).first().location())[#"Target "#link("mailto:title@example.org")[#"Title link"]]#", "#context link(query(<id-6f757465722d6964>).first().location())[#"Outer"]#", "#context link(query(<id-6f6e6c792d6964>).first().location())[#"Only"]#", and "#context link(query(<id-6c6162656c2d616e63686f72>).first().location())[#"Anchor"]#"."

#link("https://outer.example")[#"Before "#box(link("https://image.example")[#image("/images/de454d7e4e1cfda7.svg", alt: "Picture")])#" after"]#"."

#link("https://outer.example")[#"Before "#strong[#"bold "#metadata(none)<__indexterm-1>#"Index "#link("mailto:index@example.org")[#"Inner"]]#" "#metadata(none)<__indexterm-2>#" after"]#"."

#"Ordinary "#link("https://control.example")[#"Control"]#" and "#link("mailto:control@example.org")[#"Mail"]#"."

#raw(block: true, "link:https://literal.example[Outer mailto:literal@example.org[Inner] tail]")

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
#text(weight: "bold")[#"H"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Hidden")#_acdc_index_pages((<__indexterm-2>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"I"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Index mailto:index@example.org[Inner]")#_acdc_index_pages((<__indexterm-1>,), "term")]
]
