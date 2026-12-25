#!/usr/bin/env python3
"""End-to-end verification for the Lieshees Dungeon embed widget.

Serves dashboard/public on an ephemeral loopback port and drives headless Edge
through Playwright. Checks:
  - script-tag mount, sibling generator loading, and Shadow DOM isolation
  - 1440x900 and 320x844 layouts with no horizontal overflow
  - keyboard/button movement, rune-gate solving, wall blocking, and completion
  - callback, CustomEvent, hidden form input, and base64url proof contract
  - reset/new challenge, alternative method, invalid config, generator failure
  - CSP nonce propagation and prefers-reduced-motion

Run with: python3.11 dashboard/tests/embed_widget_verify.py
(requires Playwright and Microsoft Edge installed; override EDGE_PATH if needed)
"""

from __future__ import annotations

import base64
import datetime
import functools
import http.server
import json
import os
import re
import sys
import threading
from pathlib import Path

from playwright.sync_api import Page, sync_playwright

ROOT = Path(__file__).resolve().parent.parent  # dashboard
PUBLIC = ROOT / "public"
EDGE = "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"
BASE = ""

CHECKS = 0


def check(condition, message):
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError("FAIL: " + message)
    print("[PASS] " + message)


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def wait_mounted(page: Page, host_id: str):
    page.wait_for_function(
        """(id) => {
          const host = document.getElementById(id);
          if (!host || !host.shadowRoot) return false;
          return !!host.shadowRoot.querySelector('.lsd-grid')
            && !!host.shadowRoot.querySelector('.lsd-status');
        }""",
        arg=host_id,
    )


def shadow_text(page: Page, host_id: str, selector: str) -> str:
    text = page.locator(f"#{host_id} {selector}").first.text_content()
    return text or ""


def hidden_input(page: Page, host_id: str, name: str):
    return page.evaluate(
        """([hostId, name]) => {
          const host = document.getElementById(hostId);
          const inputs = Array.from(host.querySelectorAll('input[type="hidden"]'));
          const input = inputs.find((item) => item.name === name);
          if (!input) return null;
          return {
            value: input.value,
            parentIsHost: input.parentNode === host,
            rootIsDocument: input.getRootNode() === document,
            inForm: input.form ? input.form.id : null
          };
        }""",
        [host_id, name],
    )


def decode_proof(encoded: str):
    check(
        bool(re.fullmatch(r"[A-Za-z0-9_-]+", encoded)),
        "hidden proof value is base64url without padding or +/",
    )
    padded = encoded + "=" * ((4 - len(encoded) % 4) % 4)
    raw = base64.urlsafe_b64decode(padded.encode("ascii"))
    return json.loads(raw.decode("utf-8"))


def iso8601(value: str):
    check(
        isinstance(value, str) and value.endswith("Z"),
        "completed_at is an ISO-8601 UTC string",
    )
    parsed = datetime.datetime.fromisoformat(value.replace("Z", "+00:00"))
    check(parsed.tzinfo is not None, "completed_at parses with a timezone")
    return parsed


def route_for(page: Page, seed: int, difficulty: str, variant: str):
    return page.evaluate(
        """({ seed, difficulty, variant }) => {
          const generator = window.LiesheesDungeon;
          const dungeon = generator.create({ seed, difficulty, variant });

          function bfs(sx, sy, tx, ty) {
            const queue = [[sx, sy]];
            const prev = new Map();
            prev.set(sx + ',' + sy, null);
            const dirs = [
              ['left', -1, 0],
              ['right', 1, 0],
              ['up', 0, -1],
              ['down', 0, 1]
            ];
            while (queue.length) {
              const [x, y] = queue.shift();
              if (x === tx && y === ty) {
                const path = [];
                let cur = x + ',' + y;
                while (prev.get(cur)) {
                  const item = prev.get(cur);
                  path.push(item[2]);
                  cur = item[0] + ',' + item[1];
                }
                return path.reverse();
              }
              for (const dir of dirs) {
                const nx = x + dir[1];
                const ny = y + dir[2];
                if (nx < 0 || ny < 0 || nx >= dungeon.width || ny >= dungeon.height) continue;
                if (dungeon.rows[ny][nx] === '#') continue;
                const key = nx + ',' + ny;
                if (prev.has(key)) continue;
                prev.set(key, [x, y, dir[0]]);
                queue.push([nx, ny]);
              }
            }
            throw new Error('No path found');
          }

          const path = dungeon.twist === 'rune-gate'
            ? bfs(dungeon.start.x, dungeon.start.y, dungeon.rune.x, dungeon.rune.y)
                .concat(bfs(dungeon.rune.x, dungeon.rune.y, dungeon.exit.x, dungeon.exit.y))
            : bfs(dungeon.start.x, dungeon.start.y, dungeon.exit.x, dungeon.exit.y);

          return {
            dungeon: {
              seed: dungeon.seed,
              difficulty: dungeon.difficulty,
              variant: dungeon.variant,
              requestedVariant: dungeon.requestedVariant,
              twist: dungeon.twist,
              start: dungeon.start,
              exit: dungeon.exit,
              rune: dungeon.rune,
              width: dungeon.width,
              height: dungeon.height
            },
            path
          };
        }""",
        {"seed": seed, "difficulty": difficulty, "variant": variant},
    )


def install_capture(page: Page):
    page.evaluate(
        """() => {
          window.__embedTest = {
            complete: [],
            reset: [],
            alternative: [],
            error: [],
            callback: [],
            easyCallback: [],
            altCallback: []
          };
          document.addEventListener('lieshees:dungeon-complete', (event) => {
            window.__embedTest.complete.push(event.detail);
          });
          document.addEventListener('lieshees:dungeon-reset', (event) => {
            window.__embedTest.reset.push(event.detail);
          });
          document.addEventListener('lieshees:dungeon-alternative', (event) => {
            window.__embedTest.alternative.push(event.detail);
          });
          document.addEventListener('lieshees:dungeon-error', (event) => {
            window.__embedTest.error.push(event.detail);
          });

          function wrap(name, key) {
            const original = window[name];
            if (typeof original !== 'function') return;
            window[name] = function (detail) {
              window.__embedTest[key].push(detail);
              return original.apply(this, arguments);
            };
          }
          wrap('onDungeonComplete', 'callback');
          wrap('onEasyComplete', 'easyCallback');
          wrap('onAlternativeVerification', 'altCallback');
        }"""
    )


def get_capture(page: Page, key: str):
    return page.evaluate("(key) => window.__embedTest[key]", key)


