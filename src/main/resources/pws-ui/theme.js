/* Copyright 2026 Bad Monkey, Inc. Licensed under the Apache License, Version 2.0. */

/* The PWS web UI's theme: light, dark, or the system's choice, remembered per browser ("agentspaces-pws-theme" in
 * localStorage). index.html loads it as a plain script in <head>, after pws.css, so the choice applies before the
 * first paint; a file rather than inline script, as the UI's Content-Security-Policy (script-src 'self') requires.
 * It sets data-theme (light or dark, the theme shown) and data-theme-choice on <html>, swaps images that carry
 * data-src-dark (the AgentSpaces mark), and makes every [data-theme-toggle] button cycle Light, Dark and System.
 * pws.css holds the dark tokens under :root[data-theme="dark"]. Kept in step with the site template's
 * darkmode/js/theme.js (web/site-template/darkmode in the AgentSpaces workspace).
 */
(function () {
  "use strict";
  var KEY = "agentspaces-pws-theme";
  var CHOICES = ["light", "dark", "system"];
  var LABELS = { light: "Light", dark: "Dark", system: "System" };
  var ICONS = { light: "☀", dark: "☾", system: "◐" };
  var root = document.documentElement;
  var query = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;

  function stored() {
    try { return window.localStorage.getItem(KEY); } catch (e) { return null; }
  }
  function choice() {
    var c = stored();
    if (CHOICES.indexOf(c) >= 0) return c;
    var d = root.getAttribute("data-theme-default");
    return CHOICES.indexOf(d) >= 0 ? d : "system";
  }
  function shown(c) {
    return c === "system" ? (query && query.matches ? "dark" : "light") : c;
  }

  function swapImages(theme) {
    var images = document.querySelectorAll("img[data-src-dark]");
    for (var i = 0; i < images.length; i++) {
      var img = images[i];
      if (!img.hasAttribute("data-src-light")) img.setAttribute("data-src-light", img.getAttribute("src"));
      var want = img.getAttribute(theme === "dark" ? "data-src-dark" : "data-src-light");
      if (img.getAttribute("src") !== want) img.setAttribute("src", want);
    }
  }

  function label(buttons, c, theme) {
    var next = CHOICES[(CHOICES.indexOf(c) + 1) % CHOICES.length];
    for (var i = 0; i < buttons.length; i++) {
      var b = buttons[i];
      b.setAttribute("aria-label", "Theme: " + LABELS[c] + (c === "system" ? " (" + theme + ")" : "")
        + ". Switch to " + LABELS[next]);
      b.setAttribute("title", "Theme: " + LABELS[c] + ". Click for " + LABELS[next]);
      b.setAttribute("data-choice", c);
      var icon = b.querySelector("[data-theme-icon]");
      var text = b.querySelector("[data-theme-label]");
      if (icon) icon.textContent = ICONS[c];
      if (text) text.textContent = LABELS[c];
    }
  }

  function apply() {
    var c = choice();
    var theme = shown(c);
    root.setAttribute("data-theme", theme);
    root.setAttribute("data-theme-choice", c);
    var sheets = document.querySelectorAll("link[data-bm-sheet]");
    for (var i = 0; i < sheets.length; i++) {
      sheets[i].media = sheets[i].getAttribute("data-bm-sheet") === theme ? "all" : "not all";
    }
    swapImages(theme);
    label(document.querySelectorAll("[data-theme-toggle]"), c, theme);
  }

  function pick(c) {
    try { window.localStorage.setItem(KEY, c); } catch (e) { /* private mode: this page only */ }
    apply();
  }

  apply(); // before the first paint: the stylesheets above are already parsed
  if (query) {
    var follow = function () { if (choice() === "system") apply(); };
    if (query.addEventListener) query.addEventListener("change", follow); else if (query.addListener) query.addListener(follow);
  }
  window.addEventListener("storage", function (e) { if (e.key === KEY) apply(); }); // other tabs
  document.addEventListener("DOMContentLoaded", apply);
  document.addEventListener("click", function (e) {
    var b = e.target && e.target.closest ? e.target.closest("[data-theme-toggle]") : null;
    if (!b) return;
    var c = choice();
    pick(CHOICES[(CHOICES.indexOf(c) + 1) % CHOICES.length]);
  });
  window.pwsTheme = { get: choice, shown: function () { return shown(choice()); }, set: pick };
})();
