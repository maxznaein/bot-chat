// Clicking the Bot Chat button (or Alt+B) opens the side panel.
function setup() {
  chrome.sidePanel.setPanelBehavior({ openPanelOnActionClick: true }).catch(() => {});
  // Ollama (AI on this PC) only answers web pages it knows. Requests from Bot Chat's own panel
  // (not from any website tab: tabId -1) go without the "origin" line so Ollama answers them.
  chrome.declarativeNetRequest.updateSessionRules({
    removeRuleIds: [1],
    addRules: [{
      id: 1, priority: 1,
      action: { type: "modifyHeaders", requestHeaders: [{ header: "origin", operation: "remove" }] },
      condition: { urlFilter: "|http://localhost:11434/", tabIds: [-1], resourceTypes: ["xmlhttprequest"] }
    }, {
      id: 2, priority: 1,
      action: { type: "modifyHeaders", requestHeaders: [{ header: "origin", operation: "remove" }] },
      condition: { urlFilter: "|http://127.0.0.1:11434/", tabIds: [-1], resourceTypes: ["xmlhttprequest"] }
    }]
  }).catch(() => {});
}
chrome.runtime.onInstalled.addListener(setup);
chrome.runtime.onStartup.addListener(setup);
setup();