def verify_geometry_at_mobile(page: Page):
    geo = page.evaluate(
        """() => {
          const vw = window.innerWidth;
          const result = {
            vw,
            docScrollWidth: document.documentElement.scrollWidth,
            bodyScrollWidth: document.body.scrollWidth,
            widgets: {}
          };
          for (const id of ['std-widget', 'easy-widget']) {
            const host = document.getElementById(id);
            const root = host.shadowRoot;
            const hostRect = host.getBoundingClientRect();
            const card = root.querySelector('.lsd-card');
            const cardRect = card.getBoundingClientRect();
            const grid = root.querySelector('.lsd-grid');
            const gridRect = grid.getBoundingClientRect();
            const offenders = Array.from(root.querySelectorAll('*'))
              .filter((el) => {
                const rect = el.getBoundingClientRect();
                return rect.width > 0 && (rect.right > vw + 0.5 || rect.left < -0.5);
              })
              .map((el) => el.className || el.tagName);
            const smallButtons = Array.from(root.querySelectorAll('button'))
              .map((button) => {
                const rect = button.getBoundingClientRect();
                return {
                  label: button.getAttribute('aria-label') || button.textContent.trim(),
                  w: rect.width,
                  h: rect.height
                };
              })
              .filter((item) => item.w < 44 || item.h < 44);
            result.widgets[id] = {
              host: { left: hostRect.left, right: hostRect.right, width: hostRect.width },
              card: { left: cardRect.left, right: cardRect.right, width: cardRect.width },
              grid: { left: gridRect.left, right: gridRect.right, width: gridRect.width },
              offenders,
              smallButtons,
              cells: root.querySelectorAll('.lsd-cell').length,
              colsVar: grid.style.getPropertyValue('--cols'),
              colsCount: getComputedStyle(grid).gridTemplateColumns.split(' ').length
            };
          }
          return result;
        }"""
    )
    check(geo["vw"] == 320, "mobile viewport is 320px wide")
    check(
        geo["docScrollWidth"] <= 320,
        f"320px page has no horizontal overflow (scrollWidth={geo['docScrollWidth']})",
    )
    check(
        geo["bodyScrollWidth"] <= 320,
        f"320px body has no horizontal overflow (scrollWidth={geo['bodyScrollWidth']})",
    )
    for host_id in ("std-widget", "easy-widget"):
        widget = geo["widgets"][host_id]
        check(widget["offenders"] == [], f"320px {host_id} shadow DOM has no out-of-viewport elements")
        check(
            widget["host"]["left"] >= 0 and widget["host"]["right"] <= 320,
            f"320px {host_id} host fits viewport",
        )
        check(
            widget["card"]["left"] >= 0 and widget["card"]["right"] <= 320,
            f"320px {host_id} card fits viewport",
        )
        check(
            widget["grid"]["left"] >= 0 and widget["grid"]["right"] <= 320,
            f"320px {host_id} grid fits viewport",
        )
        check(
            widget["smallButtons"] == [],
            f"320px {host_id} all buttons are at least 44x44",
        )
    check(geo["widgets"]["std-widget"]["cells"] == 135, "320px Standard grid keeps 135 cells")
    check(geo["widgets"]["easy-widget"]["cells"] == 77, "320px Easy grid keeps 77 cells")
    check(geo["widgets"]["std-widget"]["colsVar"] == "15", "320px Standard --cols is 15")
    check(geo["widgets"]["easy-widget"]["colsVar"] == "11", "320px Easy --cols is 11")


