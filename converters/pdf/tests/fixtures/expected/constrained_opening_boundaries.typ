#set document(
  title: "opening-bounds(1)",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[opening-bounds(1)]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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
#text(size: 22pt, weight: "bold")[#"opening-bounds(1)"]
]
#v(1em)

#heading(level: 1)[#"Name"] <id-5f6e616d65>

#"opening-bounds - constrained opening punctuation"

#heading(level: 1)[#"Description"] <id-5f6465736372697074696f6e>

#"P01 ="#strong[#"Bold"]#" ="#emph[#"Italic"]#" ="#raw("Code")#" ="#highlight[#"Mark"]#"."

#"P02 %"#strong[#"Bold"]#" %"#emph[#"Italic"]#" %"#raw("Code")#" %"#highlight[#"Mark"]#"."

#"P03 $"#strong[#"Bold"]#" $"#emph[#"Italic"]#" $"#raw("Code")#" $"#highlight[#"Mark"]#"."

#"P04 @"#strong[#"Bold"]#" @"#emph[#"Italic"]#" @"#raw("Code")#" @"#highlight[#"Mark"]#"."

#"P05 <"#strong[#"Bold"]#" <"#emph[#"Italic"]#" <"#raw("Code")#" <"#highlight[#"Mark"]#"."

#"P06 >"#strong[#"Bold"]#" >"#emph[#"Italic"]#" >"#raw("Code")#" >"#highlight[#"Mark"]#"."

#"P07 &"#strong[#"Bold"]#" &"#emph[#"Italic"]#" &"#raw("Code")#" &#Mark#."

#"P08 :*Bold* :_Italic_ :`Code` :#Mark#."

#"P09 ;*Bold* ;_Italic_ ;`Code` ;#Mark#."

#"P10 }*Bold* }_Italic_ }`Code` }#Mark#."

#"P11 A*Bold* A_Italic_ A`Code` A#Mark#."

#"P12 1*Bold* 1_Italic_ 1`Code` 1#Mark#."

#"P13 _*Bold*."

#"P14 café*Bold* café_Italic_ café`Code` café#Mark#."

#"P15 日*Bold* 日_Italic_ 日`Code` 日#Mark#."

#"P16 «"#strong[#"Bold"]#"» «"#emph[#"Italic"]#"» «"#raw("Code")#"» «"#highlight[#"Mark"]#"»."

#"P17 ="#"*"#"Bold* ="#"_"#"Italic_ ="#"`"#"Code` ="#"#"#"Mark#."

#"P18 "#"&"#"*Bold* "#"*"#"_Italic_ "#"*"#"`Code` "#">"#"#Mark#."

#"P19 :"#strong[#"Bold"]#" ;"#emph[#"Italic"]#" }"#raw("Code")#" _"#highlight[#"Mark"]#"."

#"P20 ["#strong[#"Bold"]#"] ("#strong[#"Bold"]#") {"#strong[#"Bold"]#"} /"#strong[#"Bold"]#"/ |"#strong[#"Bold"]#"|."

#"P21 <del>"#strong[#"Bold"]#"</del> <del>"#emph[#"Italic"]#"</del> <del>"#raw("Code")#"</del> <del>"#highlight[#"Mark"]#"</del>."

#"P22 "#"⇒"#strong[#"Bold"]#"."

#"P23 ="#strong[#"Bold"]#" ="#metadata(none)<id-636f6465>#raw("Code")#"."

#"P24 =* leading* =_ trailing _ =` trailing ` =# leading#."

#"P25 "#"$*literal*"#" "#"@_literal_"#" "#"<`literal`"#"."

#"P26 =*Bold*word."

#"P27 _`Code`."

#"P28 _#Mark#."

#"P29 ="#raw("Code")#strong[#"End"]#"."

#"P30 =_Italic_1."

#"P31 =`Code`_."

#"P32 =#Mark#日."
