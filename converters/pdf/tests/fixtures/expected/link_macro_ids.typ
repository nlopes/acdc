#set document(
  title: "Link macro IDs",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Link macro IDs]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"Link macro IDs"]
]
#v(1em)

#"Before: "#context link(query(<id-6c696e6b2d6964>).first().location())[#"[link-id]"]#", "#context link(query(<id-75726c2d6964>).first().location())[#"[url-id]"]#", "#context link(query(<id-6d61696c746f2d6964>).first().location())[#"[mailto-id]"]#", "#context link(query(<id-626172652d6c696e6b2d6964>).first().location())[#"[bare-link-id]"]#", "#context link(query(<id-626172652d6d61696c746f2d6964>).first().location())[#"[bare-mailto-id]"]#", and "#context link(query(<id-6475706c69636174652d6964>).first().location())[#"[duplicate-id]"]#"."

#"Explicit link: "#metadata(none)<id-6c696e6b2d6964>#link("https://example.com")[#"Link text"]

#"Direct URL: "#metadata(none)<id-75726c2d6964>#link("https://example.org")[#"URL text"]

#"Mail link: "#metadata(none)<id-6d61696c746f2d6964>#link("mailto:person@example.com")[#"Mail text"]

#"Mail text without a comma: "#link("mailto:nocomma@example.com")[#"id=not-mailto-id"]

#"Bare link: "#metadata(none)<id-626172652d6c696e6b2d6964>#link("https://example.net")[#"https://example.net"]

#"Bare mail link: "#metadata(none)<id-626172652d6d61696c746f2d6964>#link("mailto:other@example.com")[#"other@example.com"]

#"First duplicate: "#metadata(none)<id-6475706c69636174652d6964>#link("https://example.com/first")[#"First"]

#"Second duplicate: "#link("https://example.com/second")[#"Second"]

#"Positional text: "#link("https://example.com/positional")[#"Text,positional-id"]

#"After: "#context link(query(<id-6c696e6b2d6964>).first().location())[#"[link-id]"]#", "#context link(query(<id-75726c2d6964>).first().location())[#"[url-id]"]#", "#context link(query(<id-6d61696c746f2d6964>).first().location())[#"[mailto-id]"]#", "#context link(query(<id-626172652d6c696e6b2d6964>).first().location())[#"[bare-link-id]"]#", "#context link(query(<id-626172652d6d61696c746f2d6964>).first().location())[#"[bare-mailto-id]"]#", and "#context link(query(<id-6475706c69636174652d6964>).first().location())[#"[duplicate-id]"]#"."
