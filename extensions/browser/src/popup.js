const CONTENT_HOST_ORIGINS = ["http://*/*", "https://*/*"];
const api = globalThis.browser || globalThis.chrome;

const versionPill = document.getElementById("version-pill");
const connDot = document.getElementById("conn-dot");
const connLabel = document.getElementById("conn-label");
const connHint = document.getElementById("conn-hint");
const reconnectBtn = document.getElementById("reconnect-btn");
const focusBadge = document.getElementById("focus-badge");
const focusDetail = document.getElementById("focus-detail");
const permState = document.getElementById("perm-state");
const permBtn = document.getElementById("perm-btn");

let currentPermissionGranted = false;

function sendRuntimeMessage(payload) {
  return new Promise((resolve) => {
    try {
      const maybePromise = api.runtime.sendMessage(payload, (response) => {
        resolve(response || null);
      });
      if (maybePromise && typeof maybePromise.then === "function") {
        maybePromise.then(resolve).catch(() => resolve(null));
      }
    } catch {
      resolve(null);
    }
  });
}

function renderStatus(status) {
  if (!status) {
    connDot.dataset.state = "disconnected";
    connLabel.textContent = "Unavailable";
    connHint.textContent = "Extension background worker is idle";
    return;
  }

  if (status.version && versionPill) {
    versionPill.textContent = `v${status.version}`;
  }

  if (status.connected) {
    connDot.dataset.state = "connected";
    connLabel.textContent = "Connected to Flash";
    connHint.textContent = "Native messaging host active";
  } else if (status.connecting) {
    connDot.dataset.state = "connecting";
    connLabel.textContent = "Connecting…";
    connHint.textContent = "Reaching app.flashlauncher.browser";
  } else {
    connDot.dataset.state = "disconnected";
    connLabel.textContent = "Disconnected";
    connHint.textContent = "Open Flash and install the native host";
  }

  const focus = status.focus || { active: false, mode: "block", domainCount: 0, ruleCount: 0 };
  focusBadge.dataset.active = focus.active ? "true" : "false";
  if (focus.active) {
    const modeLabel = focus.mode === "allow" ? "Allowlist" : "Block";
    focusBadge.textContent = `${modeLabel} Active`;
    focusDetail.textContent =
      focus.mode === "allow"
        ? `${focus.domainCount} allowed ${focus.domainCount === 1 ? "site" : "sites"}`
        : `${focus.domainCount} blocked ${focus.domainCount === 1 ? "site" : "sites"}`;
  } else {
    focusBadge.textContent = "Idle";
    focusDetail.textContent = "No active Focus rules";
  }

  currentPermissionGranted = Boolean(status.hasContentPermission);
  permState.textContent = currentPermissionGranted ? "Granted" : "Not granted";
  permBtn.textContent = currentPermissionGranted ? "Revoke Access" : "Grant Access";
  permBtn.dataset.granted = currentPermissionGranted ? "true" : "false";
}

async function refreshStatus() {
  const status = await sendRuntimeMessage({ type: "popup_get_status" });
  renderStatus(status);
}

reconnectBtn?.addEventListener("click", async () => {
  reconnectBtn.disabled = true;
  try {
    const status = await sendRuntimeMessage({ type: "popup_reconnect" });
    renderStatus(status);
  } finally {
    reconnectBtn.disabled = false;
  }
});

permBtn?.addEventListener("click", async () => {
  if (!api?.permissions) {
    return;
  }
  permBtn.disabled = true;
  try {
    if (currentPermissionGranted) {
      await api.permissions.remove({ origins: CONTENT_HOST_ORIGINS });
    } else {
      await api.permissions.request({ origins: CONTENT_HOST_ORIGINS });
    }
    await refreshStatus();
  } finally {
    permBtn.disabled = false;
  }
});

void refreshStatus();
