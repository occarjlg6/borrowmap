// Runs before first paint: marks JavaScript as available and applies a saved theme.
(function () {
  var root = document.documentElement;
  root.classList.add("js");
  try {
    var theme = localStorage.getItem("borrowmap-theme");
    if (theme === "light" || theme === "dark") root.setAttribute("data-theme", theme);
  } catch (error) {
    /* Storage can be unavailable in private windows. The system theme applies. */
  }
})();
