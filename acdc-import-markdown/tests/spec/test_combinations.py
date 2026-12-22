"""Offline controls for the generated Markdown audit."""

import unittest
from collections import Counter

from combinations import RENDERERS, cases, compare, semantics


class Combinations(unittest.TestCase):
    def test_coverage(self):
        inputs = list(cases())
        self.assertEqual(len({case[0] for case in inputs}), len(inputs))
        self.assertEqual(len({(v, md) for _, v, md, _ in inputs}), len(inputs))
        self.assertEqual(Counter(case[1] for case in inputs), {"commonmark": 46, "gfm": 54})
        for key, variant, source, _ in inputs:
            if variant == "commonmark":
                self.assertNotIn("~~", source, key)

    def test_fence_continuation_and_control(self):
        generated = {key: (source, html) for key, _, source, html in cases()}
        tight, expected = generated["gfm-fence-ul-del-tight"]
        loose, control = generated["gfm-fence-ul-del-loose"]
        self.assertEqual(loose, tight.replace("\n  ~~Old~~", "\n\n  ~~Old~~"))
        self.assertEqual(expected, control)

        # Before 523c712f8 the entire continuation disappeared without a warning.
        missing = "<ul><li><pre>log</pre></li></ul>"
        rendered = (
            '<div class="ulist">\n<ul>\n<li>\n<p></p>\n<pre>log</pre>\n'
            '<p><span class="line-through">Old</span> <a href="guide.md">new</a></p>'
            "\n</li>\n</ul>\n</div>"
        )
        row = dict.fromkeys(RENDERERS, rendered)
        row.update(expected=expected, diagnostics={"import": "warning"})
        self.assertEqual(compare(row), [])
        row["acdc-draft"] = missing
        self.assertEqual(compare(row), ["acdc-draft"])
        row["asciidoctor"] = None
        row["errors"] = {"asciidoctor": 1}
        self.assertEqual(compare(row), ["acdc-draft"])

    def test_inline_differences(self):
        original = '<p><em>Old</em> <a href="a" title="Guide"><code>a  b</code></a></p>'
        for changed in [
            original.replace("Old", "New"),
            original.replace("</em> ", "</em>"),
            original.replace("a  b", "a b"),
            original.replace('href="a"', 'href="b"'),
            original.replace(' title="Guide"', ""),
            '<p><em>Old</em> <code><a href="a" title="Guide">a  b</a></code></p>',
        ]:
            with self.subTest(changed=changed):
                self.assertNotEqual(semantics(original), semantics(changed))


if __name__ == "__main__":
    unittest.main()
