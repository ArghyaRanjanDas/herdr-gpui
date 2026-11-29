"""The iOS app's share link, privacy page, and support page."""
from pathlib import Path
import re
import struct
import unittest

ROOT = Path(__file__).resolve().parents[2]
WEBSITE = ROOT / "website/site"
PAGES = ("privacy", "support")


class AppPagesTests(unittest.TestCase):
    def test_ios_share_link_has_a_large_card_and_an_app_store_destination(self):
        html = (WEBSITE / "ios/index.html").read_text()
        self.assertIn('<meta property="og:url" content="https://sheprd.org/ios/">', html)
        self.assertIn('<meta name="twitter:card" content="summary_large_image">', html)
        image = "https://sheprd.org/assets/ios-social.png"
        self.assertIn(f'<meta property="og:image" content="{image}">', html)
        self.assertIn(f'<meta name="twitter:image" content="{image}">', html)
        png = (WEBSITE / "assets/ios-social.png").read_bytes()
        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack(">II", png[16:24]), (1200, 600))
        self.assertIn('id="app-store" href="https://apps.apple.com/app/id6828536568"', html)
        self.assertIn('location.replace(document.getElementById("app-store").href)', html)

    def test_pages_are_canonical_and_share_the_masthead(self):
        masthead = re.search(r"<header class=\"masthead\">.*?</header>",
                             (WEBSITE / "testflight/index.html").read_text(), re.S).group(0)
        for slug in PAGES:
            with self.subTest(page=slug):
                html = (WEBSITE / slug / "index.html").read_text()
                self.assertIn(f'<link rel="canonical" href="https://sheprd.org/{slug}/">', html)
                self.assertIn(masthead, html)
                self.assertEqual(html.count("<h1"), 1)

    def test_privacy_keeps_the_push_relay_promises(self):
        # The same promises as the app's push relay setting (docs/apns-relay-plan.md).
        html = (WEBSITE / "privacy/index.html").read_text()
        for phrase in ("push.sheprd.org", "never stored or logged", "Settings &gt; Notifications &gt; Push Relay",
                       "Last updated", "no accounts, analytics, ads, or tracking"):
            self.assertIn(phrase, html)

    def test_support_offers_the_demo_and_links_privacy(self):
        html = (WEBSITE / "support/index.html").read_text()
        self.assertIn("Explore the Demo", html)
        self.assertIn('href="/privacy/"', html)
        demo = (ROOT / "ios/SheprdRemote/Demo/DemoOffer.swift").read_text()
        self.assertIn('Explore the Demo"', demo)


if __name__ == "__main__":
    unittest.main()
