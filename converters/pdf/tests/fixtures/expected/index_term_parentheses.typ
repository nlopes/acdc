#set document(
  title: "Untitled",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Untitled]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en", hyphenate: false)
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show raw: set text(font: ("IBM Plex Mono", "Noto Color Emoji"))
#set raw(theme: none)
#show raw.where(block: false): set text(fill: rgb("#000000"))

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#raw("OUTPUT ← INPUT xor enc_blk(enc_key, 1 @ SIV[126:32] @ binint(SIV[31:0]) + ctr) mod 2")#super[#raw("32")]#raw(", 32,")

#raw("OUTPUT <- INPUT xor enc_blk(enc_key, 1 @ SIV[126:32] @ bin((int(SIV[31:0]) + ctr) mod 2^32^, 32)),")

#raw("if rs2_val;")

#metadata(none)<__indexterm-1>#"visible"

#metadata(none)<__indexterm-2>#"visible"

#metadata(none)<__indexterm-3>

#metadata(none)<__indexterm-4>

#metadata(none)<__indexterm-5>#"visible"

#metadata(none)<__indexterm-6>#"visible"

#metadata(none)<__indexterm-7>

#metadata(none)<__indexterm-8>

#"Text after the index terms."
