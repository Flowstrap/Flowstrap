if (!import.meta.env.DEV) {
  document.addEventListener("contextmenu", (event) => {
    const target = event.target instanceof Element ? event.target : null;
    const editable = target?.closest('input, textarea, [contenteditable="true"], [contenteditable=""]');
    if (!editable) {
      event.preventDefault();
    }
  });

  window.addEventListener(
    "keydown",
    (event) => {
      const key = event.key.toLowerCase();
      const mod = event.ctrlKey || event.metaKey;
      if (
        event.key === "F12" ||
        (mod && event.shiftKey && (key === "i" || key === "j" || key === "c")) ||
        (mod && key === "u")
      ) {
        event.preventDefault();
        event.stopPropagation();
      }
    },
    true,
  );
}
