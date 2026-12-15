#set document(
  title: "Passthrough substitutions",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Passthrough substitutions]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Passthrough substitutions"]
]
#v(1em)

#heading(level: 1)[#"Structural forms"] <id-5f7374727563747572616c5f666f726d73>

#"Single: "#"<tag> {name} *bold* (C) -> ... --"

#"Double: "#"<tag> {name} *bold* (C) -> ... --"

#"Triple: "#"#pagebreak() {name} *bold* (C)"

#"Single numeric: "#"&#169;"

#"Double numeric: "#"&#169;"

#"Triple numeric: "#"©"

#"Escaped single plain: +plain+"

#"Escaped double plain: "#"+plain"#"+"

#"Escaped triple plain: "#"++plain"#"++"

#"Escaped single formatting: +"#strong[#"bold"]#"+"

#"Escaped double formatting: "#"+*bold*"#"+"

#"Escaped triple formatting: "#"+"#strong[#"bold"]#"+"

#"Escaped single attribute: +Ada+"

#"Escaped double attribute: "#"+{name}"#"+"

#"Escaped triple attribute: "#"+"#"Ada"#"+"

#"Escaped single markup: +<mark>"#strong[#"bold"]#"</mark>+"

#"Escaped double markup: "#"+<mark>*bold*</mark>"#"+"

#"Escaped triple markup: "#"+"#"<mark>"#strong[#"bold"]#"</mark>"#"+"

#"Escaped single numeric: +"#"©"#"+"

#"Escaped double numeric: "#"+&#169;"#"+"

#"Escaped triple numeric: "#"+"#"©"#"+++"

#"Macros disabled escaped single: \\+"#strong[#"bold"]#"+"

#"Macros disabled escaped double: \\++"#strong[#"bold"]#"++"

#"Macros disabled escaped triple: \\+++"#strong[#"bold"]#"+++"

#"Macro without substitutions: "#"literal #pagebreak() {name} *bold* (C)"

#"Numeric reference without substitutions: "#"©"

#heading(level: 1)[#"Individual substitutions"] <id-5f696e646976696475616c5f737562737469747574696f6e73>

#"Special characters: "#"<tag> & &#169;"

#"Attributes: "#"Ada"#" *bold*"

#"Quotes: "#strong[#"bold"]#" "#emph[#"italic"]#" "#highlight[#"marked"]

#"Replacements: "#"©"#" "#"->"#" "#"…"#" — "

#"Macros: "#link("https://example.com")[#"https://example.com"]

#"Post replacements: "#"first"#linebreak()#"second"

#heading(level: 1)[#"Substitution groups"] <id-5f737562737469747574696f6e5f67726f757073>

#"Normal: "#"<tag> "#"Ada"#" "#strong[#"bold"]#" "#"©"#" "#link("https://example.com")[#"https://example.com"]

#"Normal quotes before attributes: "#"*attribute bold*"

#"Verbatim: "#"<tag> {name} *bold* (C) <1>"

#heading(level: 1)[#"Ordered substitutions"] <id-5f6f7264657265645f737562737469747574696f6e73>

#"Quotes then attributes: "#"*attribute bold*"

#"Attributes then quotes: "#strong[#"attribute bold"]

#"Replacements then attributes: "#"(C)"

#"Attributes then replacements: "#"©"

#"Macros then attributes: "#"https://example.com"

#"Attributes then macros: "#link("https://example.com")[#"https://example.com"]

#"Special chars then attributes markup: "#"<mark>inserted</mark>"

#"Attributes then special chars markup: "#"&lt;mark&gt;inserted&lt;/mark&gt;"

#"Special chars then attributes numeric: "#"&#169;"

#"Attributes then special chars numeric: "#"&amp;#169;"

#"Post then attributes: "#"first "#"+"#" second"

#"Attributes then post: "#"first"#linebreak()#"second"

#heading(level: 1)[#"Escaping"] <id-5f6573636170696e67>

#"No substitutions: "#"\\*literal*"

#"Quotes: "#"*"#"literal*"

#"Replacement escape: "#"\\"#"->"

#"Typst source stays text: "#"literal #pagebreak() ) \\ \" #raw(\"injected\")"
