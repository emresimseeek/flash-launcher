import { normalizeDomain } from "./protocol.js";

function renderBlockedPage() {
  const params = new URLSearchParams(window.location.search);
  const rawDomain = params.get("domain") || "";
  const mode = params.get("mode") === "allow" ? "allow" : "block";
  const domain = normalizeDomain(rawDomain);

  const badgeEl = document.getElementById("mode-badge");
  const subtitleEl = document.getElementById("blocked-subtitle");
  const domainBoxEl = document.getElementById("domain-box");
  const domainValueEl = document.getElementById("domain-value");
  const backButton = document.getElementById("back-button");

  if (badgeEl) {
    badgeEl.textContent = mode === "allow" ? "Allowlist Mode" : "Block Mode";
  }

  if (subtitleEl) {
    subtitleEl.textContent =
      mode === "allow"
        ? "Only sites on your Focus allowlist are reachable while this Flash Focus session is active."
        : "Stay on track. This site is paused while your Flash Focus session is active.";
  }

  if (domain && domainBoxEl && domainValueEl) {
    domainValueEl.textContent = domain;
    domainBoxEl.hidden = false;
  }

  if (backButton) {
    backButton.addEventListener("click", () => {
      if (window.history.length > 1) {
        window.history.back();
      } else {
        window.close();
      }
    });
  }
}

renderBlockedPage();
