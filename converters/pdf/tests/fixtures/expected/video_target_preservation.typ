#set document(
  title: "Untitled",
)
#set page(paper: "a4", margin: (x: 2.5cm, y: 2.5cm), fill: rgb("#ffffff"), header: context if counter(page).get().first() > 1 { align(left + horizon)[#text(fill: rgb("#374151"), weight: 500, size: 11pt)[Untitled]] }, footer: text(fill: rgb("#9ca3af"), size: 9pt)[#align(center)[#context counter(page).display()]])
#set text(font: ("IBM Plex Serif", "Noto Color Emoji"), size: 11pt, weight: 400, fill: rgb("#111111"), tracking: 0em, lang: "en")
#set par(leading: 0.65em, spacing: 19.15pt, justify: false)
#set block(spacing: 19.15pt)
#set smartquote(enabled: false)
#show link: set text(fill: rgb("#2563eb"))

#let _acdc_arabic_page_start = none
#set page(numbering: "i")
#set page(numbering: "1")
#counter(page).update(1)
#show: body => block(width: 100%, body + parbreak())
#"► "#link("one.mp4,two.mp4")[#"one.mp4,two.mp4"]#" "#emph[#"(video)"]


#"► "#link("https://www.youtube.com/watch?v=one&playlist=one,,three")[#"https://www.youtube.com/watch?v=one&playlist=one,,three"]#" "#emph[#"(YouTube video)"]


#"► "#link("https://vimeo.com/12345")[#"https://vimeo.com/12345"]#" "#emph[#"(Vimeo video)"]


#"► "#link("local%20clip.mp4")[#"local%20clip.mp4"]#" "#emph[#"(video)"]
