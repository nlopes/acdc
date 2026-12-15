#set document(
  title: "Table footer pagination",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Table footer pagination]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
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

#let _acdc_table_color = rgb("#dddddd")
#let _acdc_border = 0.5pt + _acdc_table_color
#let _acdc_divider = 1.25pt + _acdc_table_color
#let _acdc_header_border = (rest: _acdc_border, bottom: _acdc_divider)
#let _acdc_after_header = (rest: _acdc_border, top: _acdc_divider)
#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#align(center)[
#text(size: 22pt, weight: "bold")[#"Table footer pagination"]
]
#v(1em)

#context {
let acdc-table-body = [
#table(columns: 2, align: (left + top, left + top), stroke: none, table.header(repeat: true, table.cell(x: 0, y: 0, stroke: _acdc_header_border)[#tableheader[#"Item"

]], table.cell(x: 1, y: 0, stroke: _acdc_header_border)[#tableheader[#"Value"

]]), table.cell(x: 0, y: 1, stroke: _acdc_after_header)[#"Row 001"

], table.cell(x: 1, y: 1, stroke: _acdc_after_header)[#"1"

], table.cell(x: 0, y: 2, stroke: _acdc_border)[#"Row 002"

], table.cell(x: 1, y: 2, stroke: _acdc_border)[#"2"

], table.cell(x: 0, y: 3, stroke: _acdc_border)[#"Row 003"

], table.cell(x: 1, y: 3, stroke: _acdc_border)[#"3"

], table.cell(x: 0, y: 4, stroke: _acdc_border)[#"Row 004"

], table.cell(x: 1, y: 4, stroke: _acdc_border)[#"4"

], table.cell(x: 0, y: 5, stroke: _acdc_border)[#"Row 005"

], table.cell(x: 1, y: 5, stroke: _acdc_border)[#"5"

], table.cell(x: 0, y: 6, stroke: _acdc_border)[#"Row 006"

], table.cell(x: 1, y: 6, stroke: _acdc_border)[#"6"

], table.cell(x: 0, y: 7, stroke: _acdc_border)[#"Row 007"

], table.cell(x: 1, y: 7, stroke: _acdc_border)[#"7"

], table.cell(x: 0, y: 8, stroke: _acdc_border)[#"Row 008"

], table.cell(x: 1, y: 8, stroke: _acdc_border)[#"8"

], table.cell(x: 0, y: 9, stroke: _acdc_border)[#"Row 009"

], table.cell(x: 1, y: 9, stroke: _acdc_border)[#"9"

], table.cell(x: 0, y: 10, stroke: _acdc_border)[#"Row 010"

], table.cell(x: 1, y: 10, stroke: _acdc_border)[#"10"

], table.cell(x: 0, y: 11, stroke: _acdc_border)[#"Row 011"

], table.cell(x: 1, y: 11, stroke: _acdc_border)[#"11"

], table.cell(x: 0, y: 12, stroke: _acdc_border)[#"Row 012"

], table.cell(x: 1, y: 12, stroke: _acdc_border)[#"12"

], table.cell(x: 0, y: 13, stroke: _acdc_border)[#"Row 013"

], table.cell(x: 1, y: 13, stroke: _acdc_border)[#"13"

], table.cell(x: 0, y: 14, stroke: _acdc_border)[#"Row 014"

], table.cell(x: 1, y: 14, stroke: _acdc_border)[#"14"

], table.cell(x: 0, y: 15, stroke: _acdc_border)[#"Row 015"

], table.cell(x: 1, y: 15, stroke: _acdc_border)[#"15"

], table.cell(x: 0, y: 16, stroke: _acdc_border)[#"Row 016"

], table.cell(x: 1, y: 16, stroke: _acdc_border)[#"16"

], table.cell(x: 0, y: 17, stroke: _acdc_border)[#"Row 017"

], table.cell(x: 1, y: 17, stroke: _acdc_border)[#"17"

], table.cell(x: 0, y: 18, stroke: _acdc_border)[#"Row 018"

], table.cell(x: 1, y: 18, stroke: _acdc_border)[#"18"

], table.cell(x: 0, y: 19, stroke: _acdc_border)[#"Row 019"

], table.cell(x: 1, y: 19, stroke: _acdc_border)[#"19"

], table.cell(x: 0, y: 20, stroke: _acdc_border)[#"Row 020"

], table.cell(x: 1, y: 20, stroke: _acdc_border)[#"20"

], table.cell(x: 0, y: 21, stroke: _acdc_border)[#"Row 021"

], table.cell(x: 1, y: 21, stroke: _acdc_border)[#"21"

], table.cell(x: 0, y: 22, stroke: _acdc_border)[#"Row 022"

], table.cell(x: 1, y: 22, stroke: _acdc_border)[#"22"

], table.cell(x: 0, y: 23, stroke: _acdc_border)[#"Row 023"

], table.cell(x: 1, y: 23, stroke: _acdc_border)[#"23"

], table.cell(x: 0, y: 24, stroke: _acdc_border)[#"Row 024"

], table.cell(x: 1, y: 24, stroke: _acdc_border)[#"24"

], table.cell(x: 0, y: 25, stroke: _acdc_border)[#"Row 025"

], table.cell(x: 1, y: 25, stroke: _acdc_border)[#"25"

], table.cell(x: 0, y: 26, stroke: _acdc_border)[#"Row 026"

], table.cell(x: 1, y: 26, stroke: _acdc_border)[#"26"

], table.cell(x: 0, y: 27, stroke: _acdc_border)[#"Row 027"

], table.cell(x: 1, y: 27, stroke: _acdc_border)[#"27"

], table.cell(x: 0, y: 28, stroke: _acdc_border)[#"Row 028"

], table.cell(x: 1, y: 28, stroke: _acdc_border)[#"28"

], table.cell(x: 0, y: 29, stroke: _acdc_border)[#"Row 029"

], table.cell(x: 1, y: 29, stroke: _acdc_border)[#"29"

], table.cell(x: 0, y: 30, stroke: _acdc_border)[#"Row 030"

], table.cell(x: 1, y: 30, stroke: _acdc_border)[#"30"

], table.cell(x: 0, y: 31, stroke: _acdc_border)[#"Row 031"

], table.cell(x: 1, y: 31, stroke: _acdc_border)[#"31"

], table.cell(x: 0, y: 32, stroke: _acdc_border)[#"Row 032"

], table.cell(x: 1, y: 32, stroke: _acdc_border)[#"32"

], table.cell(x: 0, y: 33, stroke: _acdc_border)[#"Row 033"

], table.cell(x: 1, y: 33, stroke: _acdc_border)[#"33"

], table.cell(x: 0, y: 34, stroke: _acdc_border)[#"Row 034"

], table.cell(x: 1, y: 34, stroke: _acdc_border)[#"34"

], table.cell(x: 0, y: 35, stroke: _acdc_border)[#"Row 035"

], table.cell(x: 1, y: 35, stroke: _acdc_border)[#"35"

], table.cell(x: 0, y: 36, stroke: _acdc_border)[#"Row 036"

], table.cell(x: 1, y: 36, stroke: _acdc_border)[#"36"

], table.cell(x: 0, y: 37, stroke: _acdc_border)[#"Row 037"

], table.cell(x: 1, y: 37, stroke: _acdc_border)[#"37"

], table.cell(x: 0, y: 38, stroke: _acdc_border)[#"Row 038"

], table.cell(x: 1, y: 38, stroke: _acdc_border)[#"38"

], table.cell(x: 0, y: 39, stroke: _acdc_border)[#"Row 039"

], table.cell(x: 1, y: 39, stroke: _acdc_border)[#"39"

], table.cell(x: 0, y: 40, stroke: _acdc_border)[#"Row 040"

], table.cell(x: 1, y: 40, stroke: _acdc_border)[#"40"

], table.cell(x: 0, y: 41, stroke: _acdc_border)[#"Row 041"

], table.cell(x: 1, y: 41, stroke: _acdc_border)[#"41"

], table.cell(x: 0, y: 42, stroke: _acdc_border)[#"Row 042"

], table.cell(x: 1, y: 42, stroke: _acdc_border)[#"42"

], table.cell(x: 0, y: 43, stroke: _acdc_border)[#"Row 043"

], table.cell(x: 1, y: 43, stroke: _acdc_border)[#"43"

], table.cell(x: 0, y: 44, stroke: _acdc_border)[#"Row 044"

], table.cell(x: 1, y: 44, stroke: _acdc_border)[#"44"

], table.cell(x: 0, y: 45, stroke: _acdc_border)[#"Row 045"

], table.cell(x: 1, y: 45, stroke: _acdc_border)[#"45"

], table.cell(x: 0, y: 46, stroke: _acdc_border)[#"Row 046"

], table.cell(x: 1, y: 46, stroke: _acdc_border)[#"46"

], table.cell(x: 0, y: 47, stroke: _acdc_border)[#"Row 047"

], table.cell(x: 1, y: 47, stroke: _acdc_border)[#"47"

], table.cell(x: 0, y: 48, stroke: _acdc_border)[#"Row 048"

], table.cell(x: 1, y: 48, stroke: _acdc_border)[#"48"

], table.cell(x: 0, y: 49, stroke: _acdc_border)[#"Row 049"

], table.cell(x: 1, y: 49, stroke: _acdc_border)[#"49"

], table.cell(x: 0, y: 50, stroke: _acdc_border)[#"Row 050"

], table.cell(x: 1, y: 50, stroke: _acdc_border)[#"50"

], table.cell(x: 0, y: 51, stroke: _acdc_border)[#"Row 051"

], table.cell(x: 1, y: 51, stroke: _acdc_border)[#"51"

], table.cell(x: 0, y: 52, stroke: _acdc_border)[#"Row 052"

], table.cell(x: 1, y: 52, stroke: _acdc_border)[#"52"

], table.cell(x: 0, y: 53, stroke: _acdc_border)[#"Row 053"

], table.cell(x: 1, y: 53, stroke: _acdc_border)[#"53"

], table.cell(x: 0, y: 54, stroke: _acdc_border)[#"Row 054"

], table.cell(x: 1, y: 54, stroke: _acdc_border)[#"54"

], table.cell(x: 0, y: 55, stroke: _acdc_border)[#"Row 055"

], table.cell(x: 1, y: 55, stroke: _acdc_border)[#"55"

], table.cell(x: 0, y: 56, stroke: _acdc_border)[#"Row 056"

], table.cell(x: 1, y: 56, stroke: _acdc_border)[#"56"

], table.cell(x: 0, y: 57, stroke: _acdc_border)[#"Row 057"

], table.cell(x: 1, y: 57, stroke: _acdc_border)[#"57"

], table.cell(x: 0, y: 58, stroke: _acdc_border)[#"Row 058"

], table.cell(x: 1, y: 58, stroke: _acdc_border)[#"58"

], table.cell(x: 0, y: 59, stroke: _acdc_border)[#"Row 059"

], table.cell(x: 1, y: 59, stroke: _acdc_border)[#"59"

], table.cell(x: 0, y: 60, stroke: _acdc_border)[#"Row 060"

], table.cell(x: 1, y: 60, stroke: _acdc_border)[#"60"

], table.cell(x: 0, y: 61, stroke: _acdc_border)[#"Row 061"

], table.cell(x: 1, y: 61, stroke: _acdc_border)[#"61"

], table.cell(x: 0, y: 62, stroke: _acdc_border)[#"Row 062"

], table.cell(x: 1, y: 62, stroke: _acdc_border)[#"62"

], table.cell(x: 0, y: 63, stroke: _acdc_border)[#"Row 063"

], table.cell(x: 1, y: 63, stroke: _acdc_border)[#"63"

], table.cell(x: 0, y: 64, stroke: _acdc_border)[#"Row 064"

], table.cell(x: 1, y: 64, stroke: _acdc_border)[#"64"

], table.cell(x: 0, y: 65, stroke: _acdc_border)[#"Row 065"

], table.cell(x: 1, y: 65, stroke: _acdc_border)[#"65"

], table.cell(x: 0, y: 66, stroke: _acdc_border)[#"Row 066"

], table.cell(x: 1, y: 66, stroke: _acdc_border)[#"66"

], table.cell(x: 0, y: 67, stroke: _acdc_border)[#"Row 067"

], table.cell(x: 1, y: 67, stroke: _acdc_border)[#"67"

], table.cell(x: 0, y: 68, stroke: _acdc_border)[#"Row 068"

], table.cell(x: 1, y: 68, stroke: _acdc_border)[#"68"

], table.cell(x: 0, y: 69, stroke: _acdc_border)[#"Row 069"

], table.cell(x: 1, y: 69, stroke: _acdc_border)[#"69"

], table.cell(x: 0, y: 70, stroke: _acdc_border)[#"Row 070"

], table.cell(x: 1, y: 70, stroke: _acdc_border)[#"70"

], table.cell(x: 0, y: 71, stroke: _acdc_border)[#"Row 071"

], table.cell(x: 1, y: 71, stroke: _acdc_border)[#"71"

], table.cell(x: 0, y: 72, stroke: _acdc_border)[#"Row 072"

], table.cell(x: 1, y: 72, stroke: _acdc_border)[#"72"

], table.cell(x: 0, y: 73, stroke: _acdc_border)[#"Row 073"

], table.cell(x: 1, y: 73, stroke: _acdc_border)[#"73"

], table.cell(x: 0, y: 74, stroke: _acdc_border)[#"Row 074"

], table.cell(x: 1, y: 74, stroke: _acdc_border)[#"74"

], table.cell(x: 0, y: 75, stroke: _acdc_border)[#"Row 075"

], table.cell(x: 1, y: 75, stroke: _acdc_border)[#"75"

], table.cell(x: 0, y: 76, stroke: _acdc_border)[#"Row 076"

], table.cell(x: 1, y: 76, stroke: _acdc_border)[#"76"

], table.cell(x: 0, y: 77, stroke: _acdc_border)[#"Row 077"

], table.cell(x: 1, y: 77, stroke: _acdc_border)[#"77"

], table.cell(x: 0, y: 78, stroke: _acdc_border)[#"Row 078"

], table.cell(x: 1, y: 78, stroke: _acdc_border)[#"78"

], table.cell(x: 0, y: 79, stroke: _acdc_border)[#"Row 079"

], table.cell(x: 1, y: 79, stroke: _acdc_border)[#"79"

], table.cell(x: 0, y: 80, stroke: _acdc_border)[#"Row 080"

], table.cell(x: 1, y: 80, stroke: _acdc_border)[#"80"

], table.cell(x: 0, y: 81, stroke: _acdc_border)[#"Row 081"

], table.cell(x: 1, y: 81, stroke: _acdc_border)[#"81"

], table.cell(x: 0, y: 82, stroke: _acdc_border)[#"Row 082"

], table.cell(x: 1, y: 82, stroke: _acdc_border)[#"82"

], table.cell(x: 0, y: 83, stroke: _acdc_border)[#"Row 083"

], table.cell(x: 1, y: 83, stroke: _acdc_border)[#"83"

], table.cell(x: 0, y: 84, stroke: _acdc_border)[#"Row 084"

], table.cell(x: 1, y: 84, stroke: _acdc_border)[#"84"

], table.cell(x: 0, y: 85, stroke: _acdc_border)[#"Row 085"

], table.cell(x: 1, y: 85, stroke: _acdc_border)[#"85"

], table.cell(x: 0, y: 86, stroke: _acdc_border)[#"Row 086"

], table.cell(x: 1, y: 86, stroke: _acdc_border)[#"86"

], table.cell(x: 0, y: 87, stroke: _acdc_border)[#"Row 087"

], table.cell(x: 1, y: 87, stroke: _acdc_border)[#"87"

], table.cell(x: 0, y: 88, stroke: _acdc_border)[#"Row 088"

], table.cell(x: 1, y: 88, stroke: _acdc_border)[#"88"

], table.cell(x: 0, y: 89, stroke: _acdc_border)[#"Row 089"

], table.cell(x: 1, y: 89, stroke: _acdc_border)[#"89"

], table.cell(x: 0, y: 90, stroke: _acdc_border)[#"Row 090"

], table.cell(x: 1, y: 90, stroke: _acdc_border)[#"90"

], table.footer(repeat: false, table.cell(x: 0, y: 91, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"Grand total"

], table.cell(x: 1, y: 91, stroke: _acdc_border, fill: rgb("#f0f0f0"))[#"90"

]))

]
align(right, [
#context block(width: measure(acdc-table-body).width)[
#block(sticky: true, above: 0pt, below: 0pt)[
#blocktitle[#"Table 1. "#"Long right-aligned footer"]
]
]
#acdc-table-body
])
}
