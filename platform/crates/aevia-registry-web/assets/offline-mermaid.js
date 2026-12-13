(() => {
  const blocks = document.querySelectorAll("pre > code.language-mermaid");
  const dark = window.matchMedia("(prefers-color-scheme: dark)");
  const renderer = window.mermaid;
  renderer.startOnLoad = false;
  let generation = 0;
  async function render() {
    const current = ++generation;
    renderer.initialize({
      startOnLoad: false,
      securityLevel: "strict",
      htmlLabels: false,
      flowchart: { htmlLabels: false },
      theme: dark.matches ? "dark" : "default"
    });
    for (const [index, code] of blocks.entries()) {
      if (current !== generation) return;
      const pre = code.parentElement;
      const id = "aevia-diagram-" + index;
      try {
        const { svg } = await renderer.render(id + "-" + current, code.textContent);
        const image = new Image();
        image.className = "mermaid-diagram";
        image.alt = document.documentElement.lang.startsWith("zh") ? "图表" : "Diagram";
        image.id = id;
        image.style.cssText = "display:block;max-width:100%;height:auto;margin:1rem auto";
        image.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
        await image.decode();
        if (current !== generation) return;
        (document.getElementById(id) || pre).replaceWith(image);
      } catch (error) {
        // Keep the readable source and continue with the other diagrams.
        document.getElementById("d" + id + "-" + current)?.remove();
        console.warn("Could not render diagram", index, error);
      }
    }
  }
  dark.addEventListener("change", render);
  render();
})();
