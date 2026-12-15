#set document(
  title: "single-plus-boundaries(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[single-plus-boundaries(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"single-plus-boundaries(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"single-plus-boundaries - inspect constrained passthrough boundaries"

#heading(level: 1)[#"Cases"] <id-5f6361736573>

#"S01 A+café+B."

#"S02 + café +."

#"S03 "#"{word}"#"."

#"S04 A+café"#"B | + {word} + | +{word}"#"."

#"S05 '"#"{word}"#"'."

#"S06 "#raw("{word}")#"."

#"S07 A`"#"{word}"#"`B."

#"S08 :+café+."

#"S09 ;+café+."

#"S10 }"#"{word}"#"."

#"S11 "#"{word}"#"»."

#"S12 «"#"{word}"#"."

#"S13 é+café+é."

#"S14 "#" {word} "#"."

#"S15 "#"{word} + then +{word}"#"."

#"S16 "#"{word} + then +{word}"#"."

#"S17 "#"{word} + then +{word}"#"."

#"S18 + café+."

#"S19"#linebreak()#"café+."

#"S20 +café+."

#"S21 A\\+café+B."

#"S22 "#"+before +{word}"#" after++."

#"S23 "#"++before +{word}"#" after+++."

#"S24 "#"pass:[before "#"{word}"#" after]"#"."

#"S25 "#"pass:[before '"#"{word}"#"' after]"#"."

#"S26 '+café+' and +café+."

#"S27 A+{word}"#"B | +{word}"#"."

#"S28 "#raw("{word}")#" and "#raw("café")#"."

#"S29 "#raw("{word}")#" and "#raw("café")#"."

#raw(block: true, "S30 '{word}'.")

#raw(block: true, "S31 A+café+B.")

#raw(block: true, "S32 '{word}'.")

#"S33 é+café+."

#"S34 +café+́e."

#"S35 '"#"https://example.org[Site] ((Dormant term)) footnote:[Dormant note.]"#"'."

#"S36 A`"#"footnote:[Dormant code note.]"#"`B."

#"S37 '"#"{word}"#"' from an include."

#"S38 A+café"#"B | + {word} + | +{word}"#" from an include."
