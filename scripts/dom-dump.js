// The web client's side of `gq.mjs tree`: every visible text with its box, in the shape
// the desktop writes. Paste into the page (devtools, or a test's evaluate) and save the
// JSON it returns; scripts/compare-layout.mjs reads both.
(() => {
  const elements = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.textContent.replace(/\s+/g, " ").trim();
    if (!text) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const r = range.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    const el = node.parentElement;
    const css = getComputedStyle(el);
    if (css.visibility === "hidden" || Number(css.opacity) === 0) continue;
    // Scrolled under something that clips it, as a row under a list's header is.
    let clipped = false;
    for (let a = el.parentElement; a && !clipped; a = a.parentElement) {
      const o = getComputedStyle(a);
      if (o.overflowX === "visible" && o.overflowY === "visible") continue;
      const c = a.getBoundingClientRect();
      const cx = r.x + r.width / 2, cy = r.y + r.height / 2;
      clipped = cx < c.left || cx > c.right || cy < c.top || cy > c.bottom;
    }
    if (clipped) continue;
    elements.push({
      text,
      bounds: [r.x, r.y, r.width, r.height],
      font: { size: parseFloat(css.fontSize), weight: css.fontWeight, family: css.fontFamily.split(",")[0].replace(/"/g, ""), color: css.color },
      tag: el.tagName.toLowerCase() + (el.className && typeof el.className === "string" ? "." + el.className.split(" ").slice(0, 2).join(".") : ""),
    });
  }
  return JSON.stringify({ viewport: [innerWidth, innerHeight], scale: devicePixelRatio, elements });
})();
