(() => {
  const fontSize = localStorage.getItem("pontia.fontSize");
  if (fontSize === "small" || fontSize === "medium" || fontSize === "large") {
    document.documentElement.dataset.fontSize = fontSize;
  }

  const saved = localStorage.getItem("pontia.theme");
  const dark =
    saved === "dark" || (saved !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  if (!dark) return;
  document.documentElement.classList.add("dark");
  document.querySelector('meta[name="theme-color"]').setAttribute("content", "#1d2021");
})();
