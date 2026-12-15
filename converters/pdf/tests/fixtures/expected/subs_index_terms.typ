#set document(
  title: "Index term rendering",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Index term rendering]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Index term rendering"]
]
#v(1em)

#heading(level: 1)[#"First occurrences"] <id-5f66697273745f6f6363757272656e636573>

#"Visible "#metadata(none)<__indexterm-1>#"Zebra"#" and "#metadata(none)<__indexterm-2>#"apple"#"."

#"Concealed "#metadata(none)<__indexterm-3>#metadata(none)<__indexterm-4>#" and "#metadata(none)<__indexterm-5>#"."

#pagebreak(weak: true)

#heading(level: 1)[#"Repeated occurrences"] <id-5f72657065617465645f6f6363757272656e636573>

#"Repeated "#metadata(none)<__indexterm-6>#"Zebra"#", lower-case "#metadata(none)<__indexterm-7>#"animal"#", upper-case "#metadata(none)<__indexterm-8>#"Animal"#", and "#metadata(none)<__indexterm-9>#"."

#pagebreak(weak: true)

#heading(level: 1)[#"Same-page occurrences"] <id-5f73616d655f706167655f6f6363757272656e636573>

#"Same-page repeats: "#metadata(none)<__indexterm-10>#"Zebra"#" and "#metadata(none)<__indexterm-11>#"Zebra"#"."

#heading(level: 1)[#"Formatted and substituted terms"] <id-5f666f726d61747465645f616e645f73756273746974757465645f7465726d73>

#"Direct formatting: "#metadata(none)<__indexterm-12>#"bold "#strong[#"primary"]#", "#metadata(none)<__indexterm-13>#"italic "#emph[#"primary"]#", and "#metadata(none)<__indexterm-14>#"mono "#raw("primary")#"."

#"Attributes: "#metadata(none)<__indexterm-15>#"plain Ada"#", "#metadata(none)<__indexterm-16>#"literal *attribute bold*"#", and "#metadata(none)<__indexterm-17>#"linked "#link("https://example.com")[#"Ada"]#"."

#"Direct link: "#metadata(none)<__indexterm-18>#"direct "#link("https://example.com")[#"Ada"]#"."

#"Replacements: "#metadata(none)<__indexterm-19>#"copyright "#"©"#" — "#"arrow "#"→"#"."

#"Formatted hierarchy: "#metadata(none)<__indexterm-20>#"."

#"Formatting is identity: "#metadata(none)<__indexterm-21>#"identity"#", "#metadata(none)<__indexterm-22>#strong[#"identity"]#", and "#metadata(none)<__indexterm-23>#emph[#"identity"]#"."

#"Ordered substitutions: "#metadata(none)<__indexterm-24>#"ordered "#strong[#"attribute bold"]#"."

#"Late substitutions: "#metadata(none)<__indexterm-25>#"late Ada and "#strong[#"attribute bold"]#"."

#"Disabled quotes: "#metadata(none)<__indexterm-26>#"literal *markers*"#"."

#heading(level: 1)[#"Generated index"] <id-5f67656e6572617465645f696e646578>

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
#par(hanging-indent: 1em)[#text("42 tools")#_acdc_index_pages((<__indexterm-5>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"A"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Animal")#_acdc_index_pages((<__indexterm-8>,), "term")]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Bird")#_acdc_index_pages((<__indexterm-9>,), "term")]]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#text("Mammal")]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#text("Cat")#_acdc_index_pages((<__indexterm-4>,), "term")]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#text("Zebra")#_acdc_index_pages((<__indexterm-3>,), "term")]]
#par(hanging-indent: 1em)[#text("animal")#_acdc_index_pages((<__indexterm-7>,), "term")]
#par(hanging-indent: 1em)[#strong[#text("Animals")]]
#pad(left: 1 * 1.25em)[#par(hanging-indent: 1em)[#emph[#text("Mammals")]]]
#pad(left: 2 * 1.25em)[#par(hanging-indent: 1em)[#raw("Cats")#_acdc_index_pages((<__indexterm-20>,), "term")]]
#par(hanging-indent: 1em)[#text("apple")#_acdc_index_pages((<__indexterm-2>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"B"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("bold ")#strong[#text("primary")]#_acdc_index_pages((<__indexterm-12>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"C"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("copyright ")#text("©")#text(" — ")#text("arrow ")#text("→")#_acdc_index_pages((<__indexterm-19>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"D"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("direct https://example.com[Ada]")#_acdc_index_pages((<__indexterm-18>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"I"]
#v(0.25em)
#par(hanging-indent: 1em)[#emph[#text("identity")]#_acdc_index_pages((<__indexterm-23>,), "term")]
#par(hanging-indent: 1em)[#strong[#text("identity")]#_acdc_index_pages((<__indexterm-22>,), "term")]
#par(hanging-indent: 1em)[#text("identity")#_acdc_index_pages((<__indexterm-21>,), "term")]
#par(hanging-indent: 1em)[#text("italic ")#emph[#text("primary")]#_acdc_index_pages((<__indexterm-13>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"L"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("late {name} and {styled}")#_acdc_index_pages((<__indexterm-25>,), "term")]
#par(hanging-indent: 1em)[#text("linked https://example.com[Ada]")#_acdc_index_pages((<__indexterm-17>,), "term")]
#par(hanging-indent: 1em)[#text("literal *attribute bold*")#_acdc_index_pages((<__indexterm-16>,), "term")]
#par(hanging-indent: 1em)[#text("literal *markers*")#_acdc_index_pages((<__indexterm-26>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"M"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("mono ")#raw("primary")#_acdc_index_pages((<__indexterm-14>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"O"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("ordered ")#strong[#text("attribute bold")]#_acdc_index_pages((<__indexterm-24>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"P"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("plain Ada")#_acdc_index_pages((<__indexterm-15>,), "term")]
#v(0.75em)
#text(weight: "bold")[#"Z"]
#v(0.25em)
#par(hanging-indent: 1em)[#text("Zebra")#_acdc_index_pages((<__indexterm-1>,<__indexterm-6>,<__indexterm-10>,<__indexterm-11>,), "term")]
]
#heading(level: 1)[#"Later terms are not in the earlier index"] <id-5f6c617465725f7465726d735f6172655f6e6f745f696e5f7468655f6561726c6965725f696e646578>

#"Later "#metadata(none)<__indexterm-27>#"After"#"."
