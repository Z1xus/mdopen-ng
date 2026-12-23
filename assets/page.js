const theme = document.body.dataset.theme;
if (theme !== "auto") {
  for (const source of document.querySelectorAll("picture > source[media]")) {
    source.media = source.media.replace(
      /\(\s*prefers-color-scheme\s*:\s*(light|dark)\s*\)/gi,
      (_, mode) =>
        mode.toLowerCase() === theme ? "(min-width: 0px)" : "(max-width: 0px)",
    );
  }
}

for (const link of document.querySelectorAll("a.anchor:empty")) {
  const icon = document.createElement("span");
  icon.className = "octicon octicon-link";
  icon.setAttribute("aria-hidden", "true");
  link.append(icon);
}
for (const code of document.querySelectorAll("pre > code")) {
  const lang = code.className.match(/\blanguage-([^\s]+)/)?.[1];
  if (lang && window.hljs) {
    if (hljs.getLanguage(lang)) hljs.highlightElement(code);
    else code.innerHTML = hljs.highlightAuto(code.textContent).value;
  }
  if (!navigator.clipboard) continue;
  const block = document.createElement("div");
  block.className = "highlight-block";
  const button = document.createElement("button");
  button.className = "copy";
  button.ariaLabel = "Copy code";
  button.onclick = async () => {
    await navigator.clipboard.writeText(code.textContent);
    button.dataset.copied = "";
    setTimeout(() => delete button.dataset.copied, 1500);
  };
  const pre = code.parentElement;
  pre.replaceWith(block);
  block.append(pre, button);
}
