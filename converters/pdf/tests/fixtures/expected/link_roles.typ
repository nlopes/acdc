#set document(
  title: "Link roles and browser attributes",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Link roles and browser attributes]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show link: set text(fill: rgb("#2563eb"))
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Link roles and browser attributes"]
]
#v(1em)

#"Underline URL: "#underline[#link("https://example.com/underline")[#"Underlined"]]

#"Struck link: "#strike[#link("https://example.com/struck")[#"Struck"]]

#"Large link: "#text(size: 1.2em)[#link("https://example.com/large")[#"Large"]]

#"Small mailto: "#text(size: 0.8em)[#link("mailto:person@example.com")[#"Small"]]

#"Combined roles: "#text(size: 1.2em)[#underline[#link("https://example.com/combined")[#"Combined"]]]

#"Unknown role: "#link("https://example.com/custom")[#"Custom"]

#"Button role: "#link("https://example.com/button")[#"Button"]

#"Plain control: "#link("https://example.com/plain")[#"Same"]

#"Window: "#link("https://example.com/window")[#"Same"]

#"Target: "#link("https://example.com/target")[#"Same"]

#"Title: "#link("https://example.com/title")[#"Same"]

#"Nofollow: "#link("https://example.com/nofollow")[#"Same"]

#"Noopener: "#link("https://example.com/noopener")[#"Same"]

#"Relation: "#link("https://example.com/relation")[#"Same"]

#"Window shorthand: "#link("https://example.com/shorthand")[#"Same"]
