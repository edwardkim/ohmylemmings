import re
import unittest
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WEB_DIR = ROOT / 'apps/web/www'


class DomNode:
    def __init__(self, tag, attrs, parent=None):
        self.tag = tag
        self.attrs = dict(attrs)
        self.parent = parent
        self.children = []
        self.text_parts = []

    @property
    def id(self):
        return self.attrs.get('id', '')

    @property
    def classes(self):
        return set(self.attrs.get('class', '').split())

    @property
    def text(self):
        parts = list(self.text_parts)
        for child in self.children:
            parts.append(child.text)
        return ''.join(parts)

    def walk(self):
        yield self
        for child in self.children:
            yield from child.walk()

    def by_id(self, element_id):
        for node in self.walk():
            if node.id == element_id:
                return node
        return None


VOID_TAGS = {'meta', 'link', 'input', 'br', 'hr', 'img'}


class MiniDomParser(HTMLParser):
    def __init__(self):
        super().__init__()
        self.root = DomNode('document', {})
        self.stack = [self.root]

    def handle_starttag(self, tag, attrs):
        node = DomNode(tag, attrs, self.stack[-1])
        self.stack[-1].children.append(node)
        if tag not in VOID_TAGS:
            self.stack.append(node)

    def handle_endtag(self, tag):
        for index in range(len(self.stack) - 1, 0, -1):
            if self.stack[index].tag == tag:
                del self.stack[index:]
                break

    def handle_data(self, data):
        self.stack[-1].text_parts.append(data)


def parse_html(path):
    parser = MiniDomParser()
    parser.feed(path.read_text(encoding='utf-8'))
    return parser.root


class WebToolbarWordmarkTests(unittest.TestCase):
    def test_title_wordmark_r_button_hosts_hd_presentation_toggle(self):
        doc = parse_html(WEB_DIR / 'index.html')
        title = next(n for n in doc.walk() if n.tag == 'title')
        self.assertIn('Lemmings R', title.text)

        header = next(n for n in doc.walk() if n.tag == 'header')
        toggle = header.by_id('presentation')
        self.assertIsNotNone(toggle, 'HD/Original toggle #presentation must live in header title')
        self.assertEqual(toggle.tag, 'button')
        self.assertEqual(toggle.text.strip(), 'R')
        self.assertEqual(toggle.attrs.get('type'), 'button')
        self.assertIn('wordmark-r', toggle.classes)
        self.assertIn('aria-pressed', toggle.attrs)
        self.assertIn('data-mode', toggle.attrs)

        brand = next((n for n in header.walk() if 'brand' in n.classes), None)
        self.assertIsNotNone(brand)
        self.assertEqual(brand.text.strip(), 'LEMMINGS')

    def test_toolbar_keeps_stage_selectors_stage_name_and_actions_in_one_row(self):
        doc = parse_html(WEB_DIR / 'index.html')
        toolbar = next(n for n in doc.walk() if 'game-bar' in n.classes)

        # HD/Original toggle moved out of the toolbar into the title R wordmark.
        self.assertIsNone(toolbar.by_id('presentation'))

        # Stage selectors, stage name, and actions all live inside .game-bar.
        for control_id in ('difficulty', 'level', 'open-level', 'scene', 'stage-name', 'pause', 'restart', 'continue', 'fullscreen'):
            self.assertIsNotNone(toolbar.by_id(control_id), f'#{control_id} missing from .game-bar')

        # Ordering inside .game-bar: stage selectors -> stage name -> actions.
        ids_in_order = [n.id for n in toolbar.walk() if n.id]
        self.assertLess(ids_in_order.index('difficulty'), ids_in_order.index('stage-name'))
        self.assertLess(ids_in_order.index('level'), ids_in_order.index('stage-name'))
        self.assertLess(ids_in_order.index('stage-name'), ids_in_order.index('pause'))
        self.assertLess(ids_in_order.index('stage-name'), ids_in_order.index('fullscreen'))

    def test_stylesheet_keeps_toolbar_single_line_and_styles_r_wordmark(self):
        css = (WEB_DIR / 'style.css').read_text(encoding='utf-8')
        self.assertRegex(css, r'\.game-bar\s*\{[^}]*flex-wrap:\s*nowrap')
        self.assertNotRegex(css, r'\.game-bar\s*\{[^}]*flex-wrap:\s*wrap\b')
        self.assertRegex(css, r'\.toolbar-title\s*\{[^}]*white-space:\s*nowrap')
        self.assertRegex(css, r'\.toolbar-title\s*\{[^}]*text-overflow:\s*ellipsis')
        self.assertRegex(css, r'\.wordmark-r\s*\{')
        self.assertRegex(css, r'\.wordmark-r\[data-mode="hd"\]')

    def test_app_wires_wordmark_click_and_stage_name_updates(self):
        js = (WEB_DIR / 'app.js').read_text(encoding='utf-8')
        self.assertIn("document.querySelector('#stage-name')", js)
        self.assertIn('game.title()', js)
        self.assertRegex(js, r"presentation\.addEventListener\(\s*'click'")
        self.assertRegex(js, r"presentation\.addEventListener\(\s*'change'")
        self.assertIn("aria-pressed", js)
        self.assertIn("dataset.mode", js)


if __name__ == '__main__':
    unittest.main()
