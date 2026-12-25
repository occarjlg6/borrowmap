// borrowmap.sh — progressive enhancement. The page reads in full without this file.
(function () {
  "use strict";

  var root = document.documentElement;
  var reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  var prefersDark = window.matchMedia("(prefers-color-scheme: dark)");

  /* ---------------------------------------------------------------- theme */

  var themeButton = document.getElementById("theme-button");
  function effectiveTheme() {
    var set = root.getAttribute("data-theme");
    if (set === "light" || set === "dark") return set;
    return prefersDark.matches ? "dark" : "light";
  }
  function labelThemeButton() {
    if (!themeButton) return;
    var next = effectiveTheme() === "dark" ? "light" : "dark";
    themeButton.setAttribute("aria-label", "Use " + next + " theme");
    themeButton.setAttribute("title", "Use " + next + " theme");
  }
  if (themeButton) {
    themeButton.addEventListener("click", function () {
      var next = effectiveTheme() === "dark" ? "light" : "dark";
      root.setAttribute("data-theme", next);
      try {
        localStorage.setItem("borrowmap-theme", next);
      } catch (error) {
        /* The choice lasts for this page view only. */
      }
      labelThemeButton();
    });
    prefersDark.addEventListener("change", labelThemeButton);
    labelThemeButton();
  }

  /* ----------------------------------------------------------------- menu */

  var masthead = document.getElementById("masthead");
  var menuButton = document.getElementById("menu-button");
  function setMenu(open) {
    if (!masthead || !menuButton) return;
    if (open) masthead.setAttribute("data-open", "");
    else masthead.removeAttribute("data-open");
    menuButton.setAttribute("aria-expanded", open ? "true" : "false");
  }
  if (menuButton) {
    menuButton.addEventListener("click", function () {
      setMenu(!masthead.hasAttribute("data-open"));
    });
    masthead.addEventListener("click", function (event) {
      if (event.target.closest(".nav a")) setMenu(false);
    });
    document.addEventListener("keydown", function (event) {
      if (event.key === "Escape" && masthead.hasAttribute("data-open")) {
        setMenu(false);
        menuButton.focus();
      }
    });
  }

  /* --------------------------------------------------------- status */

  // One polite live region for confirmations that have no visible focus change.
  var status = document.createElement("p");
  status.className = "visually-hidden";
  status.setAttribute("role", "status");
  document.body.appendChild(status);
  function announce(text) {
    status.textContent = "";
    window.setTimeout(function () {
      status.textContent = text;
    }, 50);
  }

  /* ----------------------------------------------------------------- copy */

  function commandText(button) {
    var given = button.getAttribute("data-copy");
    if (given) return given;
    var pre = button.parentElement.querySelector("pre");
    if (!pre) return "";
    var clone = pre.cloneNode(true);
    clone.querySelectorAll(".prompt").forEach(function (node) {
      node.remove();
    });
    return clone.textContent.replace(/\s+$/, "");
  }
  document.querySelectorAll(".copy").forEach(function (button) {
    button.addEventListener("click", function () {
      var text = commandText(button);
      var done = function () {
        button.textContent = "Copied";
        button.setAttribute("data-copied", "");
        announce("Copied to the clipboard");
        window.setTimeout(function () {
          button.textContent = "Copy";
          button.removeAttribute("data-copied");
        }, 1600);
      };
      var fallback = function () {
        var area = document.createElement("textarea");
        area.value = text;
        area.setAttribute("readonly", "");
        area.className = "visually-hidden";
        document.body.appendChild(area);
        area.select();
        try {
          if (document.execCommand("copy")) done();
        } catch (error) {
          /* The command stays on the page for a manual copy. */
        }
        area.remove();
        button.focus();
      };
      if (navigator.clipboard && window.isSecureContext) {
        navigator.clipboard.writeText(text).then(done, fallback);
      } else {
        fallback();
      }
    });
  });

  /* ---------------------------------------------------- section index */

  var spyLinks = Array.prototype.slice.call(
    document.querySelectorAll('.rail a[href^="#"], .nav a[href^="#"]')
  );
  var sections = [];
  spyLinks.forEach(function (link) {
    var target = document.getElementById(link.getAttribute("href").slice(1));
    if (target && sections.indexOf(target) === -1) sections.push(target);
  });
  if ("IntersectionObserver" in window && sections.length) {
    var current = null;
    var mark = function (id) {
      if (id === current) return;
      current = id;
      spyLinks.forEach(function (link) {
        if (link.getAttribute("href") === "#" + id) link.setAttribute("aria-current", "true");
        else link.removeAttribute("aria-current");
      });
    };
    var spy = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) mark(entry.target.id);
        });
      },
      { rootMargin: "-35% 0px -60% 0px" }
    );
    sections.forEach(function (section) {
      spy.observe(section);
    });
  }

  /* --------------------------------------------------------- reveal */

  if ("IntersectionObserver" in window) {
    var reveal = new IntersectionObserver(
      function (entries) {
        entries.forEach(function (entry) {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-visible");
            reveal.unobserve(entry.target);
          }
        });
      },
      { rootMargin: "0px 0px -15% 0px" }
    );
    document.querySelectorAll(".meters").forEach(function (node) {
      reveal.observe(node);
    });
  } else {
    document.querySelectorAll(".meters").forEach(function (node) {
      node.classList.add("is-visible");
    });
  }

  /* ------------------------------------------------ scrollable blocks */

  // A block that scrolls sideways gets a tab stop, so it can be scrolled from the keyboard.
  var scrollers = Array.prototype.slice.call(
    document.querySelectorAll(".output, .screen, .table-wrap, .command pre, .map")
  );
  function markScrollers() {
    scrollers.forEach(function (node) {
      var scrolls = node.scrollWidth > node.clientWidth + 1;
      if (scrolls && !node.hasAttribute("tabindex")) {
        node.setAttribute("tabindex", "0");
        node.setAttribute("data-scroll-stop", "");
      } else if (!scrolls && node.hasAttribute("data-scroll-stop")) {
        node.removeAttribute("tabindex");
        node.removeAttribute("data-scroll-stop");
      }
    });
  }
  var scrollTimer = 0;
  window.addEventListener("resize", function () {
    window.clearTimeout(scrollTimer);
    scrollTimer = window.setTimeout(markScrollers, 150);
  });
  markScrollers();
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(markScrollers);

  /* ------------------------------------------- Fig. 1: ownership map */

  var figure = document.getElementById("fig-1");
  if (!figure) return;

  var BASE_CODE = {
    1: "fn log_name(name: String) {",
    2: '    println!("logging: {name}");',
    3: "}",
    4: "",
    5: "fn main() {",
    6: '    let user = String::from("Ada");',
    7: "    log_name(user);",
    8: '    println!("done: {user}");',
    9: "}"
  };

  // Values come from the JSON report of `greeting` (cases[0].fixes[*]).
  var STATES = {
    base: {
      kicker: 'Baseline · <span class="is-error">E0382</span>',
      title: "Borrow of moved value",
      reading:
        "<code>log_name</code> takes <code>name: String</code> by value, so line 7 moves <code>user</code> into the call. Line 8 then borrows <code>user</code> to format it, and rustc rejects the borrow.",
      spec: [
        ["rustc", "error[E0382]: borrow of moved value: `user`", true],
        ["Location", "src/main.rs:8:22"],
        ["Candidates", "4 tried · 3 numbered · 1 not offered"]
      ],
      output: { state: "does not compile", error: true, html: '<span class="err">error[E0382]: borrow of moved value: `user`</span>' },
      code: {
        7: '    log_name(<span class="use">user</span>);',
        8: '    println!("done: {<span class="use-err">user</span>}");'
      },
      marks: {},
      order: [1, 2, 3, 4, 5, 6, 7, 8, 9],
      lanes: { user: [6, 7], ghost: [7, 9], name: "own", b7: false, b8: false, dropUser: false, dropName: true, err: [1, 8] },
      wire: { x: 0, row: 7, label: "move" },
      notes: [
        [1, "takes <code>name</code> by value"],
        [3, "<code>name</code> dropped"],
        [6, "<code>user</code> has type <code>String</code> · no Copy"],
        [7, "value moved here"],
        [8, "value borrowed here after move", true]
      ]
    },
    f1: {
      kicker: "Candidate 1 · Can apply",
      title: "Let log_name borrow name as &amp;str",
      reading:
        "The parameter becomes <code>&amp;str</code> and the call passes <code>&amp;user</code>. The <code>String</code> stays in <code>main</code> until the end of the function, so line 8 can borrow it again. Both the helper and its caller change.",
      spec: [
        ["rustc", "ok · trial run alone"],
        ["Tier", "local · Can apply"],
        ["Class", "2 · signature change"],
        ["Allocation", "No explicit copy"],
        ["API", "Internal signature"],
        ["Effects", "No reorder"]
      ],
      output: { state: "prints in order", html: "logging: Ada\ndone: Ada" },
      code: {
        1: 'fn log_name(name: <span class="ins">&amp;str</span>) {',
        7: '    log_name(<span class="ins">&amp;</span>user);'
      },
      marks: { 1: "+", 7: "+" },
      order: [1, 2, 3, 4, 5, 6, 7, 8, 9],
      lanes: { user: [6, 9], ghost: null, name: "shared", b7: true, b8: true, dropUser: true, dropName: false, err: null },
      wire: { x: 1, row: 7, label: "borrow" },
      notes: [
        [1, "<code>name</code> is a <code>&amp;str</code>"],
        [3, "borrow ends"],
        [7, "shared borrow for the call"],
        [8, "shared borrow"],
        [9, "<code>user</code> dropped"]
      ]
    },
    f2: {
      kicker: "Candidate 2 · Can apply",
      title: "Clone the moved value",
      reading:
        "<code>user.clone()</code> borrows <code>user</code> and allocates a second <code>String</code>, which moves into <code>log_name</code> and is dropped when the call returns. The original stays valid for line 8.",
      spec: [
        ["rustc", "ok · trial run alone"],
        ["Tier", "local · Can apply"],
        ["Class", "4 · clone · may allocate"],
        ["Allocation", "May allocate"],
        ["API", "No signature change"],
        ["Effects", "Copies a value"]
      ],
      output: { state: "prints in order", html: "logging: Ada\ndone: Ada" },
      code: { 7: '    log_name(user<span class="ins">.clone()</span>);' },
      marks: { 7: "+" },
      order: [1, 2, 3, 4, 5, 6, 7, 8, 9],
      lanes: { user: [6, 9], ghost: null, name: "own", b7: true, b8: true, dropUser: true, dropName: true, err: null },
      wire: { x: 1, row: 7, label: "clone" },
      notes: [
        [1, "takes the copy by value"],
        [3, "copy dropped"],
        [7, "<code>clone</code> borrows, then moves a copy"],
        [8, "shared borrow"],
        [9, "<code>user</code> dropped"]
      ]
    },
    f3: {
      kicker: "Candidate 3 · Read first",
      title: "Use the value before moving it",
      reading:
        "The <code>println!</code> moves above the call, so the borrow ends before the move. The program compiles but prints <code>done</code> before <code>logging</code>. BorrowMap labels the candidate Read first because statements now run in a different order.",
      spec: [
        ["rustc", "ok · trial run alone"],
        ["Tier", "review · Read first"],
        ["Class", "1 · order of effects changes"],
        ["Allocation", "No explicit copy"],
        ["API", "No signature change"],
        ["Effects", "Order of effects changes"]
      ],
      output: { state: "order changed", error: true, html: "done: Ada\nlogging: Ada" },
      code: { 7: '    log_name(<span class="use">user</span>);' },
      marks: { 8: "↑", 7: "↓" },
      order: [1, 2, 3, 4, 5, 6, 8, 7, 9],
      lanes: { user: [6, 8], ghost: [8, 9], name: "own", b7: true, b8: false, dropUser: false, dropName: true, err: null },
      wire: { x: 0, row: 8, label: "move" },
      notes: [
        [1, "takes <code>name</code> by value"],
        [3, "<code>name</code> dropped"],
        [7, "shared borrow, printed first"],
        [8, "value moved here"]
      ]
    },
    a4: {
      kicker: "Attempt · Not offered",
      title: "Borrow the value",
      reading:
        "Passing <code>&amp;user</code> without changing the signature gives <code>log_name</code> a <code>&amp;String</code> where it expects a <code>String</code>. The trial fails with a new error in the same function, so the candidate gets no number and appears in the report only as an attempt.",
      spec: [
        ["rustc", "error[E0308]: mismatched types", true],
        ["Check", "partial · new error in same function"],
        ["Tier", "blocked · Not offered"],
        ["Class", "0 · borrow · no explicit copy"]
      ],
      output: {
        state: "does not compile",
        error: true,
        html: '<span class="err">error[E0308]: mismatched types</span>\nexpected `String`, found `&amp;String`'
      },
      code: { 7: '    log_name(<span class="use-mismatch"><span class="ins">&amp;</span>user</span>);' },
      marks: { 7: "+" },
      order: [1, 2, 3, 4, 5, 6, 7, 8, 9],
      lanes: { user: [6, 9], ghost: null, name: "ghost", b7: true, b8: true, dropUser: true, dropName: false, err: [2, 7] },
      wire: { x: 1, row: 7, label: "", error: true },
      notes: [
        [1, "still expects a <code>String</code>"],
        [7, "expected <code>String</code>, found <code>&amp;String</code>", true],
        [8, "shared borrow"],
        [9, "<code>user</code> dropped"]
      ]
    }
  };

  function escapeHtml(text) {
    return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  var tabs = Array.prototype.slice.call(figure.querySelectorAll('[role="tab"]'));
  var panel = document.getElementById("fig-1-panel");
  var lines = {};
  figure.querySelectorAll(".map-line").forEach(function (line) {
    lines[line.getAttribute("data-line")] = line;
  });
  var lanes = document.getElementById("map-lanes");
  var probe = lanes.querySelector(".lane-probe");
  var el = {
    user: document.getElementById("bar-user"),
    ghost: document.getElementById("bar-ghost"),
    name: document.getElementById("bar-name"),
    b7: document.getElementById("tick-b7"),
    b8: document.getElementById("tick-b8"),
    dropUser: document.getElementById("tick-drop-user"),
    dropName: document.getElementById("tick-drop-name"),
    err: document.getElementById("tick-err")
  };
  var wire = document.getElementById("wire");
  var wireHead = document.getElementById("wire-head");
  var wireLabel = document.getElementById("wire-label");
  var wires = document.getElementById("map-wires");
  var notes = document.getElementById("map-notes");
  var verdict = document.getElementById("verdict");
  var state = "base";
  var swapTimer = 0;
  var drawTimer = 0;

  function show(node, visible) {
    if (visible) node.removeAttribute("hidden");
    else node.setAttribute("hidden", "");
  }

  function applyCode(s) {
    s.order.forEach(function (id, index) {
      var line = lines[id];
      line.setAttribute("data-pos", String(index));
      line.querySelector(".ln").textContent = String(index + 1);
      line.querySelector(".mk").textContent = s.marks[id] || "";
      var html = s.code[id] !== undefined ? s.code[id] : escapeHtml(BASE_CODE[id]);
      line.querySelector(".src").innerHTML = html;
    });
  }

  function applyLanes(s) {
    var l = s.lanes;
    el.user.setAttribute("data-a", String(l.user[0]));
    el.user.setAttribute("data-b", String(l.user[1]));
    if (l.ghost) {
      el.ghost.setAttribute("data-a", String(l.ghost[0]));
      el.ghost.setAttribute("data-b", String(l.ghost[1]));
    }
    show(el.ghost, !!l.ghost);
    el.name.setAttribute("data-kind", l.name);
    show(el.b7, l.b7);
    show(el.b8, l.b8);
    show(el.dropUser, l.dropUser);
    show(el.dropName, l.dropName);
    if (l.err) {
      el.err.setAttribute("data-x", String(l.err[0]));
      el.err.setAttribute("data-a", String(l.err[1]));
    }
    show(el.err, !!l.err);
  }

  function applyNotes(s, animate) {
    var html = s.notes
      .map(function (n) {
        return '<p class="map-note' + (n[2] ? " is-error" : "") + (animate ? " is-entering" : "") +
          '" data-pos="' + (n[0] - 1) + '">' + n[1] + "</p>";
      })
      .join("");
    notes.innerHTML = html;
    if (animate) {
      requestAnimationFrame(function () {
        requestAnimationFrame(function () {
          notes.querySelectorAll(".is-entering").forEach(function (node) {
            node.classList.remove("is-entering");
          });
        });
      });
    }
  }

  function applyVerdict(s) {
    document.getElementById("verdict-kicker").innerHTML = s.kicker;
    document.getElementById("verdict-title").innerHTML = s.title;
    document.getElementById("verdict-reading").innerHTML = s.reading;
    document.getElementById("verdict-spec").innerHTML = s.spec
      .map(function (row) {
        return "<dt>" + row[0] + "</dt><dd" + (row[2] ? ' class="is-error"' : "") + ">" + escapeHtml(row[1]) + "</dd>";
      })
      .join("");
    var stateLabel = document.getElementById("verdict-output-state");
    stateLabel.textContent = s.output.state;
    stateLabel.classList.toggle("is-error", !!s.output.error);
    document.getElementById("verdict-output-text").innerHTML = s.output.html;
  }

  function geometry() {
    var lane = probe.offsetWidth || 40;
    var row = lanes.clientHeight / 9;
    return {
      lane: lane,
      row: row,
      cx: function (x) {
        return lane * x + lane / 2;
      },
      cy: function (r) {
        return row * (r - 0.5);
      }
    };
  }

  function drawWire(s, animate) {
    var g = geometry();
    var w = s.wire;
    var width = lanes.clientWidth;
    var height = lanes.clientHeight;
    wires.setAttribute("viewBox", "0 0 " + width + " " + height);
    wires.setAttribute("width", String(width));
    wires.setAttribute("height", String(height));
    var srcHalf = w.x === 1 ? 8 : 4.5;
    var sx = g.cx(w.x) + srcHalf;
    var y = g.cy(w.row);
    var d;
    var end;
    if (w.error) {
      end = g.cx(2) - 13;
      d = "M" + sx + " " + y + " H" + end;
      wireHead.setAttribute("d", "");
    } else {
      var bus = g.lane * 3 + 6;
      var nameHalf = el.name.offsetWidth / 2 || 3.5;
      var tip = g.cx(2) + nameHalf + 1.5;
      var y1 = g.cy(1);
      end = bus;
      d = "M" + sx + " " + y + " H" + bus + " V" + y1 + " H" + (tip + 6);
      wireHead.setAttribute("d", "M" + tip + " " + y1 + " l6.5 -3.75 v7.5 z");
    }
    wire.setAttribute("d", d);
    wire.classList.toggle("is-error", !!w.error);
    wireHead.classList.toggle("is-error", !!w.error);
    wireLabel.textContent = w.label;
    wireLabel.removeAttribute("transform");
    var labelX = (sx + end) / 2;
    var labelY = y - 6;
    // On narrow screens the horizontal run is shorter than the label,
    // so the label runs up the vertical part of the wire instead.
    var vertical = !w.error && !!w.label && wireLabel.getComputedTextLength() + 8 > end - sx;
    if (vertical) {
      labelX = end - 6;
      labelY = g.cy(5);
      wireLabel.setAttribute("transform", "rotate(-90 " + labelX + " " + labelY + ")");
    }
    wireLabel.classList.toggle("is-vertical", vertical);
    wireLabel.setAttribute("x", String(labelX));
    wireLabel.setAttribute("y", String(labelY));

    window.clearTimeout(drawTimer);
    wire.style.transition = "none";
    wireHead.style.transition = "none";
    wireLabel.style.transition = "none";
    if (!animate || reduceMotion.matches || w.error || !wire.getTotalLength) {
      wire.style.strokeDasharray = "";
      wire.style.strokeDashoffset = "";
      wireHead.style.opacity = "1";
      wireLabel.style.opacity = "1";
      return;
    }
    var length = wire.getTotalLength();
    wire.style.strokeDasharray = length + " " + length;
    wire.style.strokeDashoffset = String(length);
    wireHead.style.opacity = "0";
    wireLabel.style.opacity = "0";
    wire.getBoundingClientRect();
    drawTimer = window.setTimeout(function () {
      wire.style.transition = "stroke-dashoffset 620ms cubic-bezier(0.65, 0, 0.35, 1)";
      wire.style.strokeDashoffset = "0";
      wireLabel.style.transition = "opacity 240ms linear 200ms";
      wireLabel.style.opacity = "1";
      wireHead.style.transition = "opacity 160ms linear 560ms";
      wireHead.style.opacity = "1";
    }, 260);
  }

  function select(next, focus) {
    if (!STATES[next]) return;
    var s = STATES[next];
    var animate = next !== state;
    state = next;
    tabs.forEach(function (tab) {
      var on = tab.getAttribute("data-state") === next;
      tab.setAttribute("aria-selected", on ? "true" : "false");
      tab.setAttribute("tabindex", on ? "0" : "-1");
      if (on) {
        panel.setAttribute("aria-labelledby", tab.id);
        if (focus) tab.focus();
      }
    });
    applyCode(s);
    applyLanes(s);
    applyNotes(s, animate && !reduceMotion.matches);
    drawWire(s, animate);

    window.clearTimeout(swapTimer);
    if (animate && !reduceMotion.matches) {
      verdict.classList.add("is-swapping");
      swapTimer = window.setTimeout(function () {
        applyVerdict(s);
        verdict.classList.remove("is-swapping");
      }, 180);
    } else {
      applyVerdict(s);
    }
  }

  tabs.forEach(function (tab, index) {
    tab.addEventListener("click", function () {
      select(tab.getAttribute("data-state"), false);
    });
    tab.addEventListener("keydown", function (event) {
      var to = null;
      if (event.key === "ArrowRight") to = (index + 1) % tabs.length;
      else if (event.key === "ArrowLeft") to = (index - 1 + tabs.length) % tabs.length;
      else if (event.key === "Home") to = 0;
      else if (event.key === "End") to = tabs.length - 1;
      if (to === null) return;
      event.preventDefault();
      select(tabs[to].getAttribute("data-state"), true);
    });
  });

  // Draw the baseline wire once the figure is on screen, and keep it aligned on resize.
  drawWire(STATES.base, false);
  if ("IntersectionObserver" in window && !reduceMotion.matches) {
    var seen = new IntersectionObserver(
      function (entries) {
        if (entries[0].isIntersecting) {
          drawWire(STATES[state], true);
          seen.disconnect();
        }
      },
      { threshold: 0.35 }
    );
    seen.observe(lanes);
  }
  if ("ResizeObserver" in window) {
    var lastWidth = 0;
    var lastHeight = 0;
    new ResizeObserver(function () {
      if (lanes.clientWidth === lastWidth && lanes.clientHeight === lastHeight) return;
      lastWidth = lanes.clientWidth;
      lastHeight = lanes.clientHeight;
      drawWire(STATES[state], false);
    }).observe(lanes);
  }
})();