def main():
    global BASE
    executable = os.environ.get("EDGE_PATH", EDGE)
    if not Path(executable).exists():
        raise SystemExit("Edge executable not found at " + executable)

    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", 0), functools.partial(QuietHandler, directory=str(PUBLIC))
    )
    port = server.server_address[1]
    BASE = f"http://127.0.0.1:{port}"
    threading.Thread(target=server.serve_forever, daemon=True).start()

    try:
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(
                executable_path=executable, headless=True
            )

            # ---------------------------------------------------------------
            # 1. Desktop mount, generator loading, isolation, palette, a11y
            # ---------------------------------------------------------------
            page = browser.new_page(viewport={"width": 1440, "height": 900})
            console_errors = []
            page_errors = []
            responses = {}
            page.on(
                "console",
                lambda msg: console_errors.append(msg.text)
                if msg.type == "error"
                else None,
            )
            page.on("pageerror", lambda err: page_errors.append(str(err)))
            page.on(
                "response",
                lambda response: responses.__setitem__(
                    response.url, response.status
                )
                if "/assets/" in response.url
                else None,
            )

            page.goto(BASE + "/embed-example.html", wait_until="load")
            wait_mounted(page, "std-widget")
            wait_mounted(page, "easy-widget")

            check(page_errors == [], "desktop page has no uncaught page errors")
            check(console_errors == [], "desktop page has no console errors")
            check(
                responses.get(BASE + "/assets/embed/lieshees-dungeon.js") == 200,
                "widget script responded 200",
            )
            check(
                responses.get(BASE + "/assets/js/dungeon.js") == 200,
                "sibling generator script responded 200",
            )

            api = page.evaluate(
                """() => ({
                  widget: {
                    exists: !!window.LiesheesDungeonWidget,
                    version: window.LiesheesDungeonWidget && window.LiesheesDungeonWidget.version,
                    hasMount: typeof (window.LiesheesDungeonWidget || {}).mount === 'function',
                    hasReset: typeof (window.LiesheesDungeonWidget || {}).reset === 'function'
                  },
                  generator: {
                    exists: !!window.LiesheesDungeon,
                    hasCreate: typeof (window.LiesheesDungeon || {}).create === 'function',
                    hasBegin: typeof (window.LiesheesDungeon || {}).begin === 'function',
                    hasStep: typeof (window.LiesheesDungeon || {}).step === 'function'
                  },
                  generatorScripts: Array.from(document.scripts)
                    .filter((script) => /\\/assets\\/js\\/dungeon\\.js(?:[?#]|$)/.test(script.src))
                    .map((script) => script.src)
                })"""
            )
            check(api["widget"]["exists"], "window.LiesheesDungeonWidget is exposed")
            check(api["widget"]["hasMount"], "widget public mount(el) exists")
            check(api["widget"]["hasReset"], "widget public reset(el) exists")
            check(
                isinstance(api["widget"]["version"], str) and len(api["widget"]["version"]) > 0,
                "widget public version is exposed",
            )
            check(api["generator"]["exists"], "window.LiesheesDungeon generator is loaded")
            check(api["generator"]["hasCreate"], "generator create() is available")
            check(api["generator"]["hasBegin"], "generator begin() is available")
            check(api["generator"]["hasStep"], "generator step() is available")
            check(
                api["generatorScripts"] == [BASE + "/assets/js/dungeon.js"],
                "widget dynamically loads exactly one sibling generator script at /assets/js/dungeon.js",
            )

            # Idempotent explicit mount.
            mount_info = page.evaluate(
                """() => {
                  const host = document.getElementById('std-widget');
                  const first = window.LiesheesDungeonWidget.mount(host);
                  const second = window.LiesheesDungeonWidget.mount(host);
                  const root = host.shadowRoot;
                  return {
                    same: first === second,
                    cards: root.querySelectorAll('.lsd-card').length,
                    grids: root.querySelectorAll('.lsd-grid').length,
                    cells: root.querySelectorAll('.lsd-cell').length
                  };
                }"""
            )
            check(mount_info["same"], "explicit mount(el) is idempotent (same instance)")
            check(
                mount_info["cards"] == 1 and mount_info["grids"] == 1,
                "explicit re-mount does not duplicate the widget DOM",
            )
            check(mount_info["cells"] == 135, "explicit re-mount keeps 135 Standard cells")

            std_info = page.evaluate(
                """() => {
                  const host = document.getElementById('std-widget');
                  const root = host.shadowRoot;
                  const grid = root.querySelector('.lsd-grid');
                  const card = root.querySelector('.lsd-card');
                  const title = root.querySelector('.lsd-title');
                  const status = root.querySelector('.lsd-status');
                  const buttons = Array.from(root.querySelectorAll('button'));
                  return {
                    hasShadow: !!host.shadowRoot,
                    title: title && title.textContent,
                    lede: root.querySelector('.lsd-lede') && root.querySelector('.lsd-lede').textContent,
                    meta: root.querySelector('.lsd-meta') && root.querySelector('.lsd-meta').textContent,
                    legend: root.querySelector('.lsd-legend') && root.querySelector('.lsd-legend').innerText.replace(/\\s+/g, ' ').trim(),
                    statusRole: status && status.getAttribute('role'),
                    statusLive: status && status.getAttribute('aria-live'),
                    statusText: status && status.textContent,
                    cardBg: getComputedStyle(card).backgroundColor,
                    wallBg: getComputedStyle(root.querySelector('.lsd-wall')).backgroundColor,
                    exitBg: getComputedStyle(root.querySelector('.lsd-exit')).backgroundColor,
                    runeBg: getComputedStyle(root.querySelector('.lsd-rune')).backgroundColor,
                    gridTabIndex: grid.getAttribute('tabindex'),
                    gridRole: grid.getAttribute('role'),
                    gridAria: grid.getAttribute('aria-label'),
                    colsVar: grid.style.getPropertyValue('--cols'),
                    colsComputed: getComputedStyle(grid).gridTemplateColumns.split(' ').length,
                    cells: root.querySelectorAll('.lsd-cell').length,
                    playerCount: root.querySelectorAll('.lsd-player').length,
                    exitCount: root.querySelectorAll('.lsd-exit').length,
                    runeCount: root.querySelectorAll('.lsd-rune').length,
                    cellLabelsEmpty: Array.from(root.querySelectorAll('.lsd-cell'))
                      .filter((cell) => !cell.getAttribute('aria-label')).length,
                    buttonLabels: buttons.map((button) => button.getAttribute('aria-label') || button.textContent.trim()),
                    pageButtonBg: getComputedStyle(document.getElementById('reset-standard')).backgroundColor,
                    widgetButtonBg: getComputedStyle(root.querySelector('.lsd-btn')).backgroundColor
                  };
                }"""
            )
            check(std_info["hasShadow"], "Standard widget renders inside a Shadow DOM")
            check(std_info["title"] == "Verify you're continuing", "heading copy matches")
            check(
                std_info["lede"] == "Help the character reach the exit.",
                "instructions copy matches",
            )
            check(
                std_info["meta"]
                == "Standard \u00b7 Concentric rings \u00b7 Rune gate \u00b7 Seed 4",
                "Standard meta shows difficulty, variant, twist, and pinned seed 4",
            )
            check(
                "You (knight)" in std_info["legend"]
                and "Exit" in std_info["legend"]
                and "Rune \u2014 collect before the exit" in std_info["legend"],
                "legend shows visible text labels for knight, exit, and rune",
            )
            check(std_info["statusRole"] == "status", "status element has role=status")
            check(std_info["statusLive"] == "polite", "status element has aria-live=polite")
            check(std_info["cardBg"] == "rgb(243, 243, 238)", "card uses palette surface #F3F3EE")
            check(std_info["wallBg"] == "rgb(24, 33, 29)", "walls use palette ink #18211D")
            check(std_info["exitBg"] == "rgb(23, 105, 71)", "exit uses palette action #176947")
            check(std_info["runeBg"] == "rgb(201, 237, 138)", "rune uses palette accent #C9ED8A")
            check(std_info["gridTabIndex"] == "0", "grid is focusable via tabindex=0")
            check(std_info["gridRole"] == "group", "grid exposes role=group")
            check(
                "columns by" in (std_info["gridAria"] or ""),
                "grid has an accessible label describing dimensions/instructions",
            )
            check(std_info["colsVar"] == "15", "Standard grid uses CSS var --cols: 15")
            check(std_info["colsComputed"] == 15, "Standard computed grid has 15 columns")
            check(std_info["cells"] == 135, "Standard renders 15x9 = 135 cells")
            check(std_info["playerCount"] == 1, "exactly one knight/player cell is rendered")
            check(std_info["exitCount"] == 1, "exactly one exit cell is rendered")
            check(std_info["runeCount"] == 1, "one rune cell is rendered for the rune-gate twist")
            check(std_info["cellLabelsEmpty"] == 0, "every grid cell has an aria-label")
            check(
                std_info["pageButtonBg"] != std_info["widgetButtonBg"],
                "page CSS button styles do not leak into the Shadow DOM widget",
            )
            # CSS isolation check using a page-level button style (#18211D)
            check(
                std_info["pageButtonBg"] == "rgb(24, 33, 29)",
                "demo page button style is active outside the widget",
            )

            # Touch targets and focus-visible rings.
            focus_seen = page.evaluate(
                """() => {
                  const host = document.getElementById('std-widget');
                  const root = host.shadowRoot;
                  const result = { gridRing: null, buttonRing: null, smallButtons: [] };
                  for (const button of root.querySelectorAll('button')) {
                    const rect = button.getBoundingClientRect();
                    if (rect.width < 44 || rect.height < 44) {
                      result.smallButtons.push({ label: button.textContent.trim(), w: rect.width, h: rect.height });
                    }
                  }
                  return result;
                }"""
            )
            check(
                focus_seen["smallButtons"] == [],
                "desktop widget buttons meet the 44x44 touch target minimum",
            )
            saw_grid_ring = False
            saw_button_ring = False
            for _ in range(28):
                page.keyboard.press("Tab")
                focus = page.evaluate(
                    """() => {
                      const active = document.activeElement;
                      if (!active || !active.shadowRoot || !active.shadowRoot.activeElement) {
                        return { inShadow: false };
                      }
                      const target = active.shadowRoot.activeElement;
                      const style = getComputedStyle(target);
                      return {
                        inShadow: true,
                        cls: target.className,
                        outlineStyle: style.outlineStyle,
                        outlineWidth: style.outlineWidth,
                        outlineColor: style.outlineColor
                      };
                    }"""
                )
                if not focus.get("inShadow"):
                    continue
                if (
                    focus.get("outlineStyle") == "solid"
                    and focus.get("outlineWidth") == "3px"
                    and focus.get("outlineColor") == "rgb(24, 33, 29)"
                ):
                    if "lsd-grid" in focus.get("cls", ""):
                        saw_grid_ring = True
                    if "lsd-btn" in focus.get("cls", "") or "lsd-move" in focus.get("cls", ""):
                        saw_button_ring = True
                if saw_grid_ring and saw_button_ring:
                    break
            check(saw_grid_ring, "grid shows a 3px focus-visible ring when tab-focused")
            check(saw_button_ring, "widget buttons show a 3px focus-visible ring when tab-focused")

            easy_info = page.evaluate(
                """() => {
                  const host = document.getElementById('easy-widget');
                  const root = host.shadowRoot;
                  const grid = root.querySelector('.lsd-grid');
                  return {
                    meta: root.querySelector('.lsd-meta').textContent,
                    legend: root.querySelector('.lsd-legend').innerText.replace(/\\s+/g, ' ').trim(),
                    colsVar: grid.style.getPropertyValue('--cols'),
                    colsComputed: getComputedStyle(grid).gridTemplateColumns.split(' ').length,
                    cells: root.querySelectorAll('.lsd-cell').length,
                    runeCount: root.querySelectorAll('.lsd-rune').length
                  };
                }"""
            )
            check(
                easy_info["meta"].startswith("Easy \u00b7 Braided tunnels \u00b7 Seed ")
                and "Rune gate" not in easy_info["meta"],
                "Easy meta shows Easy difficulty, concrete braid label, and a CSPRNG seed",
            )
            easy_seed_match = re.search(r"Seed (\d+)$", easy_info["meta"])
            check(
                easy_seed_match is not None
                and 0 <= int(easy_seed_match.group(1)) <= 4294967295,
                "Easy widget uses a uint32 CSPRNG seed",
            )
            check(easy_info["colsVar"] == "11", "Easy grid uses CSS var --cols: 11")
            check(easy_info["colsComputed"] == 11, "Easy computed grid has 11 columns")
            check(easy_info["cells"] == 77, "Easy renders 11x7 = 77 cells")
            check(easy_info["runeCount"] == 0, "Easy challenge has no rune-gate twist")

            install_capture(page)

            # ---------------------------------------------------------------
            # 2. Solve Standard (seed 4, rune-gate) by clicking arrow buttons
            # ---------------------------------------------------------------
            std_route = route_for(page, 4, "Standard", "auto")
            check(
                std_route["dungeon"]["twist"] == "rune-gate",
                "seed 4 Standard is indeed the rune-gate twist case",
            )
            check(
                len(std_route["path"]) == 18,
                "seed 4 Standard BFS route has 18 moves",
            )
            check(
                std_route["path"][:4] == ["right", "right", "right", "right"],
                "seed 4 route reaches the rune in its first four moves",
            )

            for index, direction in enumerate(std_route["path"]):
                page.locator(f"#std-widget .lsd-move-{direction}").click()
                if index == 3:
                    rune_status = shadow_text(page, "std-widget", ".lsd-status")
                    legend_after_rune = shadow_text(page, "std-widget", ".lsd-legend")
                    check(
                        "Rune collected" in rune_status,
                        "moving onto the rune updates the live status text",
                    )
                    check(
                        "Rune \u2014 collected" in legend_after_rune,
                        "legend visibly updates the rune state after collection",
                    )
                    check(
                        page.locator("#std-widget .lsd-rune").count() == 0,
                        "rune marker disappears after collection",
                    )

            std_status = shadow_text(page, "std-widget", ".lsd-status")
            check(
                std_status == "Exit reached. Verification step complete.",
                "Standard completion shows visible success text",
            )
            check(
                "lsd-status-success" in page.locator("#std-widget .lsd-status").get_attribute("class"),
                "Standard completion applies the success status style",
            )
            check(
                page.locator("#std-widget .lsd-cell.lsd-player.lsd-exit").count() == 1,
                "knight finishes on the exit cell",
            )
            check(
                page.locator("#std-widget").get_attribute("data-status") == "complete",
                "Standard host data-status becomes complete",
            )
            callback_status = page.locator("#callback-status").text_content()
            check(
                callback_status
                == "Standard callback received: challenge demo-standard-001, seed 4, 18 moves, twist rune-gate.",
                "data-callback global function updated visible page status",
            )
            hidden = hidden_input(page, "std-widget", "challenge_proof")
            check(hidden is not None, "completion creates hidden input named challenge_proof")
            check(hidden["parentIsHost"], "hidden proof input is appended to the host's light DOM")
            check(hidden["rootIsDocument"], "hidden proof input lives in the document tree, not the shadow root")
            check(hidden["inForm"] == "signup-form", "hidden proof input is associated with the surrounding form")
            hidden_value = hidden["value"]
            proof = decode_proof(hidden_value)

            check(proof["v"] == 1, "proof v is 1")
            check(proof["kind"] == "lieshees-dungeon", "proof kind is lieshees-dungeon")
            check(proof["challenge_id"] == "demo-standard-001", "proof echoes data-challenge-id")
            check(proof["seed"] == 4, "proof seed is pinned seed 4")
            check(proof["difficulty"] == "Standard", "proof difficulty is Standard")
            check(proof["variant"] == std_route["dungeon"]["variant"], "proof variant matches generated dungeon")
            check(proof["requested_variant"] == "auto", "proof requested_variant is auto")
            check(proof["twist"] == "rune-gate", "proof twist is rune-gate")
            check(proof["moves"] == std_route["path"], "proof moves match the clicked direction sequence")
            check(proof["client_proof_only"] is True, "proof is marked client_proof_only: true")
            iso8601(proof["completed_at"])

            capture = page.evaluate(
                "() => ({ complete: window.__embedTest.complete, callback: window.__embedTest.callback })"
            )
            check(len(capture["complete"]) == 1, "exactly one dungeon-complete event fired for Standard")
            check(len(capture["callback"]) == 1, "Standard callback fired exactly once")
            check(capture["complete"][0] == proof, "dungeon-complete event detail equals the proof object")
            check(capture["callback"][0] == proof, "callback argument equals the proof object")

            ev_log = page.locator("#event-log").inner_text()
            check(
                "lieshees:dungeon-complete from std-widget" in ev_log,
                "page-level event log observed the bubbling complete event",
            )

            # FormData picks up the hidden proof input.
            page.fill("#full-name", "Aisyah Rahman")
            page.fill("#email", "aisyah@example.com")
            page.locator("#signup-form button[type=submit]").click()
            form_preview = page.locator("#form-preview").text_content()
            check(
                "challenge_proof=" + hidden_value in form_preview,
                "FormData submission includes the hidden proof value in the surrounding form",
            )
            check(
                "full_name=Aisyah Rahman" in form_preview
                and "email=aisyah@example.com" in form_preview,
                "form submission still includes the normal client fields",
            )

            # Further moves after completion are blocked and do not emit again.
            page.locator("#std-widget .lsd-move-left").click()
            blocked_status = shadow_text(page, "std-widget", ".lsd-status")
            check(
                "already complete" in blocked_status,
                "after completion, further movement is blocked with explanatory text",
            )
            check(
                hidden_input(page, "std-widget", "challenge_proof")["value"] == hidden_value,
                "blocked move after completion leaves the hidden proof unchanged",
            )
            counts = page.evaluate(
                "() => ({ complete: window.__embedTest.complete.length, callback: window.__embedTest.callback.length })"
            )
            check(
                counts == {"complete": 1, "callback": 1},
                "blocked move after completion does not re-fire event or callback",
            )

            # ---------------------------------------------------------------
            # 3. Page-level reset via LiesheesDungeonWidget.reset()
            # ---------------------------------------------------------------
            page.locator("#reset-standard").click()
            reset_events = get_capture(page, "reset")
            check(
                reset_events[-1] == {"challenge_id": "demo-standard-001", "seed": 4},
                "reset dispatches dungeon-reset with challenge_id and seed",
            )
            check(
                page.locator("#std-widget").get_attribute("data-status") is None,
                "reset removes the host's complete data-status",
            )
            reset_input = hidden_input(page, "std-widget", "challenge_proof")
            check(
                reset_input is not None and reset_input["value"] == "",
                "reset clears the hidden proof input value",
            )
            counts = page.evaluate(
                "() => ({ complete: window.__embedTest.complete.length, callback: window.__embedTest.callback.length })"
            )
            check(
                counts == {"complete": 1, "callback": 1},
                "reset does not re-fire completion event or callback",
            )
            check(
                shadow_text(page, "std-widget", ".lsd-status")
                == "Position reset. Help the character reach the exit.",
                "reset restores the initial status message",
            )
            check(
                page.locator("#std-widget .lsd-rune").count() == 1
                and page.locator("#std-widget .lsd-cell.lsd-player.lsd-exit").count() == 0,
                "reset returns the knight to start and restores the rune marker",
            )

            # Wall block after reset: start (1,1), left is a wall.
            page.locator("#std-widget .lsd-move-left").click()
            check(
                shadow_text(page, "std-widget", ".lsd-status") == "Blocked by a wall.",
                "moving into a wall gives visible blocked feedback",
            )
            check(
                hidden_input(page, "std-widget", "challenge_proof")["value"] == "",
                "blocked wall move does not create a proof value",
            )

            # Widget Restart position button (inside shadow DOM).
            reset_before = len(get_capture(page, "reset"))
            page.locator("#std-widget .lsd-restart").click()
            check(
                len(get_capture(page, "reset")) == reset_before + 1,
                "widget Restart position dispatches dungeon-reset",
            )
            check(
                shadow_text(page, "std-widget", ".lsd-status")
                == "Position reset. Help the character reach the exit.",
                "widget Restart position resets the status text",
            )

            # ---------------------------------------------------------------
            # 4. New challenge with pinned seed keeps seed 4
            # ---------------------------------------------------------------
            page.locator("#std-widget .lsd-new").click()
            reset_events = get_capture(page, "reset")
            check(
                reset_events[-1] == {"challenge_id": "demo-standard-001", "seed": 4},
                "pinned New challenge dispatches reset event with the pinned seed",
            )
            check(
                shadow_text(page, "std-widget", ".lsd-meta")
                == "Standard \u00b7 Concentric rings \u00b7 Rune gate \u00b7 Seed 4",
                "pinned New challenge keeps data-seed=4",
            )
            check(
                shadow_text(page, "std-widget", ".lsd-status")
                == "New challenge loaded. Seed 4.",
                "pinned New challenge updates visible status",
            )
            check(
                page.locator("#std-widget").get_attribute("data-status") is None,
                "New challenge clears the complete data-status",
            )
            check(
                hidden_input(page, "std-widget", "challenge_proof")["value"] == "",
                "New challenge clears the hidden proof input",
            )
            counts = page.evaluate(
                "() => ({ complete: window.__embedTest.complete.length, callback: window.__embedTest.callback.length })"
            )
            check(
                counts == {"complete": 1, "callback": 1},
                "New challenge does not call completion callback",
            )

            # ---------------------------------------------------------------
            # 5. Alternative button dispatches event/callback, never completes
            # ---------------------------------------------------------------
            counts_before = page.evaluate(
                """() => ({
                  complete: window.__embedTest.complete.length,
                  callback: window.__embedTest.callback.length,
                  altCallback: window.__embedTest.altCallback.length
                })"""
            )
            page.locator("#std-widget .lsd-alt").click()
            alt_events = get_capture(page, "alternative")
            alt_callbacks = get_capture(page, "altCallback")
            check(
                alt_events[-1] == {"challenge_id": "demo-standard-001", "seed": 4},
                "alternative button dispatches lieshees:dungeon-alternative with context",
            )
            check(
                alt_callbacks[-1] == {"challenge_id": "demo-standard-001", "seed": 4},
                "data-alternative-callback receives the alternative detail",
            )
            check(
                shadow_text(page, "std-widget", ".lsd-status")
                == "Alternative verification requested.",
                "alternative button shows request feedback",
            )
            check(
                page.locator("#std-widget").get_attribute("data-status") is None,
                "alternative button never sets host data-status=complete",
            )
            check(
                hidden_input(page, "std-widget", "challenge_proof")["value"] == "",
                "alternative button never fills the hidden proof input",
            )
            counts_after = page.evaluate(
                """() => ({
                  complete: window.__embedTest.complete.length,
                  callback: window.__embedTest.callback.length,
                  altCallback: window.__embedTest.altCallback.length
                })"""
            )
            check(
                counts_after["complete"] == counts_before["complete"]
                and counts_after["callback"] == counts_before["callback"],
                "alternative button does not fire completion or completion callback",
            )
            check(
                counts_after["altCallback"] == counts_before["altCallback"] + 1,
                "alternative callback fired exactly once",
            )
            check(
                "lieshees:dungeon-alternative from std-widget" in page.locator("#event-log").inner_text(),
                "page-level event log observed the alternative event",
            )

            # ---------------------------------------------------------------
            # 6. Easy widget: unpinned New challenge gets fresh seed; solve via keyboard
            # ---------------------------------------------------------------
            easy_meta_before = shadow_text(page, "easy-widget", ".lsd-meta")
            easy_seed_before = int(re.search(r"Seed (\d+)$", easy_meta_before).group(1))
            page.locator("#easy-widget .lsd-new").click()
            easy_meta_after = shadow_text(page, "easy-widget", ".lsd-meta")
            easy_seed_after = int(re.search(r"Seed (\d+)$", easy_meta_after).group(1))
            check(
                easy_seed_after != easy_seed_before,
                "unpinned New challenge draws a fresh seed",
            )
            check(
                0 <= easy_seed_after <= 4294967295,
                "fresh Easy seed is still a uint32",
            )
            check(
                easy_meta_after
                == f"Easy \u00b7 Braided tunnels \u00b7 Seed {easy_seed_after}",
                "Easy meta updates with the fresh seed and keeps braid variant",
            )
            reset_events = get_capture(page, "reset")
            check(
                reset_events[-1]
                == {"challenge_id": "demo-easy-001", "seed": easy_seed_after},
                "Easy New challenge dispatches reset event with the fresh seed",
            )
            check(
                shadow_text(page, "easy-widget", ".lsd-status")
                == f"New challenge loaded. Seed {easy_seed_after}.",
                "Easy New challenge status shows the new seed",
            )
            easy_input = hidden_input(page, "easy-widget", "easy_proof")
            check(
                easy_input is None or easy_input["value"] == "",
                "Easy New challenge has an empty proof input",
            )

            easy_route = route_for(page, easy_seed_after, "Easy", "braid")
            check(
                easy_route["dungeon"]["variant"] == "braid"
                and easy_route["dungeon"]["twist"] == "none",
                "Easy challenge generated with concrete braid variant and no twist",
            )
            check(
                len(easy_route["path"]) >= 8,
                "Easy route meets the minimum path length",
            )

            page.locator("#easy-widget .lsd-grid").focus()
            focused_cls = page.evaluate(
                """() => {
                  const host = document.getElementById('easy-widget');
                  const active = host.shadowRoot.activeElement;
                  return active ? active.className : '';
                }"""
            )
            check(
                "lsd-grid" in focused_cls,
                "Easy grid can be focused for arrow-key play",
            )
            key_map = {
                "left": "ArrowLeft",
                "right": "ArrowRight",
                "up": "ArrowUp",
                "down": "ArrowDown",
            }
            for direction in easy_route["path"]:
                page.keyboard.press(key_map[direction])

            check(
                page.locator("#easy-widget").get_attribute("data-status") == "complete",
                "Easy challenge completed via keyboard arrow keys",
            )
            easy_status_text = page.locator("#easy-status").text_content()
            check(
                easy_status_text
                == f"Easy callback received: challenge demo-easy-001, seed {easy_seed_after}, {len(easy_route['path'])} moves, variant braid.",
                "Easy callback updated visible page status with seed and moves",
            )
            easy_hidden = hidden_input(page, "easy-widget", "easy_proof")
            check(
                easy_hidden is not None
                and easy_hidden["parentIsHost"]
                and easy_hidden["rootIsDocument"],
                "Easy completion appends hidden easy_proof input to host light DOM",
            )
            check(
                easy_hidden["inForm"] is None,
                "Easy widget is outside the form so its proof input has no form owner",
            )
            easy_proof = decode_proof(easy_hidden["value"])
            check(easy_proof["v"] == 1, "Easy proof v is 1")
            check(easy_proof["kind"] == "lieshees-dungeon", "Easy proof kind matches")
            check(easy_proof["challenge_id"] == "demo-easy-001", "Easy proof echoes challenge id")
            check(easy_proof["seed"] == easy_seed_after, "Easy proof seed matches fresh seed")
            check(easy_proof["difficulty"] == "Easy", "Easy proof difficulty is Easy")
            check(easy_proof["variant"] == "braid", "Easy proof variant is braid")
            check(easy_proof["requested_variant"] == "braid", "Easy proof requested_variant is braid")
            check(easy_proof["twist"] == "none", "Easy proof twist is none")
            check(easy_proof["moves"] == easy_route["path"], "Easy proof records keyboard moves in order")
            check(easy_proof["client_proof_only"] is True, "Easy proof is marked client_proof_only")
            iso8601(easy_proof["completed_at"])

            capture_now = page.evaluate(
                """() => ({
                  complete: window.__embedTest.complete,
                  callback: window.__embedTest.callback,
                  easyCallback: window.__embedTest.easyCallback
                })"""
            )
            check(
                capture_now["complete"][-1] == easy_proof,
                "Easy complete event detail equals the Easy proof",
            )
            check(
                capture_now["easyCallback"][-1] == easy_proof,
                "Easy callback argument equals the Easy proof",
            )
            check(
                len(capture_now["complete"]) == 2
                and len(capture_now["easyCallback"]) == 1,
                "Standard and Easy completion channels stay separate",
            )
            check(
                len(capture_now["callback"]) == 1,
                "Easy completion does not call the Standard data-callback",
            )
            easy_legend = shadow_text(page, "easy-widget", ".lsd-legend")
            check(
                "Rune" not in easy_legend
                and "You (knight)" in easy_legend
                and "Exit" in easy_legend,
                "Easy legend has no rune entry",
            )

            # Alternative on an already completed Easy widget must not clear proof.
            easy_alt_before = len(get_capture(page, "alternative"))
            page.locator("#easy-widget .lsd-alt").click()
            check(
                len(get_capture(page, "alternative")) == easy_alt_before + 1,
                "alternative button still dispatches event on completed widget",
            )
            check(
                hidden_input(page, "easy-widget", "easy_proof")["value"] == easy_hidden["value"],
                "alternative action leaves completed proof input intact",
            )
            check(
                page.locator("#easy-widget").get_attribute("data-status") == "complete"
                and shadow_text(page, "easy-widget", ".lsd-status")
                == "Exit reached. Verification step complete.",
                "alternative action does not clear completed state or success text",
            )

            # ---------------------------------------------------------------
            # 6a. A widget hosted in a 280px-wide container stays inside it.
            # ---------------------------------------------------------------
            narrow = page.evaluate(
                """() => {
                  const wrap = document.createElement('div');
                  wrap.style.width = '280px';
                  const el = document.createElement('div');
                  el.id = 'narrow-widget';
                  el.setAttribute('data-difficulty', 'Standard');
                  el.setAttribute('data-seed', '4');
                  el.setAttribute('data-challenge-id', 'narrow-001');
                  wrap.appendChild(el);
                  document.body.appendChild(wrap);
                  window.LiesheesDungeonWidget.mount(el);
                  const hostRect = el.getBoundingClientRect();
                  const root = el.shadowRoot;
                  const offenders = Array.from(root.querySelectorAll('*'))
                    .filter((node) => {
                      const rect = node.getBoundingClientRect();
                      return rect.width > 0
                        && (rect.right > hostRect.right + 0.5 || rect.left < hostRect.left - 0.5);
                    })
                    .map((node) => node.className || node.tagName);
                  const smallButtons = Array.from(root.querySelectorAll('button'))
                    .map((button) => button.getBoundingClientRect())
                    .filter((rect) => rect.width < 44 || rect.height < 44).length;
                  const gridRect = root.querySelector('.lsd-grid').getBoundingClientRect();
                  const result = {
                    hostWidth: hostRect.width,
                    hostLeft: hostRect.left,
                    hostRight: hostRect.right,
                    gridLeft: gridRect.left,
                    gridRight: gridRect.right,
                    cells: root.querySelectorAll('.lsd-cell').length,
                    offenders,
                    smallButtons
                  };
                  wrap.remove();
                  return result;
                }"""
            )
            check(
                abs(narrow["hostWidth"] - 280) < 0.5,
                "test host container is 280px wide",
            )
            check(
                narrow["offenders"] == [],
                "280px host: no shadow DOM element overflows the host container",
            )
            check(
                narrow["gridLeft"] >= narrow["hostLeft"] - 0.5
                and narrow["gridRight"] <= narrow["hostRight"] + 0.5
                and narrow["cells"] == 135,
                "280px host: Standard 15-column grid fits inside the container",
            )
            check(
                narrow["smallButtons"] == 0,
                "280px host: touch buttons remain at least 44x44",
            )

            # ---------------------------------------------------------------
            # 6b. Dynamically mounted widget with a Unicode challenge id proves
            #     UTF-8 safe base64url encoding end to end.
            # ---------------------------------------------------------------
            unicode_challenge = "demo-\u00fc\u00f1\u00efcode-\u2713-001"
            unicode_cells = page.evaluate(
                """(challengeId) => {
                  const el = document.createElement('div');
                  el.id = 'unicode-widget';
                  el.setAttribute('data-difficulty', 'Easy');
                  el.setAttribute('data-variant', 'braid');
                  el.setAttribute('data-seed', '12345');
                  el.setAttribute('data-challenge-id', challengeId);
                  el.setAttribute('data-name', 'unicode_proof');
                  document.body.appendChild(el);
                  window.LiesheesDungeonWidget.mount(el);
                  const root = el.shadowRoot;
                  return root ? {
                    cells: root.querySelectorAll('.lsd-cell').length,
                    meta: root.querySelector('.lsd-meta').textContent
                  } : null;
                }""",
                unicode_challenge,
            )
            check(
                unicode_cells is not None
                and unicode_cells["cells"] == 77
                and unicode_cells["meta"] == "Easy \u00b7 Braided tunnels \u00b7 Seed 12345",
                "explicit mount renders a fresh dynamic valid widget",
            )
            unicode_route = route_for(page, 12345, "Easy", "braid")
            for direction in unicode_route["path"]:
                page.locator(f"#unicode-widget .lsd-move-{direction}").click()
            unicode_hidden = hidden_input(page, "unicode-widget", "unicode_proof")
            check(
                unicode_hidden is not None and unicode_hidden["value"] != "",
                "dynamic Unicode widget completes and fills its hidden proof input",
            )
            unicode_encoded = unicode_hidden["value"]
            check(
                bool(re.fullmatch(r"[A-Za-z0-9_-]+", unicode_encoded)),
                "Unicode proof is base64url without padding or +/",
            )
            unicode_proof = decode_proof(unicode_encoded)
            check(
                unicode_proof["challenge_id"] == unicode_challenge,
                "UTF-8 challenge_id round-trips through the base64url proof",
            )
            check(
                unicode_proof["seed"] == 12345
                and unicode_proof["difficulty"] == "Easy"
                and unicode_proof["variant"] == "braid"
                and unicode_proof["moves"] == unicode_route["path"],
                "dynamic Unicode widget proof keeps seed, difficulty, variant, and moves",
            )
            check(
                page.locator("#unicode-widget").get_attribute("data-status") == "complete",
                "dynamic Unicode widget sets host data-status=complete",
            )

            # ---------------------------------------------------------------
            # 7. Invalid configuration renders accessible error and dispatches error
            # ---------------------------------------------------------------
            invalid_results = page.evaluate(
                """() => {
                  const cases = [
                    { id: 'bad-diff', attrs: { 'data-difficulty': 'Impossible' }, expect: 'data-difficulty' },
                    { id: 'bad-variant', attrs: { 'data-difficulty': 'Easy', 'data-variant': 'does-not-exist' }, expect: 'data-variant' },
                    { id: 'bad-seed', attrs: { 'data-difficulty': 'Easy', 'data-seed': 'abc' }, expect: 'data-seed' }
                  ];
                  const results = [];
                  for (const testCase of cases) {
                    const el = document.createElement('div');
                    el.id = testCase.id;
                    el.setAttribute('data-challenge-id', testCase.id + '-cid');
                    for (const key of Object.keys(testCase.attrs)) {
                      el.setAttribute(key, testCase.attrs[key]);
                    }
                    document.body.appendChild(el);
                    const instance = window.LiesheesDungeonWidget.mount(el);
                    const root = el.shadowRoot;
                    const alert = root && root.querySelector('[role="alert"]');
                    const again = window.LiesheesDungeonWidget.mount(el);
                    results.push({
                      id: testCase.id,
                      expect: testCase.expect,
                      hasShadow: !!root,
                      alertText: alert ? alert.textContent.replace(/\\s+/g, ' ').trim() : null,
                      title: root && root.querySelector('.lsd-title') ? root.querySelector('.lsd-title').textContent : null,
                      hostStatus: el.getAttribute('data-status'),
                      cardCount: root ? root.querySelectorAll('.lsd-card').length : 0,
                      sameInstance: again === instance
                    });
                  }
                  return results;
                }"""
            )
            for item in invalid_results:
                check(item["hasShadow"], f"invalid {item['id']} still renders a Shadow DOM error card")
                check(
                    item["title"] == "Verification unavailable"
                    and item["alertText"] is not None
                    and "Invalid challenge configuration" in item["alertText"]
                    and item["expect"] in item["alertText"],
                    f"invalid {item['id']} renders an accessible error naming {item['expect']}",
                )
                check(
                    item["hostStatus"] == "error",
                    f"invalid {item['id']} sets host data-status to error",
                )
                check(
                    item["sameInstance"] and item["cardCount"] == 1,
                    f"invalid {item['id']} mount is idempotent and does not duplicate error card",
                )
            error_events = get_capture(page, "error")
            check(
                len(error_events) == 3
                and all(item["code"] == "invalid_config" for item in error_events),
                "invalid configurations dispatch three lieshees:dungeon-error events",
            )
            check(
                [item["challenge_id"] for item in error_events]
                == ["bad-diff-cid", "bad-variant-cid", "bad-seed-cid"],
                "invalid config error details echo challenge_id",
            )
            script_count = page.evaluate(
                "() => document.querySelectorAll('script[src*=\"/assets/js/dungeon.js\"]').length"
            )
            check(
                script_count == 1,
                "dynamic mounts reuse the single loaded generator script",
            )

            page.set_viewport_size({"width": 320, "height": 844})
            page.reload(wait_until="load")
            wait_mounted(page, "std-widget")
            wait_mounted(page, "easy-widget")
            verify_geometry_at_mobile(page)
            check(page_errors == [], "no uncaught page errors after desktop interactions and mobile reload")
            check(console_errors == [], "no console errors after desktop interactions and mobile reload")
            page.close()

            # ---------------------------------------------------------------
            # 8. Generator load failure -> accessible error + error events
            # ---------------------------------------------------------------
            fail_page = browser.new_page(viewport={"width": 1000, "height": 800})
            fail_page.add_init_script(
                """window.__embedLoadErrors = [];
                document.addEventListener('lieshees:dungeon-error', (event) => {
                  window.__embedLoadErrors.push({
                    code: event.detail.code,
                    message: event.detail.message,
                    challenge_id: event.detail.challenge_id,
                    target: event.target && event.target.id
                  });
                });"""
            )
            fail_page.route("**/assets/js/dungeon.js", lambda route: route.abort())
            fail_page.goto(BASE + "/embed-example.html", wait_until="load")
            fail_page.wait_for_function(
                """() => {
                  const host = document.getElementById('std-widget');
                  return !!(host && host.shadowRoot && host.shadowRoot.querySelector('.lsd-card-error'));
                }"""
            )
            fail_info = fail_page.evaluate(
                """() => {
                  const std = document.getElementById('std-widget');
                  const easy = document.getElementById('easy-widget');
                  const dyn = document.createElement('div');
                  dyn.id = 'fail-dyn';
                  dyn.setAttribute('data-difficulty', 'Easy');
                  dyn.setAttribute('data-challenge-id', 'fail-dyn-cid');
                  document.body.appendChild(dyn);
                  window.LiesheesDungeonWidget.mount(dyn);
                  return {
                    stdAlert: std.shadowRoot.querySelector('[role="alert"]')
                      ? std.shadowRoot.querySelector('[role="alert"]').textContent.replace(/\\s+/g, ' ').trim()
                      : null,
                    stdStatus: std.getAttribute('data-status'),
                    easyAlert: !!(easy.shadowRoot && easy.shadowRoot.querySelector('.lsd-card-error')),
                    easyStatus: easy.getAttribute('data-status'),
                    dynAlert: !!dyn.shadowRoot.querySelector('.lsd-card-error'),
                    dynStatus: dyn.getAttribute('data-status'),
                    errors: window.__embedLoadErrors,
                    generatorScripts: document.querySelectorAll('script[src*="/assets/js/dungeon.js"]').length
                  };
                }"""
            )
            check(
                fail_info["stdAlert"] is not None
                and "Verification unavailable" in fail_info["stdAlert"]
                and "generator could not be loaded" in fail_info["stdAlert"],
                "generator load failure renders accessible error card",
            )
            check(
                fail_info["stdStatus"] == "error"
                and fail_info["easyAlert"]
                and fail_info["easyStatus"] == "error",
                "generator load failure marks both auto-mounted widgets as error",
            )
            check(
                fail_info["dynAlert"] and fail_info["dynStatus"] == "error",
                "mounted widget after generator failure also renders the error state",
            )
            error_codes = [item["code"] for item in fail_info["errors"]]
            error_targets = [item["target"] for item in fail_info["errors"]]
            check(
                error_codes == ["generator_load_failed"] * 3,
                "generator load failure dispatches lieshees:dungeon-error for each widget",
            )
            check(
                error_targets == ["std-widget", "easy-widget", "fail-dyn"],
                "generator load error events identify each host element",
            )
            check(
                fail_info["errors"][0]["challenge_id"] == "demo-standard-001"
                and fail_info["errors"][2]["challenge_id"] == "fail-dyn-cid",
                "generator load error details echo challenge_id",
            )
            check(
                fail_info["generatorScripts"] == 1,
                "generator load is attempted once despite multiple widgets",
            )
            fail_page.close()

            # ---------------------------------------------------------------
            # 9. CSP nonce propagation + async generator script element
            # ---------------------------------------------------------------
            nonce_page = browser.new_page(viewport={"width": 1000, "height": 800})
            nonce_console_errors = []
            nonce_page.on(
                "console",
                lambda msg: nonce_console_errors.append(msg.text)
                if msg.type == "error"
                else None,
            )
            nonce_html = f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><link rel="icon" href="data:,">
