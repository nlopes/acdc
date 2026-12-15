#set document(
  title: "macro-escapes(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[macro-escapes(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"macro-escapes(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"macro-escapes - outer macro escapes"

#heading(level: 1)[#"Synopsis"] <id-5f73796e6f70736973>

#strong[#"macro-escapes"]

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"S01 \\indexterm2:[Disabled] and \\xref:target[Disabled] and \\footnote:[Disabled] and \\anchor:unused[Disabled]."

#"S02 \\link:https://example.org[Disabled] and \\https://example.org[Disabled] and \\mailto:user@example.org[Disabled]."

#"S03 \\indexterm2:[None] and \\\\xref:target[None] and \\footnote:[None] and \\https://example.org[None]."

#"S04 "#"indexterm2:[Attribute]"#" and "#"xref:target[Attribute]"#"."

#"S05 "#"indexterm2:[Attribute]"#" and "#"xref:target[Attribute]"#"."

#{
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
    (),
    ((5, 13, body => link("https://example.org", body)), ),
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
  show raw.line: line => code-links(line)
  raw(block: true, "S06 indexterm2:[One] \\indexterm2:[Two] xref:target[One] \\xref:target[Two]\nS07 \\Explicit https://example.org[Bare]\nS08 \\footnote:[Incomplete")
}
#raw(block: true, "S09 \\indexterm2:[Disabled] \\xref:target[Disabled] \\https://example.org[Disabled]")

#"S10 \\\\"#metadata(none)<__indexterm-1>#"Late index"#" and \\\\"#context link(query(<id-746172676574>).first().location())[#"Late reference"]#"."

#"S11 \\"#"indexterm2:[Early index]"#" and \\"#"xref:target[Early reference]"#"."

#"S12 "#"\\\\https://example.org[Late URL]"#"."

#"S13 "#"\\\\https://example.org[Early URL]"#"."

#metadata(none) <id-746172676574>
#"Target paragraph."
