/*!
 * Lieshees Dungeon embed widget v1.0.0
 *
 * A dependency-free script-tag widget that renders a dynamic procedural
 * "dungeon" challenge inline on any client website (captcha-style). It reuses
 * the existing generator at ../js/dungeon.js (relative to this script's URL),
 * loading it dynamically when window.LiesheesDungeon is not already present.
 *
 * Markup contract
 * ---------------
 *   <div data-lieshees-dungeon
 *        data-difficulty="Standard"          <!-- Easy | Standard, default Easy -->
 *        data-variant="auto"                 <!-- auto or concrete variant id -->
 *        data-seed="12345"                   <!-- optional uint32; pins the seed -->
 *        data-challenge-id="challenge-123"   <!-- optional opaque id echoed in proof -->
 *        data-name="lieshees_challenge"      <!-- optional hidden input name -->
 *        data-callback="onLiesheesDungeon"   <!-- optional global callback -->
 *        data-alternative-callback="onAlt">  <!-- optional global callback -->
 *   </div>
 *   <script src="https://YOUR-APP/assets/embed/lieshees-dungeon.js" async></script>
 *
 * - Every [data-lieshees-dungeon] is auto-mounted on DOMContentLoaded (or
 *   immediately when the DOM is already ready). Mounting is idempotent.
 * - Public API: window.LiesheesDungeonWidget = { mount(el), reset(el), version }.
 *   mount(el) attaches a widget to an element (including dynamically inserted
 *   ones); reset(el) restarts the current layout in place and returns a boolean.
 * - data-seed pins the seed: Restart position and New challenge keep it. Without
 *   data-seed, New challenge draws a fresh CSPRNG uint32 seed.
 * - Event names (CustomEvent, bubbles + composed, dispatched on the host):
 *     lieshees:dungeon-complete     detail = proof object
 *     lieshees:dungeon-reset        detail = { challenge_id, seed }
 *     lieshees:dungeon-alternative  detail = { challenge_id, seed }
 *     lieshees:dungeon-error        detail = { code, message, challenge_id }
 * - On completion the host gets data-status="complete" and, when data-name is
 *   set, a hidden <input type="hidden" name="..."> is appended to the host's
 *   light DOM with a base64url-encoded (UTF-8, unpadded) proof JSON value so a
 *   surrounding <form> picks it up via FormData. Reset/New challenge clear it.
 * - The "Use another verification method" button dispatches
 *   lieshees:dungeon-alternative and calls data-alternative-callback if it
 *   resolves to a function. It never fakes completion.
 *
 * IMPORTANT: this widget produces a CLIENT-SIDE DEMO PROOF only. It is not a
 * server-verified captcha token: no server challenge endpoint/validation exists
 * yet. client_proof_only is true in the proof payload.
 */
