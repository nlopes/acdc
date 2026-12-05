// Loaded with `defer`. No inline handlers, no eval: the pages' CSP allows 'self' only.
// acdc writes every page the same way: the docinfo header (the banner, the nav and dl.entries)
// right after <body>, then #header (the title and #toc), #content and #footnotes.
// Passthrough HTML from a merge request can put any markup inside #content, so every lookup is
// anchored to that structure.
(function () {
  "use strict";
  var DAY = 86400000;
  var MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

  function utcDay(date) {
    return Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate());
  }

  function parseDay(text) {
    var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text || "");
    return m ? Date.UTC(+m[1], +m[2] - 1, +m[3]) : NaN;
  }

  // "8 Dec", as the build writes short dates.
  function shortDay(day) {
    var date = new Date(day);
    return date.getUTCDate() + " " + MONTHS[date.getUTCMonth()];
  }

  function make(tag, className, text) {
    var el = document.createElement(tag);
    if (className) el.className = className;
    if (text) el.textContent = text;
    return el;
  }

  // Where today's UTC date falls in a review window, so a stale page stays correct.
  function progress(opened, closes) {
    var today = utcDay(new Date());
    var total = Math.round((closes - opened) / DAY);
    var left = Math.round((closes - today) / DAY);
    var pct = Math.min(100, Math.max(0, ((today - opened) / (closes - opened)) * 100));
    return {
      width: pct.toFixed(1) + "%",
      day: Math.min(total, Math.max(0, Math.round((today - opened) / DAY))),
      total: total,
      left: left < 0 ? "window closed" : left === 0 ? "closes today" : left === 1 ? "1 day left" : left + " days left"
    };
  }

  // The bar, filled up to today; `label` makes it an image with that accessible name.
  function track(at, label) {
    var bar = make("span", "track");
    var fill = make("span", "fill");
    var now = make("span", "now");
    fill.style.width = at.width;
    now.style.left = at.width;
    bar.append(fill, now);
    if (label) {
      bar.setAttribute("role", "img");
      bar.setAttribute("aria-label", label);
    }
    return bar;
  }

  // The :review-window: entry of an SDR page carries its dates as data attributes, and the dates
  // as text for readers without this script. Draw the bar, "N days left" and the two dates.
  document.querySelectorAll(
    "body > dl.entries > div > dd > .review-window[data-opened][data-closes]"
  ).forEach(function (el) {
    var opened = parseDay(el.getAttribute("data-opened"));
    var closes = parseDay(el.getAttribute("data-closes"));
    if (isNaN(opened) || isNaN(closes) || closes <= opened) return;
    var at = progress(opened, closes);
    var row = make("span", "bar-row");
    row.append(track(at, "Day " + at.day + " of " + at.total + " of the review window"), make("span", "bar-left", at.left));
    var from = make("span", "", "Opened ");
    from.append(make("b", "", shortDay(opened)));
    var to = make("span", "", "Closes ");
    to.append(make("b", "", shortDay(closes)));
    var labels = make("span", "track-labels");
    labels.append(from, to);
    el.replaceChildren(row, labels);
  });

  // Each row in review on the index holds its window as text, "2026-11-24 – 2026-12-08": an
  // AsciiDoc role can't carry data attributes. Draw the small bar, the closing date and the days
  // left in its place.
  document.querySelectorAll(
    "body > #content > .sect1 > .sectionbody > .ulist.records > ul > li > p > span.review-window"
  ).forEach(function (el) {
    var m = /^\s*(\d{4}-\d{2}-\d{2})\s+–\s+(\d{4}-\d{2}-\d{2})\s*$/.exec(el.textContent);
    if (!m) return;
    var opened = parseDay(m[1]);
    var closes = parseDay(m[2]);
    if (isNaN(opened) || isNaN(closes) || closes <= opened) return;
    var at = progress(opened, closes);
    var when = make("span", "when");
    when.append(make("span", "", "Closes " + shortDay(closes)), make("b", "", at.left));
    el.replaceChildren(track(at), when);
  });

  // "On this page" is acdc's TOC. Its title becomes a button that shows and hides the list: open on
  // wide screens, closed below 960px, where the TOC is a bar at the top of the page.
  var toc = document.querySelector("body > #header > #toc");
  var narrow = window.matchMedia("(max-width: 960px)");
  var title = toc && toc.querySelector(":scope > #toctitle");
  var list = toc && toc.querySelector(":scope > ul");
  if (title && list) {
    var toggle = make("button", "toc-toggle", title.textContent.trim());
    toggle.type = "button";
    if (!list.id) list.id = "toc-list";
    toggle.setAttribute("aria-controls", list.id);
    title.replaceChildren(toggle);
    var setOpen = function (open) {
      toc.classList.toggle("closed", !open);
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
    };
    setOpen(!narrow.matches);
    toggle.addEventListener("click", function () {
      setOpen(toc.classList.contains("closed"));
    });
  }

  // Mark the link of the section being read: the last heading in the top quarter of the window or
  // above it, or the last one in view once the page's end is. Nothing is marked before the first
  // one.
  var heads = [];
  var marks = [];
  (toc ? toc.querySelectorAll('a[href^="#"]') : []).forEach(function (a) {
    var head = document.getElementById(a.getAttribute("href").slice(1));
    if (head) { heads.push(head); marks.push(a); }
  });
  // The page's end: an empty element after everything else, which this script adds.
  var end = null;
  if (heads.length) {
    end = document.createElement("div");
    document.body.append(end);
  }
  var still = window.matchMedia("(prefers-reduced-motion: reduce)");
  var here = null;
  function update() {
    var atEnd = window.scrollY > 0 && end && end.getBoundingClientRect().bottom <= window.innerHeight;
    var line = atEnd ? window.innerHeight : window.innerHeight / 4;
    var current = null;
    for (var i = 0; i < heads.length && heads[i].getBoundingClientRect().top < line; i++) current = marks[i];
    if (current === here) return;
    if (here) {
      here.classList.remove("here");
      here.removeAttribute("aria-current");
    }
    here = current;
    if (!here) return;
    here.classList.add("here");
    here.setAttribute("aria-current", "true");
    // Scroll "On this page" itself, never the page, so the link stays in its box with a little room
    // around it. Not when it's the bar, or closed.
    if (narrow.matches || toc.classList.contains("closed")) return;
    var box = toc.getBoundingClientRect();
    var link = here.getBoundingClientRect();
    var room = 12;
    var by = link.top < box.top + room ? link.top - box.top - room
      : link.bottom > box.bottom - room ? link.bottom - box.bottom + room : 0;
    if (by) toc.scrollTo({ top: toc.scrollTop + by, behavior: still.matches ? "auto" : "smooth" });
  }
  if (heads.length && "IntersectionObserver" in window) {
    // The root is everything above the top quarter of the window, so a heading flips state whenever
    // it crosses that line, even when a jump (End, a link, the scrollbar) carries it far past.
    var observer = new IntersectionObserver(update, { rootMargin: "1000000px 0px -75% 0px" });
    heads.forEach(function (head) { observer.observe(head); });
    new IntersectionObserver(update).observe(end);
  }

  // A section's link icon copies the section's URL instead of jumping to it: the page stays put
  // and the address bar takes the URL without a scroll. Modified clicks (new tab and the like)
  // keep their browser meaning. Without the async clipboard API, or when the write is refused,
  // the link navigates as usual. One live region, made once, tells screen readers.
  // Only same-page links: a passthrough a.anchor to another page must navigate, not rewrite the
  // address bar.
  var anchors = document.querySelectorAll('body > #content a.anchor[href^="#"]');
  if (anchors.length && navigator.clipboard) {
    var live = document.createElement("p");
    live.className = "visually-hidden";
    live.setAttribute("aria-live", "polite");
    document.body.appendChild(live);
    var copied = null;
    var timer = 0;
    anchors.forEach(function (anchor) {
      anchor.addEventListener("click", function (event) {
        if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        // A pointer click shouldn't leave the icon showing; Enter (detail 0) keeps the keyboard's place.
        if (event.detail > 0) anchor.blur();
        var url = new URL(anchor.getAttribute("href"), location.href).href;
        navigator.clipboard.writeText(url).then(function () {
          history.replaceState(null, "", url);
          clearTimeout(timer);
          if (copied) copied.classList.remove("copied");
          copied = anchor;
          anchor.classList.add("copied");
          live.textContent = "Link copied";
          timer = setTimeout(function () {
            anchor.classList.remove("copied");
            live.textContent = "";
            copied = null;
          }, 1500);
        }, function () {
          // assign, not `location.hash =`: it still scrolls when the hash is already this one.
          location.assign(url);
        });
      });
    });
  }
})();