<script src="{BASE}/assets/embed/lieshees-dungeon.js" nonce="test-nonce-123" async></script>
</head><body>
<div id="nonce-widget" data-lieshees-dungeon data-difficulty="Easy" data-seed="12345" data-variant="auto" data-challenge-id="nonce-001"></div>
</body></html>"""
            nonce_page.route(
                "**/nonce-test.html",
                lambda route: route.fulfill(
                    status=200, content_type="text/html", body=nonce_html
                ),
            )
            nonce_page.goto(BASE + "/nonce-test.html", wait_until="load")
            wait_mounted(nonce_page, "nonce-widget")
            nonce_info = nonce_page.evaluate(
                """() => {
                  const widgetScript = document.querySelector('script[src*="/assets/embed/lieshees-dungeon.js"]');
                  const generatorScript = document.querySelector('script[src*="/assets/js/dungeon.js"]');
                  const host = document.getElementById('nonce-widget');
                  const root = host.shadowRoot;
                  return {
                    widgetNonce: widgetScript && widgetScript.nonce,
                    widgetNonceAttr: widgetScript && widgetScript.getAttribute('nonce'),
                    generatorExists: !!generatorScript,
                    generatorSrc: generatorScript && generatorScript.src,
                    generatorNonce: generatorScript && generatorScript.nonce,
                    generatorNonceAttr: generatorScript && generatorScript.getAttribute('nonce'),
                    generatorAsync: generatorScript && generatorScript.async,
                    generatorLoaded: !!(window.LiesheesDungeon && window.LiesheesDungeon.create),
                    meta: root && root.querySelector('.lsd-meta').textContent,
                    cells: root && root.querySelectorAll('.lsd-cell').length
                  };
                }"""
            )
            check(
                nonce_info["widgetNonce"] == "test-nonce-123",
                "nonce test script exposes its CSP nonce",
            )
            check(
                nonce_info["generatorExists"]
                and nonce_info["generatorSrc"] == BASE + "/assets/js/dungeon.js",
                "generator is dynamically injected from the sibling URL",
            )
            check(
                nonce_info["generatorNonce"] == "test-nonce-123"
                and nonce_info["generatorNonceAttr"] == "test-nonce-123",
                "dynamic generator script copies the widget script CSP nonce",
            )
            check(
                nonce_info["generatorAsync"] is True,
                "dynamic generator script preserves async loading",
            )
            check(
                nonce_info["generatorLoaded"]
                and nonce_info["meta"]
                == "Easy \u00b7 Room network \u00b7 Seed 12345"
                and nonce_info["cells"] == 77,
                "widget mounts correctly when its script tag has a CSP nonce",
            )
            check(
                nonce_console_errors == [],
                "no console errors on the nonce test page",
            )
            nonce_page.close()

            # ---------------------------------------------------------------
            # 10. Reduced motion
            # ---------------------------------------------------------------
            rm_context = browser.new_context(
                reduced_motion="reduce", viewport={"width": 390, "height": 844}
            )
            rm_page = rm_context.new_page()
            rm_page.goto(BASE + "/embed-example.html", wait_until="load")
            wait_mounted(rm_page, "std-widget")
            rm_info = rm_page.evaluate(
                """() => {
                  const root = document.getElementById('std-widget').shadowRoot;
                  const btn = root.querySelector('.lsd-btn');
                  const move = root.querySelector('.lsd-move');
                  const grid = root.querySelector('.lsd-grid');
                  const btnStyle = getComputedStyle(btn);
                  const moveStyle = getComputedStyle(move);
                  const gridStyle = getComputedStyle(grid);
                  return {
                    matches: matchMedia('(prefers-reduced-motion: reduce)').matches,
                    btnTransition: btnStyle.transitionDuration,
                    btnAnimation: btnStyle.animationName,
                    moveTransition: moveStyle.transitionDuration,
                    moveAnimation: moveStyle.animationName,
                    gridAnimation: gridStyle.animationName
                  };
                }"""
            )
            check(rm_info["matches"] is True, "emulated prefers-reduced-motion: reduce is active")
            check(
                rm_info["btnTransition"] in ("0s", "")
                and rm_info["moveTransition"] in ("0s", "")
                and rm_info["btnAnimation"] == "none"
                and rm_info["moveAnimation"] == "none"
                and rm_info["gridAnimation"] == "none",
                "reduced-motion mode leaves no button/grid animations or transitions",
            )
            rm_context.close()

            browser.close()
    finally:
        server.shutdown()
        server.server_close()

    print(f"\nAll {CHECKS} checks passed.")


if __name__ == "__main__":
    try:
        main()
    except AssertionError as exc:
        print(exc, file=sys.stderr)
        raise SystemExit(1)
