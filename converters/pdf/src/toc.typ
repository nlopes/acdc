#let _acdc_toc_leader = box(width: 1fr, pdf.artifact(layout(space => {
  // Shape one run of dots and distribute the spare width between them.
  // Leave very short runs and the 1000-copy limit to Typst's repeat.
  let dot = measure([.]).width
  let count = if dot > 0pt { calc.floor(space.width / dot) } else { 0 }
  if count >= 2 and count <= 1000 {
    let gap = (space.width - count * dot) / (count - 1)
    text(kerning: false, ligatures: false, tracking: gap, "." * count)
  } else {
    repeat[.]
  }
})))
#let _acdc_toc_entry(target, depth, body, simple: true) = context link(target, layout(region => {
  let indent = depth * 1.25em
  let number = counter(page).display(at: target)
  // Allow for two half-em gutters and at least one em of dots. Use the
  // grid when a title could wrap or its font changes the row height.
  let fits = simple and {
    let title = measure(body)
    let page = measure(number)
    title.height == page.height and (
      title.width + (indent + 2em).to-absolute() + page.width < region.width
    )
  }
  if fits {
    block(width: 100%, inset: (left: indent), breakable: false, {
      // Isolate bidirectional titles so the page number stays at the edge.
      box(body)
      h(0.5em)
      _acdc_toc_leader
      h(0.5em)
      number
    })
  } else {
    pad(left: indent, grid(
      columns: (auto, 1fr, auto),
      column-gutter: 0.5em,
      body, repeat[.], number,
    ))
  }
}))
