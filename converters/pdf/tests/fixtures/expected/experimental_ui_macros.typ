#set document(
  title: "Experimental UI macros",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Experimental UI macros]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)
#set list(marker: (box(baseline: -0.2em, circle(radius: 0.14em, fill: rgb("#6b7280"))), box(baseline: -0.2em, circle(radius: 0.13em, stroke: 0.6pt + rgb("#6b7280"))), box(baseline: -0.2em, rect(width: 0.24em, height: 0.24em, fill: rgb("#6b7280")))))
#set enum(numbering: (..n) => text(fill: rgb("#9ca3af"))[#numbering("1.", ..n.pos())])

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Experimental UI macros"]
]
#v(1em)

#"Before: kbd:[Ctrl+C], btn:[Save], menu:File[Open > Recent]."

#"Enabled: "#box(baseline: 15%, fill: rgb("#f3f4f6"), stroke: 0.5pt + rgb("#e5e7eb"), radius: 2pt, inset: (x: 2pt, y: 0.5pt))[#"Ctrl"]#" + "#box(baseline: 15%, fill: rgb("#f3f4f6"), stroke: 0.5pt + rgb("#e5e7eb"), radius: 2pt, inset: (x: 2pt, y: 0.5pt))[#"C"]#", "#strong[\[ #"Save" \]]#", "#strong[#"File"#" "#text(size: 1.15em, fill: rgb("#374151"))[›]#" "#"Open"#" "#text(size: 1.15em, fill: rgb("#374151"))[›]#" "#"Recent"]#"."

#"False value: "#box(baseline: 15%, fill: rgb("#f3f4f6"), stroke: 0.5pt + rgb("#e5e7eb"), radius: 2pt, inset: (x: 2pt, y: 0.5pt))[#"Ctrl"]#" + "#box(baseline: 15%, fill: rgb("#f3f4f6"), stroke: 0.5pt + rgb("#e5e7eb"), radius: 2pt, inset: (x: 2pt, y: 0.5pt))[#"C"]#", "#strong[\[ #"Save" \]]#", "#strong[#"File"#" "#text(size: 1.15em, fill: rgb("#374151"))[›]#" "#"Open"#" "#text(size: 1.15em, fill: rgb("#374151"))[›]#" "#"Recent"]#"."

#"After: kbd:[Ctrl+C], btn:[Save], menu:File[Open > Recent]."
