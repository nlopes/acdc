#set document(
  title: "url-opening-boundaries(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[url-opening-boundaries(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"url-opening-boundaries(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"url-opening-boundaries - inspect automatic URL boundaries"

#heading(level: 1)[#"Cases"] <id-5f6361736573>

#"U01 Link:https://example.org/u01"

#"U02 prefixhttps://example.org/u02"

#"U03 label:https://example.org/u03[Site]"

#"U04 ("#link("https://example.org/u04")[#"https://example.org/u04"]#")"

#"U05 \"https://example.org/u05\""

#"U06 "#link("https://example.org/u06")[#"Site"]

#"U07 "#strong[#link("https://example.org/u07")[#"https://example.org/u07"]]

#"U08 "#link("https://example.org/u08")[#"https://example.org/u08"]

#"U09 'https://example.org/u09'"

#"U10 \""#link("https://example.org/u10")[#"Site"]#"\""

#"U11 '"#link("https://example.org/u11")[#"Site"]#"'"

#"U12 ,https://example.org/u12"

#"U13 ;"#link("https://example.org/u13")[#"https://example.org/u13"]

#"U14 =https://example.org/u14"

#"U15 _prefixhttps://example.org/u15"

#"U16 caféhttps://example.org/u16"

#"U17 éhttps://example.org/u17"

#"U18  "#link("https://example.org/u18")[#"https://example.org/u18"]

#"U19 ["#link("https://example.org/u19")[#"https://example.org/u19"]#"]"

#"U20 "#link("https://example.org/u20")[#"https://example.org/u20"]

#"U21 *Prefix*https://example.org/u21"

#"U22 "#strong[#"Link:https://example.org/u22"]

#"U23 "#emph[#link("https://example.org/u23")[#"https://example.org/u23"]]

#"U24 "#"Link:https://example.org/u24"

#"U25 "#"https://example.org/u25"

#"U26 prefix\\https://example.org/u26"

#"U27 \""#"https://example.org/u27[Site]"#"\""

#"U28 \""#"https://example.org/u28"#"\""

#"U29 "#"\\\\https://example.org/u29"

#"U30 prefix\\https://example.org/u30[Site]"

#"U31 Label:https://example.org/u31"

#"U32 prefix "#link("https://example.org/u32")[#"https://example.org/u32"]

#"U33 \"https://example.org/u34\""

#"U34 "#link("https://example.org/u34")[#"Site"]

#"U35 https://example.org/u35[Site]"

#"U36 "#link("https://example.org/u36")[#"Site"]

#"U37 https://example.org/u37 and https://example.org/u37-label[Site]"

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
    ((4, 8, body => link("https://example.org/u39", body)), ),
    (),
    ((5, 9, body => link("https://example.org/u41", body)), ),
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
  raw(block: true, "U38 Link:https://example.org/u38\nU39 Site\nU40 \"https://example.org/u40\"\nU41 \"Site\"")
}
#"U42 ("#link("ftp://example.org/u42")[#"ftp://example.org/u42"]#")"

#"U43 Link:irc://example.org/u43[channel]"

#"U44 Label:"#link("https://example.org/u44")[#"Site"]

#heading(level: 1)[#"End"] <id-5f656e64>