(function () {
  "use strict";

  var VERSION = "1.0.0";
  var DEFAULT_LOAD_ERROR =
    "The dungeon generator could not be loaded. Check your connection and reload the page.";
  var DEFAULT_GENERATOR_ERROR =
    "The challenge could not be created. Reload the page to try again.";

  /* ------------------------------------------------------------------ *
   * Script URL / CSP nonce capture
   * ------------------------------------------------------------------ */

  var CURRENT_SCRIPT = document.currentScript || null;
  if (!CURRENT_SCRIPT) {
    // Fallback for unusual injection setups where currentScript is unavailable.
    var allScripts = document.getElementsByTagName("script");
    for (var si = allScripts.length - 1; si >= 0; si--) {
      var candidate = allScripts[si];
      if (
        candidate.src &&
        /(?:^|\/)lieshees-dungeon(?:\.min)?\.js(?:[?#]|$)/.test(candidate.src)
      ) {
        CURRENT_SCRIPT = candidate;
        break;
      }
    }
  }

  var SCRIPT_SRC =
    CURRENT_SCRIPT && CURRENT_SCRIPT.src ? String(CURRENT_SCRIPT.src) : "";
  var SCRIPT_NONCE = "";
  if (CURRENT_SCRIPT) {
    SCRIPT_NONCE =
      CURRENT_SCRIPT.nonce ||
      CURRENT_SCRIPT.getAttribute("nonce") ||
      "";
  }
  if (!SCRIPT_NONCE) {
    // Some browsers hide the nonce property on the script; reuse a page nonce
    // if one is visible so the dynamically injected generator script is allowed.
    var nonced = document.querySelector("script[nonce]");
    if (nonced) {
      SCRIPT_NONCE = nonced.nonce || nonced.getAttribute("nonce") || "";
    }
  }

  function resolveGeneratorUrl() {
    try {
      if (SCRIPT_SRC) {
        return new URL("../js/dungeon.js", SCRIPT_SRC).href;
      }
    } catch (err) {
      // Fall through to the document-based fallback.
    }
    try {
      return new URL("assets/js/dungeon.js", document.baseURI).href;
    } catch (err2) {
      return "";
    }
  }

  var GENERATOR_URL = resolveGeneratorUrl();

  /* ------------------------------------------------------------------ *
   * Small helpers
   * ------------------------------------------------------------------ */

  function makeEl(tagName, className, text) {
    var node = document.createElement(tagName);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function dispatchCustom(target, type, detail) {
    var event;
    try {
      event = new CustomEvent(type, {
        detail: detail,
        bubbles: true,
        composed: true,
      });
    } catch (err) {
      event = document.createEvent("CustomEvent");
      event.initCustomEvent(type, true, true, detail);
    }
    try {
      target.dispatchEvent(event);
    } catch (err2) {
      // Dispatching must never abort the widget flow.
    }
  }

  // Resolve a global function name (optionally dotted, e.g. "MyApp.onDone")
  // without eval. Returns { fn, thisArg } or null.
  function resolveGlobalFunction(name) {
    if (!name) return null;
    var parts = String(name).split(".");
    var parent = window;
    var value = window;
    for (var i = 0; i < parts.length; i++) {
      if (!parts[i] || value === null || value === undefined) return null;
      parent = value;
      try {
        value = value[parts[i]];
      } catch (err) {
        return null;
      }
    }
    if (typeof value !== "function") return null;
    return { fn: value, thisArg: parent };
  }

  function callGlobalCallback(name, detail) {
    if (!name) return false;
    var resolved = resolveGlobalFunction(name);
    if (!resolved) return false;
    try {
      resolved.fn.call(resolved.thisArg, detail);
      return true;
    } catch (err) {
      try {
        if (window.console && typeof window.console.error === "function") {
          window.console.error(
            "LiesheesDungeonWidget: callback failed:",
            err,
          );
        }
      } catch (err2) {
        // Ignore console failures.
      }
      return false;
    }
  }

  function isUsableGenerator(generator) {
    return (
      !!generator &&
      typeof generator.create === "function" &&
      typeof generator.begin === "function" &&
      typeof generator.step === "function" &&
      Array.isArray(generator.variants)
    );
  }

  function getUsableGenerator() {
    var g;
    try {
      g = window.LiesheesDungeon;
    } catch (err) {
      g = null;
    }
    return isUsableGenerator(g) ? g : null;
  }

  function randomSeed(previous) {
    for (var attempt = 0; attempt < 4; attempt++) {
      var seed = null;
      try {
        var cryptoObj = window.crypto || window.msCrypto;
        if (cryptoObj && typeof cryptoObj.getRandomValues === "function") {
          var buffer = new Uint32Array(1);
          cryptoObj.getRandomValues(buffer);
          seed = buffer[0] >>> 0;
        }
      } catch (err) {
        seed = null;
      }
      if (seed === null) {
        seed =
          (Date.now() ^ Math.floor(Math.random() * 0x100000000)) >>> 0;
      }
      if (previous === undefined || seed !== previous) return seed;
    }
    return ((previous || 0) + 1) >>> 0;
  }

  function utf8Bytes(text) {
    if (typeof TextEncoder !== "undefined") {
      return new TextEncoder().encode(text);
    }
    var encoded = unescape(encodeURIComponent(text));
    var bytes = new Uint8Array(encoded.length);
    for (var i = 0; i < encoded.length; i++) {
      bytes[i] = encoded.charCodeAt(i) & 0xff;
    }
    return bytes;
  }

  function base64UrlEncode(text) {
    var bytes = utf8Bytes(String(text));
    var binary = "";
    var chunk = 0x8000;
    for (var i = 0; i < bytes.length; i += chunk) {
      var slice = bytes.subarray(i, Math.min(i + chunk, bytes.length));
      binary += String.fromCharCode.apply(null, slice);
    }
    var base64 = btoa(binary);
    return base64
      .replace(/\+/g, "-")
      .replace(/\//g, "_")
      .replace(/=+$/g, "");
  }

  /* ------------------------------------------------------------------ *
   * Generator loading (sibling ../js/dungeon.js)
   * ------------------------------------------------------------------ */

  var generatorState = "idle"; // idle | loading | ready | failed
  var generatorError = "";
  var pendingInstances = [];

  function flushPending(generator, error) {
    var queue = pendingInstances;
    pendingInstances = [];
    for (var i = 0; i < queue.length; i++) {
      var inst = queue[i];
      if (!inst || inst.state !== "loading") continue;
      if (generator) {
        hydrate(inst, generator);
      } else {
        failInstance(
          inst,
          "generator_load_failed",
          error || DEFAULT_LOAD_ERROR,
        );
      }
    }
  }

  function requestGenerator() {
    if (
      generatorState === "loading" ||
      generatorState === "ready" ||
      generatorState === "failed"
    ) {
      return;
    }

    var existing = getUsableGenerator();
    if (existing) {
      generatorState = "ready";
      generatorError = "";
      flushPending(existing, null);
      return;
    }

    if (!GENERATOR_URL) {
      generatorState = "failed";
      generatorError = DEFAULT_LOAD_ERROR;
      flushPending(null, generatorError);
      return;
    }

    generatorState = "loading";
    generatorError = "";

    var script = document.createElement("script");
    script.src = GENERATOR_URL;
    script.async = true;
    if (SCRIPT_NONCE) {
      script.nonce = SCRIPT_NONCE;
      script.setAttribute("nonce", SCRIPT_NONCE);
    }
    script.onload = function () {
      var generator = getUsableGenerator();
      if (generator) {
        generatorState = "ready";
        generatorError = "";
        flushPending(generator, null);
      } else {
        generatorState = "failed";
        generatorError =
          "The dungeon generator loaded but did not expose a compatible API.";
        flushPending(null, generatorError);
      }
    };
    script.onerror = function () {
      generatorState = "failed";
      generatorError = DEFAULT_LOAD_ERROR;
      flushPending(null, generatorError);
    };

    try {
      var parent = document.head || document.documentElement || document.body;
      if (!parent) {
        generatorState = "failed";
        generatorError = DEFAULT_LOAD_ERROR;
        flushPending(null, generatorError);
        return;
      }
      parent.appendChild(script);
    } catch (err) {
      generatorState = "failed";
      generatorError = DEFAULT_LOAD_ERROR;
      flushPending(null, generatorError);
    }
  }

  /* ------------------------------------------------------------------ *
   * Configuration parsing / validation
   * ------------------------------------------------------------------ */

  function readConfig(host, generator) {
    var difficultyAttr = host.getAttribute("data-difficulty");
    var difficulty = "Easy";
    if (difficultyAttr !== null && String(difficultyAttr).trim() !== "") {
      var normalizedDifficulty = String(difficultyAttr).trim().toLowerCase();
      if (normalizedDifficulty === "easy") {
        difficulty = "Easy";
      } else if (normalizedDifficulty === "standard") {
        difficulty = "Standard";
      } else {
        return { error: "data-difficulty must be Easy or Standard." };
      }
    }

    var variant = "auto";
    var variantAttr = host.getAttribute("data-variant");
    if (variantAttr !== null && String(variantAttr).trim() !== "") {
      var requested = String(variantAttr).trim();
      var variants = generator && generator.variants ? generator.variants : [];
      var known = false;
      for (var i = 0; i < variants.length; i++) {
        if (variants[i] && variants[i].id === requested) {
          known = true;
          break;
        }
      }
      if (!known) {
        return {
          error: 'data-variant must be "auto" or a supported variant id.',
        };
      }
      variant = requested;
    }

    var pinnedSeed = null;
    var seedAttr = host.getAttribute("data-seed");
    if (seedAttr !== null && String(seedAttr).trim() !== "") {
      var rawSeed = String(seedAttr).trim();
      if (!/^\d+$/.test(rawSeed)) {
        return { error: "data-seed must be an unsigned 32-bit integer." };
      }
      var numericSeed = Number(rawSeed);
      if (
        !isFinite(numericSeed) ||
        Math.floor(numericSeed) !== numericSeed ||
        numericSeed < 0 ||
        numericSeed > 4294967295
      ) {
        return { error: "data-seed must be an unsigned 32-bit integer." };
      }
      pinnedSeed = numericSeed >>> 0;
    }

    var challengeId = host.hasAttribute("data-challenge-id")
      ? host.getAttribute("data-challenge-id")
      : null;

    var nameAttr = host.getAttribute("data-name");
    var name =
      nameAttr && String(nameAttr).trim() !== "" ? String(nameAttr) : null;

    var callback = host.getAttribute("data-callback");
    callback = callback && String(callback).trim() !== "" ? String(callback).trim() : "";

    var alternativeCallback = host.getAttribute("data-alternative-callback");
    alternativeCallback =
      alternativeCallback && String(alternativeCallback).trim() !== ""
        ? String(alternativeCallback).trim()
        : "";

    return {
      difficulty: difficulty,
      variant: variant,
      pinnedSeed: pinnedSeed,
      challengeId: challengeId,
      name: name,
      callback: callback,
      alternativeCallback: alternativeCallback,
      error: null,
    };
  }

  /* ------------------------------------------------------------------ *
   * Shadow DOM styles
   * ------------------------------------------------------------------ */

  var CSS = `
:host {
  display: block;
  max-width: 100%;
  margin: 0;
  padding: 0;
  color-scheme: light;
  font-family: ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  font-size: 15px;
  line-height: 1.45;
  text-align: left;
  -webkit-text-size-adjust: 100%;
}
*, *::before, *::after { box-sizing: border-box; }
.lsd-card {
  width: 100%;
  max-width: 560px;
  min-width: 0;
  margin: 0 auto;
  padding: clamp(12px, 3vw, 20px);
  background: #F3F3EE;
  color: #18211D;
  border: 1px solid #D9DFD8;
  border-radius: 14px;
  box-shadow: 0 1px 0 rgba(24, 33, 29, 0.05);
  overflow-wrap: anywhere;
}
.lsd-title {
  margin: 0 0 4px;
  font-size: clamp(18px, 2.4vw, 22px);
  font-weight: 700;
  line-height: 1.2;
  letter-spacing: -0.01em;
  color: #18211D;
}
.lsd-lede {
  margin: 0;
  font-size: 14px;
  color: #18211D;
  opacity: 0.86;
}
.lsd-meta {
  margin: 10px 0 0;
  font-size: 12px;
  font-weight: 600;
  line-height: 1.4;
  color: #18211D;
  opacity: 0.82;
}
.lsd-legend {
  list-style: none;
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  margin: 10px 0 0;
  padding: 0;
  font-size: 12px;
  line-height: 1.35;
  color: #18211D;
}
.lsd-legend li {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.lsd-symbol {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 20px;
  height: 20px;
  border: 1px solid #D9DFD8;
  border-radius: 5px;
  background: #FFFFFF;
  color: #18211D;
  font-size: 13px;
  font-weight: 700;
  line-height: 1;
}
.lsd-symbol-knight { background: #C9ED8A; border-color: #18211D; }
.lsd-symbol-exit { background: #176947; border-color: #176947; color: #FFFFFF; }
.lsd-symbol-rune { background: #C9ED8A; border-color: #18211D; border-style: dashed; }
.lsd-board {
  container-type: inline-size;
  width: 100%;
  min-width: 0;
  margin: 12px 0 0;
}
.lsd-grid {
  --cols: 11;
  display: grid;
  grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
  gap: clamp(1px, 0.7cqw, 4px);
  width: 100%;
  min-width: 0;
  padding: clamp(4px, 1.6cqw, 8px);
  background: #18211D;
  border: 2px solid #18211D;
  border-radius: 10px;
  outline: none;
}
.lsd-grid:focus-visible {
  outline: 3px solid #18211D;
  outline-offset: 3px;
}
.lsd-cell {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 0;
  aspect-ratio: 1 / 1;
  padding: 0;
  border: 1px solid #D9DFD8;
  border-radius: clamp(2px, 1cqw, 5px);
  background: #FFFFFF;
  color: #18211D;
  font-size: 18px;
  font-size: clamp(9px, 4.8cqw, 19px);
  font-weight: 700;
  line-height: 1;
  user-select: none;
  -webkit-user-select: none;
}
.lsd-grid.lsd-cols-standard .lsd-cell {
  font-size: clamp(9px, 3.8cqw, 17px);
}
.lsd-cell.lsd-wall {
  background: #18211D;
  border-color: #18211D;
  color: #18211D;
}
.lsd-cell.lsd-exit {
  background: #176947;
  border-color: #176947;
  color: #FFFFFF;
}
.lsd-cell.lsd-rune {
  background: #C9ED8A;
  border-color: #18211D;
  border-style: dashed;
  color: #18211D;
}
.lsd-cell.lsd-player {
  background: #C9ED8A;
  border-color: #18211D;
  color: #18211D;
  box-shadow: inset 0 0 0 1px #18211D;
}
.lsd-cell.lsd-player.lsd-exit {
  background: #176947;
  border-color: #176947;
  color: #FFFFFF;
  box-shadow: inset 0 0 0 2px #C9ED8A;
}
.lsd-status {
  margin: 12px 0 0;
  padding: 9px 11px;
  min-height: 40px;
  background: #FFFFFF;
  border: 1px solid #D9DFD8;
  border-radius: 9px;
  color: #18211D;
  font-size: 13px;
  font-weight: 600;
  line-height: 1.35;
}
.lsd-status.lsd-status-success {
  background: #C9ED8A;
  border-color: #176947;
  color: #18211D;
}
.lsd-controls {
  margin: 12px 0 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.lsd-pad {
  display: grid;
  grid-template-columns: repeat(3, 44px);
  grid-template-rows: repeat(2, 44px);
  gap: 6px;
  align-self: center;
}
.lsd-move {
  width: 44px;
  height: 44px;
  min-width: 44px;
  min-height: 44px;
  padding: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid #18211D;
  border-radius: 10px;
  background: #FFFFFF;
  color: #18211D;
  font-family: inherit;
  font-size: 20px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
  touch-action: manipulation;
}
.lsd-move:hover { background: #C9ED8A; }
.lsd-move-up { grid-column: 2; grid-row: 1; }
.lsd-move-left { grid-column: 1; grid-row: 2; }
.lsd-move-down { grid-column: 2; grid-row: 2; }
.lsd-move-right { grid-column: 3; grid-row: 2; }
.lsd-btn {
  min-height: 44px;
  padding: 10px 14px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid #18211D;
  border-radius: 10px;
  background: #FFFFFF;
  color: #18211D;
  font-family: inherit;
  font-size: 13px;
  font-weight: 600;
  line-height: 1.25;
  text-align: center;
  cursor: pointer;
  touch-action: manipulation;
}
.lsd-btn:hover { background: #C9ED8A; }
.lsd-btn.lsd-btn-primary {
  background: #176947;
  border-color: #176947;
  color: #FFFFFF;
}
.lsd-btn.lsd-btn-primary:hover {
  background: #18211D;
  border-color: #18211D;
  color: #FFFFFF;
}
.lsd-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}
.lsd-actions .lsd-btn {
  flex: 1 1 132px;
  min-width: 0;
}
.lsd-actions .lsd-alt { flex-basis: 100%; }
.lsd-move:focus-visible,
.lsd-btn:focus-visible,
.lsd-grid:focus-visible {
  outline: 3px solid #18211D;
  outline-offset: 2px;
}
.lsd-hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.4;
  color: #18211D;
  opacity: 0.78;
}
.lsd-loading {
  display: flex;
  align-items: center;
  min-height: 80px;
}
.lsd-loading-text {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  color: #18211D;
}
.lsd-card-error {
  border: 2px solid #18211D;
}
.lsd-error-message {
  margin: 8px 0 0;
  font-size: 14px;
  color: #18211D;
}
.lsd-error-ref {
  margin: 8px 0 0;
  font-size: 12px;
  font-weight: 600;
  color: #18211D;
  opacity: 0.78;
}
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after {
    animation: none !important;
    transition: none !important;
    scroll-behavior: auto !important;
  }
}
`;

  /* ------------------------------------------------------------------ *
   * Instance map / shell rendering
   * ------------------------------------------------------------------ */

  var instances = new WeakMap();

  function attachShadow(host) {
    if (host.shadowRoot) return host.shadowRoot;
    try {
      return host.attachShadow({ mode: "open" });
    } catch (err) {
      return null;
    }
  }

  function resetShadow(inst) {
    var shadow = attachShadow(inst.el);
    if (!shadow) return null;
    while (shadow.firstChild) shadow.removeChild(shadow.firstChild);
    var style = document.createElement("style");
    style.textContent = CSS;
    shadow.appendChild(style);
    return shadow;
  }

  function renderLoading(inst) {
    var shadow = resetShadow(inst);
    if (!shadow) return;
    try {
      inst.el.setAttribute("aria-busy", "true");
    } catch (err) {}
    var card = makeEl("div", "lsd-card lsd-loading");
    card.setAttribute("role", "status");
    card.setAttribute("aria-live", "polite");
    card.appendChild(
      makeEl("p", "lsd-loading-text", "Loading verification challenge..."),
    );
    shadow.appendChild(card);
  }

  function getChallengeId(host) {
    try {
      return host.hasAttribute("data-challenge-id")
        ? host.getAttribute("data-challenge-id")
        : null;
    } catch (err) {
      return null;
    }
  }

  function failInstance(inst, code, message) {
    if (!inst || inst.state === "error") return;
    clearCompletion(inst);
    inst.state = "error";
    var host = inst.el;
    try {
      host.removeAttribute("aria-busy");
    } catch (err) {}
    try {
      host.dataset.status = "error";
    } catch (err2) {}

    var shadow = resetShadow(inst);
    if (shadow) {
      var card = makeEl("div", "lsd-card lsd-card-error");
      card.setAttribute("role", "alert");
      card.appendChild(makeEl("h2", "lsd-title", "Verification unavailable"));
      card.appendChild(makeEl("p", "lsd-error-message", message));
      card.appendChild(
        makeEl("p", "lsd-error-ref", "Reference: " + code),
      );
      shadow.appendChild(card);
    } else {
      // Extremely defensive fallback: never leave the host blank.
      try {
        host.textContent = message;
      } catch (err3) {}
    }

    dispatchCustom(host, "lieshees:dungeon-error", {
      code: code,
      message: message,
      challenge_id: getChallengeId(host),
    });
  }

  /* ------------------------------------------------------------------ *
   * Build and update the game UI
   * ------------------------------------------------------------------ */

  var DIRECTIONS = {
    left: { dx: -1, dy: 0 },
    right: { dx: 1, dy: 0 },
    up: { dx: 0, dy: -1 },
    down: { dx: 0, dy: 1 },
  };

  function variantLabelFor(inst, variantId) {
    var variants = inst.gen && inst.gen.variants ? inst.gen.variants : [];
    for (var i = 0; i < variants.length; i++) {
      if (variants[i] && variants[i].id === variantId) {
        return variants[i].label || variants[i].id;
      }
    }
    return variantId;
  }

  function updateMeta(inst) {
    if (!inst.metaEl || !inst.dungeon) return;
    var dungeon = inst.dungeon;
    var parts = [
      dungeon.difficulty,
      variantLabelFor(inst, dungeon.variant),
    ];
    if (dungeon.twist === "rune-gate") parts.push("Rune gate");
    parts.push("Seed " + dungeon.seed);
    inst.metaEl.textContent = parts.join(" \u00b7 ");
  }

  function renderLegend(inst) {
    if (!inst.legendEl || !inst.dungeon) return;
    var legend = inst.legendEl;
    while (legend.firstChild) legend.removeChild(legend.firstChild);

    function addItem(symbolClass, symbol, text) {
      var item = makeEl("li");
      var glyph = makeEl("span", "lsd-symbol " + symbolClass, symbol);
      glyph.setAttribute("aria-hidden", "true");
      item.appendChild(glyph);
      item.appendChild(document.createTextNode(text));
      legend.appendChild(item);
    }

    addItem("lsd-symbol-knight", "\u265E", "You (knight)");
    addItem("lsd-symbol-exit", "\u2691", "Exit");
    if (inst.dungeon.twist === "rune-gate") {
      var collected = !!(inst.play && inst.play.runeCollected);
      addItem(
        "lsd-symbol-rune",
        "\u2726",
        collected
          ? "Rune \u2014 collected"
          : "Rune \u2014 collect before the exit",
      );
    }
  }

  function setStatus(inst, message, success) {
    if (!inst.statusEl) return;
    inst.statusEl.textContent = message;
    if (success) {
      inst.statusEl.classList.add("lsd-status-success");
    } else {
      inst.statusEl.classList.remove("lsd-status-success");
    }
  }

  function buildGrid(inst) {
    var grid = inst.gridEl;
    var dungeon = inst.dungeon;
    while (grid.firstChild) grid.removeChild(grid.firstChild);
    grid.style.setProperty("--cols", String(dungeon.width));
    grid.className =
      "lsd-grid " +
      (dungeon.width <= 11 ? "lsd-cols-easy" : "lsd-cols-standard");
    grid.setAttribute(
      "aria-label",
      "Dungeon board: " +
        dungeon.width +
        " columns by " +
        dungeon.height +
        " rows. Use the arrow keys or the move buttons to guide the knight to the exit.",
    );

    inst.cells = [];
    for (var y = 0; y < dungeon.height; y++) {
      var row = [];
      for (var x = 0; x < dungeon.width; x++) {
        var cell = makeEl("div", "lsd-cell");
        cell.setAttribute("role", "img");
        grid.appendChild(cell);
        row.push(cell);
      }
      inst.cells.push(row);
    }
  }

  function updateBoard(inst) {
    if (!inst.cells || !inst.dungeon || !inst.play) return;
    var dungeon = inst.dungeon;
    var play = inst.play;

    for (var y = 0; y < dungeon.height; y++) {
      for (var x = 0; x < dungeon.width; x++) {
        var cell = inst.cells[y][x];
        var className = "lsd-cell";
        var glyph = "";
        var label = "Floor";

        if (dungeon.rows[y][x] === "#") {
          className += " lsd-wall";
          label = "Wall";
        } else {
          var isExit = dungeon.exit.x === x && dungeon.exit.y === y;
          var isPlayer = play.x === x && play.y === y;
          var isRune =
            dungeon.twist === "rune-gate" &&
            dungeon.rune &&
            dungeon.rune.x === x &&
            dungeon.rune.y === y &&
            !play.runeCollected;

          if (isExit) {
            className += " lsd-exit";
            glyph = "\u2691";
            label = "Exit";
          }
          if (isRune) {
            className += " lsd-rune";
            glyph = "\u2726";
            label = "Rune: collect before reaching the exit";
          }
          if (isPlayer) {
            className += " lsd-player";
            if (isExit) {
              label = "Exit reached by knight";
            } else {
              glyph = "\u265E";
              label = "Knight";
            }
          }
        }

        cell.className = className;
        cell.textContent = glyph;
        cell.setAttribute("aria-label", label);
      }
    }
  }

  function buildUi(inst) {
    var shadow = resetShadow(inst);
    if (!shadow) {
      failInstance(
        inst,
        "shadow_dom_unavailable",
        "This browser does not support the isolated widget view required by the challenge.",
      );
      return;
    }
    try {
      inst.el.removeAttribute("aria-busy");
    } catch (err) {}

    var card = makeEl("div", "lsd-card");
    card.appendChild(makeEl("h2", "lsd-title", "Verify you're continuing"));
    card.appendChild(
      makeEl("p", "lsd-lede", "Help the character reach the exit."),
    );

    inst.metaEl = makeEl("p", "lsd-meta");
    card.appendChild(inst.metaEl);

    inst.legendEl = makeEl("ul", "lsd-legend");
    inst.legendEl.setAttribute("aria-label", "Board symbols");
    card.appendChild(inst.legendEl);

    var board = makeEl("div", "lsd-board");
    inst.gridEl = makeEl("div", "lsd-grid");
    inst.gridEl.setAttribute("role", "group");
    inst.gridEl.setAttribute("tabindex", "0");
    board.appendChild(inst.gridEl);
    card.appendChild(board);

    inst.statusEl = makeEl("p", "lsd-status");
    inst.statusEl.setAttribute("role", "status");
    inst.statusEl.setAttribute("aria-live", "polite");
    inst.statusEl.setAttribute("aria-atomic", "true");
    card.appendChild(inst.statusEl);

    var controls = makeEl("div", "lsd-controls");
    var pad = makeEl("div", "lsd-pad");
    pad.setAttribute("role", "group");
    pad.setAttribute("aria-label", "Movement controls");

    function addMoveButton(dirName, glyph, label, className) {
      var button = makeEl(
        "button",
        "lsd-move lsd-move-" + dirName + " " + className,
        glyph,
      );
      button.type = "button";
      button.setAttribute("aria-label", label);
      button.addEventListener("click", function () {
        move(inst, dirName);
      });
      pad.appendChild(button);
    }

    addMoveButton("up", "\u2191", "Move up", "lsd-up");
    addMoveButton("left", "\u2190", "Move left", "lsd-left");
    addMoveButton("down", "\u2193", "Move down", "lsd-down");
    addMoveButton("right", "\u2192", "Move right", "lsd-right");
    controls.appendChild(pad);

    controls.appendChild(
      makeEl(
        "p",
        "lsd-hint",
        "Arrow keys work when the board is focused.",
      ),
    );

    var actions = makeEl("div", "lsd-actions");

    var restartButton = makeEl(
      "button",
      "lsd-btn lsd-restart",
      "Restart position",
    );
    restartButton.type = "button";
    restartButton.addEventListener("click", function () {
      resetPosition(inst);
    });
    actions.appendChild(restartButton);

    var newButton = makeEl("button", "lsd-btn lsd-new", "New challenge");
    newButton.type = "button";
    newButton.addEventListener("click", function () {
      newChallenge(inst);
    });
    actions.appendChild(newButton);

    var altButton = makeEl(
      "button",
      "lsd-btn lsd-alt",
      "Use another verification method",
    );
    altButton.type = "button";
    altButton.addEventListener("click", function () {
      useAlternative(inst);
    });
    actions.appendChild(altButton);

    controls.appendChild(actions);
    card.appendChild(controls);

    shadow.appendChild(card);

    inst.gridEl.addEventListener("keydown", function (event) {
      handleGridKeydown(inst, event);
    });

    buildGrid(inst);
    updateBoard(inst);
    renderLegend(inst);
    updateMeta(inst);
    setStatus(
      inst,
      "Challenge ready. Help the character reach the exit.",
      false,
    );
  }

  function handleGridKeydown(inst, event) {
    if (!event) return;
    var dirName = null;
    if (event.key === "ArrowLeft" || event.key === "Left") dirName = "left";
    else if (event.key === "ArrowRight" || event.key === "Right") dirName = "right";
    else if (event.key === "ArrowUp" || event.key === "Up") dirName = "up";
    else if (event.key === "ArrowDown" || event.key === "Down") dirName = "down";
    if (!dirName) return;
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    if (typeof event.preventDefault === "function") event.preventDefault();
    move(inst, dirName);
  }

  /* ------------------------------------------------------------------ *
   * Game actions
   * ------------------------------------------------------------------ */

  function hydrate(inst, generator) {
    if (!inst || inst.state !== "loading") return;
    var config = readConfig(inst.el, generator);
    if (config.error) {
      failInstance(
        inst,
        "invalid_config",
        "Invalid challenge configuration: " + config.error,
      );
      return;
    }

    var dungeon;
    try {
      var seed =
        config.pinnedSeed !== null
          ? config.pinnedSeed
          : randomSeed(undefined);
      dungeon = generator.create({
        seed: seed,
        difficulty: config.difficulty,
        variant: config.variant,
      });
      if (!dungeon || !Array.isArray(dungeon.rows)) {
        throw new Error("invalid dungeon");
      }
    } catch (err) {
      failInstance(
        inst,
        "generator_error",
        "The challenge could not be created. Reload the page to try again.",
      );
      return;
    }

    var play;
    try {
      play = generator.begin(dungeon);
    } catch (err2) {
      failInstance(
        inst,
        "generator_error",
        "The challenge could not be created. Reload the page to try again.",
      );
      return;
    }

    inst.cfg = config;
    inst.gen = generator;
    inst.dungeon = dungeon;
    inst.play = play;
    inst.moves = [];
    inst.proofEmitted = false;
    inst.proof = null;
    inst.input = null;
    inst.state = "ready";

    buildUi(inst);
  }

  function clearCompletion(inst) {
    try {
      inst.el.removeAttribute("data-status");
    } catch (err) {}
    if (inst.input) {
      try {
        inst.input.value = "";
      } catch (err2) {}
    }
    inst.proof = null;
    inst.proofEmitted = false;
  }

  function dispatchReset(inst) {
    dispatchCustom(inst.el, "lieshees:dungeon-reset", {
      challenge_id: inst.cfg.challengeId,
      seed: inst.dungeon.seed,
    });
  }

  function resetPosition(inst) {
    if (!inst || inst.state !== "ready" || !inst.gen || !inst.dungeon) {
      return false;
    }
    var play;
    try {
      play = inst.gen.begin(inst.dungeon);
    } catch (err) {
      failInstance(
        inst,
        "generator_error",
        "The challenge could not be reset. Reload the page to try again.",
      );
      return false;
    }
    clearCompletion(inst);
    inst.play = play;
    inst.moves = [];
    updateBoard(inst);
    renderLegend(inst);
    setStatus(
      inst,
      "Position reset. Help the character reach the exit.",
      false,
    );
    dispatchReset(inst);
    return true;
  }

  function newChallenge(inst) {
    if (!inst || inst.state !== "ready" || !inst.gen || !inst.dungeon) {
      return false;
    }
    clearCompletion(inst);
    var seed =
      inst.cfg.pinnedSeed !== null
        ? inst.cfg.pinnedSeed
        : randomSeed(inst.dungeon.seed);
    var nextDungeon;
    var nextPlay;
    try {
      nextDungeon = inst.gen.create({
        seed: seed,
        difficulty: inst.cfg.difficulty,
        variant: inst.cfg.variant,
      });
      if (!nextDungeon || !Array.isArray(nextDungeon.rows)) {
        throw new Error("invalid dungeon");
      }
      nextPlay = inst.gen.begin(nextDungeon);
    } catch (err) {
      failInstance(
        inst,
        "generator_error",
        "A new challenge could not be created. Reload the page to try again.",
      );
      return false;
    }

    inst.dungeon = nextDungeon;
    inst.play = nextPlay;
    inst.moves = [];
    buildGrid(inst);
    updateBoard(inst);
    renderLegend(inst);
    updateMeta(inst);
    setStatus(
      inst,
      "New challenge loaded. Seed " + inst.dungeon.seed + ".",
      false,
    );
    dispatchReset(inst);
    return true;
  }

  function move(inst, dirName) {
    if (!inst || inst.state !== "ready" || !inst.gen || !inst.dungeon) {
      return;
    }
    var dir = DIRECTIONS[dirName];
    if (!dir) return;

    var next;
    try {
      next = inst.gen.step(inst.dungeon, inst.play, dir.dx, dir.dy);
    } catch (err) {
      failInstance(
        inst,
        "generator_error",
        "The challenge could not continue. Reload the page to try again.",
      );
      return;
    }
    if (!next) return;

    if (next.blocked) {
      inst.play = next;
      if (next.event === "completed") {
        setStatus(
          inst,
          "Verification already complete. Restart position to play again.",
          false,
        );
      } else if (next.event === "gate_locked") {
        setStatus(inst, "The exit is sealed. Collect the rune first.", false);
      } else {
        setStatus(inst, "Blocked by a wall.", false);
      }
      return;
    }

    inst.play = next;
    inst.moves.push(dirName);
    updateBoard(inst);

    if (next.event === "rune_collected") {
      renderLegend(inst);
      setStatus(inst, "Rune collected. Now reach the exit.", false);
    }
    if (next.completed) {
      completeChallenge(inst);
    } else if (next.event !== "rune_collected") {
      setStatus(inst, "Moved " + dirName + ".", false);
    }
  }

  function completeChallenge(inst) {
    if (!inst || inst.state !== "ready" || inst.proofEmitted) return;
    inst.proofEmitted = true;

    var dungeon = inst.dungeon;
    var proof = {
      v: 1,
      kind: "lieshees-dungeon",
      challenge_id: inst.cfg.challengeId,
      seed: dungeon.seed,
      difficulty: dungeon.difficulty,
      variant: dungeon.variant,
      requested_variant: dungeon.requestedVariant,
      twist: dungeon.twist,
      moves: inst.moves.slice(),
      completed_at: new Date().toISOString(),
      client_proof_only: true,
    };
    inst.proof = proof;

    var encoded = "";
    try {
      encoded = base64UrlEncode(JSON.stringify(proof));
    } catch (err) {
      // Keep the in-memory proof/callback path working even if encoding fails.
      encoded = "";
    }

    if (inst.cfg.name) {
      if (!inst.input) {
        var input = document.createElement("input");
        input.type = "hidden";
        input.name = inst.cfg.name;
        input.setAttribute("data-lieshees-dungeon-proof", "");
        inst.input = input;
      }
      if (!inst.input.parentNode) {
        inst.el.appendChild(inst.input);
      }
      inst.input.value = encoded;
    }

    updateBoard(inst);
    renderLegend(inst);
    setStatus(inst, "Exit reached. Verification step complete.", true);

    try {
      inst.el.dataset.status = "complete";
    } catch (err2) {}

    dispatchCustom(inst.el, "lieshees:dungeon-complete", proof);
    callGlobalCallback(inst.cfg.callback, proof);
  }

  function useAlternative(inst) {
    if (!inst || inst.state !== "ready" || !inst.dungeon) return;
    var detail = {
      challenge_id: inst.cfg.challengeId,
      seed: inst.dungeon.seed,
    };
    dispatchCustom(inst.el, "lieshees:dungeon-alternative", detail);
    callGlobalCallback(inst.cfg.alternativeCallback, detail);
    if (!inst.proofEmitted) {
      setStatus(inst, "Alternative verification requested.", false);
    }
  }

  /* ------------------------------------------------------------------ *
   * Public API / auto-mount
   * ------------------------------------------------------------------ */

  function mount(host) {
    if (!host || host.nodeType !== 1) return null;
    var existing = instances.get(host);
    if (existing) return existing;

    var inst = {
      el: host,
      state: "loading",
      cfg: null,
      gen: null,
      dungeon: null,
      play: null,
      moves: [],
      proofEmitted: false,
      proof: null,
      input: null,
      cells: null,
      metaEl: null,
      legendEl: null,
      gridEl: null,
      statusEl: null,
    };
    instances.set(host, inst);

    var generator = getUsableGenerator();
    if (generator) {
      if (generatorState !== "ready") {
        generatorState = "ready";
        generatorError = "";
      }
      hydrate(inst, generator);
      return inst;
    }

    if (generatorState === "failed") {
      failInstance(
        inst,
        "generator_load_failed",
        generatorError || DEFAULT_LOAD_ERROR,
      );
      return inst;
    }

    if (generatorState === "ready") {
      // The generator was loaded earlier but is no longer usable; fail clearly
      // instead of leaving a widget stuck in the loading state.
      generatorState = "failed";
      generatorError = DEFAULT_LOAD_ERROR;
      failInstance(inst, "generator_load_failed", generatorError);
      return inst;
    }

    renderLoading(inst);
    pendingInstances.push(inst);
    if (generatorState === "idle") {
      requestGenerator();
    }
    return inst;
  }

  function reset(host) {
    if (!host || host.nodeType !== 1) return false;
    var inst = instances.get(host);
    if (!inst || inst.state !== "ready") return false;
    return resetPosition(inst);
  }

  function autoMount() {
    var nodes = document.querySelectorAll("[data-lieshees-dungeon]");
    for (var i = 0; i < nodes.length; i++) {
      mount(nodes[i]);
    }
  }

  window.LiesheesDungeonWidget = {
    mount: mount,
    reset: reset,
    version: VERSION,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", autoMount, false);
  } else {
    autoMount();
  }
})();
