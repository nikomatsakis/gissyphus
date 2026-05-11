// Parent page entry point — WebSocket owner, message router, content pane renderer
const DEBUG = window.GISSYPHUS_DEBUG === true || import.meta.env.DEV;
function dbg(...args) {
    if (DEBUG)
        console.log("[main]", ...args);
}
// --- Content pane ---
const contentPane = document.getElementById("content-pane");
function clearContentPane() {
    contentPane.innerHTML = "";
    dbg("content pane cleared");
}
function escapeHtml(s) {
    const div = document.createElement("div");
    div.textContent = s;
    return div.innerHTML;
}
function renderContentCard(data) {
    const card = document.createElement("div");
    card.className = "content-card";
    const header = document.createElement("div");
    header.className = "content-card-header";
    header.innerHTML = `<a href="${escapeHtml(data.url)}" target="_blank" rel="noopener">${escapeHtml(data.content_type)} by @${escapeHtml(data.author)} ↗</a>`;
    // Mark as read button
    if (data.scope) {
        const btn = document.createElement("button");
        btn.className = "mark-read-btn";
        btn.textContent = "Mark as read";
        btn.addEventListener("click", () => {
            chatIframe.contentWindow.postMessage({
                type: "inject-prompt",
                text: `<mark-as-read>\n  <scope>${data.scope}</scope>\n</mark-as-read>`,
            }, "*");
            btn.disabled = true;
            btn.textContent = "Marked ✓";
        });
        header.appendChild(btn);
    }
    const body = document.createElement("div");
    body.className = "content-card-body";
    body.textContent = data.body;
    card.appendChild(header);
    card.appendChild(body);
    contentPane.appendChild(card);
    card.scrollIntoView({ behavior: "smooth", block: "end" });
    dbg("rendered content card:", data.content_type, "by", data.author);
}
// --- Iframes ---
const chatIframe = document.getElementById("chat-iframe");
const overviewIframe = document.getElementById("overview-iframe");
// --- WebSocket + message routing ---
async function start() {
    dbg("opening WebSocket...");
    const wsUrl = `ws://${window.location.host}/ws`;
    const ws = new WebSocket(wsUrl);
    await new Promise((resolve, reject) => {
        ws.addEventListener("open", () => { dbg("WebSocket open"); resolve(); });
        ws.addEventListener("error", () => reject(new Error("WebSocket failed")));
    });
    // Wait for chat iframe to signal ready
    await new Promise((resolve) => {
        window.addEventListener("message", function handler(e) {
            if (e.data?.type === "chat-ready") {
                window.removeEventListener("message", handler);
                dbg("chat iframe ready");
                resolve();
            }
        });
    });
    // Server → route to chat iframe or handle locally
    ws.addEventListener("message", (e) => {
        let msg;
        try {
            msg = JSON.parse(e.data);
        }
        catch {
            return;
        }
        // Intercept _gissyphus/* notifications
        if (msg.method?.startsWith("_gissyphus/")) {
            dbg("intercepted:", msg.method);
            switch (msg.method) {
                case "_gissyphus/present-content":
                    renderContentCard(msg.params);
                    break;
                case "_gissyphus/clear-display":
                    clearContentPane();
                    break;
                default:
                    dbg("unhandled _gissyphus notification:", msg.method);
            }
            // After agent presents content, refresh overview (notes may have changed)
            overviewIframe.contentWindow?.postMessage({ type: "refresh-overview" }, "*");
            return;
        }
        // Everything else → forward to chat iframe
        chatIframe.contentWindow.postMessage({ type: "acp-to-iframe", msg }, "*");
    });
    // Listen for messages from both iframes
    window.addEventListener("message", (e) => {
        // Chat iframe → forward to server
        if (e.data?.type === "acp-from-iframe") {
            ws.send(JSON.stringify(e.data.msg));
            return;
        }
        // Overview iframe → scope selection → send as structured prompt to chat
        if (e.data?.type === "scope-selected") {
            const scope = e.data.scope;
            dbg("scope selected:", scope);
            // Clear the detail pane
            clearContentPane();
            // Send a structured prompt to the agent via the chat iframe
            chatIframe.contentWindow.postMessage({
                type: "inject-prompt",
                text: `<scope-selection>\n  <scope>${scope}</scope>\n</scope-selection>`,
            }, "*");
        }
    });
    dbg("bridge active");
}
start().catch((err) => {
    console.error("[main] start() failed:", err);
    contentPane.textContent = `Failed to connect: ${err.message}`;
});
export {};
