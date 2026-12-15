#set document(
  title: "Table footer pagination",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Table footer pagination]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show strong: set text(fill: rgb("#000000"), weight: 700)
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
#let _acdc_cell = table.cell.with(stroke: _acdc_border)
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

], _acdc_cell[#"Row 002"

], _acdc_cell[#"2"

], _acdc_cell[#"Row 003"

], _acdc_cell[#"3"

], _acdc_cell[#"Row 004"

], _acdc_cell[#"4"

], _acdc_cell[#"Row 005"

], _acdc_cell[#"5"

], _acdc_cell[#"Row 006"

], _acdc_cell[#"6"

], _acdc_cell[#"Row 007"

], _acdc_cell[#"7"

], _acdc_cell[#"Row 008"

], _acdc_cell[#"8"

], _acdc_cell[#"Row 009"

], _acdc_cell[#"9"

], _acdc_cell[#"Row 010"

], _acdc_cell[#"10"

], _acdc_cell[#"Row 011"

], _acdc_cell[#"11"

], _acdc_cell[#"Row 012"

], _acdc_cell[#"12"

], _acdc_cell[#"Row 013"

], _acdc_cell[#"13"

], _acdc_cell[#"Row 014"

], _acdc_cell[#"14"

], _acdc_cell[#"Row 015"

], _acdc_cell[#"15"

], _acdc_cell[#"Row 016"

], _acdc_cell[#"16"

], _acdc_cell[#"Row 017"

], _acdc_cell[#"17"

], _acdc_cell[#"Row 018"

], _acdc_cell[#"18"

], _acdc_cell[#"Row 019"

], _acdc_cell[#"19"

], _acdc_cell[#"Row 020"

], _acdc_cell[#"20"

], _acdc_cell[#"Row 021"

], _acdc_cell[#"21"

], _acdc_cell[#"Row 022"

], _acdc_cell[#"22"

], _acdc_cell[#"Row 023"

], _acdc_cell[#"23"

], _acdc_cell[#"Row 024"

], _acdc_cell[#"24"

], _acdc_cell[#"Row 025"

], _acdc_cell[#"25"

], _acdc_cell[#"Row 026"

], _acdc_cell[#"26"

], _acdc_cell[#"Row 027"

], _acdc_cell[#"27"

], _acdc_cell[#"Row 028"

], _acdc_cell[#"28"

], _acdc_cell[#"Row 029"

], _acdc_cell[#"29"

], _acdc_cell[#"Row 030"

], _acdc_cell[#"30"

], _acdc_cell[#"Row 031"

], _acdc_cell[#"31"

], _acdc_cell[#"Row 032"

], _acdc_cell[#"32"

], _acdc_cell[#"Row 033"

], _acdc_cell[#"33"

], _acdc_cell[#"Row 034"

], _acdc_cell[#"34"

], _acdc_cell[#"Row 035"

], _acdc_cell[#"35"

], _acdc_cell[#"Row 036"

], _acdc_cell[#"36"

], _acdc_cell[#"Row 037"

], _acdc_cell[#"37"

], _acdc_cell[#"Row 038"

], _acdc_cell[#"38"

], _acdc_cell[#"Row 039"

], _acdc_cell[#"39"

], _acdc_cell[#"Row 040"

], _acdc_cell[#"40"

], _acdc_cell[#"Row 041"

], _acdc_cell[#"41"

], _acdc_cell[#"Row 042"

], _acdc_cell[#"42"

], _acdc_cell[#"Row 043"

], _acdc_cell[#"43"

], _acdc_cell[#"Row 044"

], _acdc_cell[#"44"

], _acdc_cell[#"Row 045"

], _acdc_cell[#"45"

], _acdc_cell[#"Row 046"

], _acdc_cell[#"46"

], _acdc_cell[#"Row 047"

], _acdc_cell[#"47"

], _acdc_cell[#"Row 048"

], _acdc_cell[#"48"

], _acdc_cell[#"Row 049"

], _acdc_cell[#"49"

], _acdc_cell[#"Row 050"

], _acdc_cell[#"50"

], _acdc_cell[#"Row 051"

], _acdc_cell[#"51"

], _acdc_cell[#"Row 052"

], _acdc_cell[#"52"

], _acdc_cell[#"Row 053"

], _acdc_cell[#"53"

], _acdc_cell[#"Row 054"

], _acdc_cell[#"54"

], _acdc_cell[#"Row 055"

], _acdc_cell[#"55"

], _acdc_cell[#"Row 056"

], _acdc_cell[#"56"

], _acdc_cell[#"Row 057"

], _acdc_cell[#"57"

], _acdc_cell[#"Row 058"

], _acdc_cell[#"58"

], _acdc_cell[#"Row 059"

], _acdc_cell[#"59"

], _acdc_cell[#"Row 060"

], _acdc_cell[#"60"

], _acdc_cell[#"Row 061"

], _acdc_cell[#"61"

], _acdc_cell[#"Row 062"

], _acdc_cell[#"62"

], _acdc_cell[#"Row 063"

], _acdc_cell[#"63"

], _acdc_cell[#"Row 064"

], _acdc_cell[#"64"

], _acdc_cell[#"Row 065"

], _acdc_cell[#"65"

], _acdc_cell[#"Row 066"

], _acdc_cell[#"66"

], _acdc_cell[#"Row 067"

], _acdc_cell[#"67"

], _acdc_cell[#"Row 068"

], _acdc_cell[#"68"

], _acdc_cell[#"Row 069"

], _acdc_cell[#"69"

], _acdc_cell[#"Row 070"

], _acdc_cell[#"70"

], _acdc_cell[#"Row 071"

], _acdc_cell[#"71"

], _acdc_cell[#"Row 072"

], _acdc_cell[#"72"

], _acdc_cell[#"Row 073"

], _acdc_cell[#"73"

], _acdc_cell[#"Row 074"

], _acdc_cell[#"74"

], _acdc_cell[#"Row 075"

], _acdc_cell[#"75"

], _acdc_cell[#"Row 076"

], _acdc_cell[#"76"

], _acdc_cell[#"Row 077"

], _acdc_cell[#"77"

], _acdc_cell[#"Row 078"

], _acdc_cell[#"78"

], _acdc_cell[#"Row 079"

], _acdc_cell[#"79"

], _acdc_cell[#"Row 080"

], _acdc_cell[#"80"

], _acdc_cell[#"Row 081"

], _acdc_cell[#"81"

], _acdc_cell[#"Row 082"

], _acdc_cell[#"82"

], _acdc_cell[#"Row 083"

], _acdc_cell[#"83"

], _acdc_cell[#"Row 084"

], _acdc_cell[#"84"

], _acdc_cell[#"Row 085"

], _acdc_cell[#"85"

], _acdc_cell[#"Row 086"

], _acdc_cell[#"86"

], _acdc_cell[#"Row 087"

], _acdc_cell[#"87"

], _acdc_cell[#"Row 088"

], _acdc_cell[#"88"

], _acdc_cell[#"Row 089"

], _acdc_cell[#"89"

], _acdc_cell[#"Row 090"

], _acdc_cell[#"90"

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
