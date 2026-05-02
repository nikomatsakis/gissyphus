// mynah-ui is a UMD bundle — default import gets the full namespace
import MynahUIExports from "@aws/mynah-ui";
const { MynahUI, ChatItemType } = MynahUIExports;
import { ClientSideConnection, PROTOCOL_VERSION, } from "@agentclientprotocol/sdk";
import { webSocketStream } from "./ws-stream";
const DEBUG = window.GISSYPHUS_DEBUG === true || import.meta.env.DEV;
function dbg(...args) {
    if (DEBUG)
        console.log("[gissyphus]", ...args);
}
function dbgWarn(...args) {
    if (DEBUG)
        console.warn("[gissyphus]", ...args);
}
const TAB_ID = "main";
// --- State ---
let connection = null;
let sessionId = null;
let promptPending = false;
// Stream tracking (following Symposium patterns)
let streamingBody = "";
let currentMessageId = null;
let currentStreamType = null;
const toolCallMessageIds = {}; // toolCallId → messageId
let msgCounter = 0;
function nextId(prefix) {
    return `${prefix}-${++msgCounter}`;
}
/** Ensure there's an active text ANSWER_STREAM. Creates one if needed. */
function ensureTextStream() {
    if (currentStreamType === "text" && currentMessageId)
        return;
    streamingBody = "";
    const id = nextId("text");
    dbg("new text stream:", id, "(prev:", currentStreamType, currentMessageId + ")");
    currentMessageId = id;
    currentStreamType = "text";
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER_STREAM,
        messageId: id,
        body: "",
    });
}
// --- MynahUI ---
// NOTE: never use updateStore({ chatItems }) — it destroys the DOM structure.
// Only use addChatItem / updateLastChatAnswer / updateChatAnswerWithMessageId.
const mynahUI = new MynahUI({
    loadStyles: true,
    rootSelector: "#gissyphus",
    tabs: {
        [TAB_ID]: {
            isSelected: true,
            store: {
                tabTitle: "Gissyphus",
                promptInputPlaceholder: "Ask gissyphus…",
            },
        },
    },
    onChatPrompt(tabId, prompt) {
        if (tabId !== TAB_ID)
            return;
        dbg("onChatPrompt:", prompt.prompt?.slice(0, 80));
        sendPrompt(prompt);
    },
    onInBodyButtonClicked(_tabId, messageId, action) {
        dbg("button clicked:", messageId, action.id);
        const resolve = pendingPermissions.get(messageId);
        if (resolve) {
            pendingPermissions.delete(messageId);
            resolve({ outcome: { outcome: "selected", optionId: action.id } });
        }
        else {
            dbgWarn("no pending permission for messageId:", messageId);
        }
    },
});
// --- ACP Client implementation ---
const pendingPermissions = new Map();
const client = {
    async requestPermission(params) {
        dbg("requestPermission:", params.toolCall.title, "options:", params.options.length);
        const msgId = nextId("perm");
        const buttons = params.options.map((opt) => ({
            id: opt.optionId,
            text: opt.name,
            status: (opt.kind.startsWith("allow") ? "success" : "error"),
            keepCardAfterClick: false,
        }));
        mynahUI.addChatItem(TAB_ID, {
            type: ChatItemType.ANSWER,
            messageId: msgId,
            body: `**Permission requested:** ${params.toolCall.title ?? "Tool call"}`,
            buttons,
        });
        currentMessageId = null;
        currentStreamType = null;
        return new Promise((resolve) => {
            pendingPermissions.set(msgId, resolve);
        });
    },
    async sessionUpdate(params) {
        const update = params.update;
        dbg("sessionUpdate:", update.sessionUpdate);
        switch (update.sessionUpdate) {
            case "agent_message_chunk":
                if (update.content.type === "text") {
                    ensureTextStream();
                    streamingBody += update.content.text;
                    mynahUI.updateLastChatAnswer(TAB_ID, {
                        body: streamingBody,
                    });
                }
                break;
            case "tool_call": {
                const tc = update;
                dbg("tool_call:", tc.toolCallId, tc.title, tc.status);
                const existing = toolCallMessageIds[tc.toolCallId];
                if (existing) {
                    mynahUI.updateChatAnswerWithMessageId(TAB_ID, existing, {
                        body: `🔧 \`${tc.title}\` — ${tc.status ?? "pending"}`,
                        status: toolStatus(tc.status),
                    });
                }
                else {
                    const id = nextId("tool");
                    toolCallMessageIds[tc.toolCallId] = id;
                    currentMessageId = id;
                    currentStreamType = "tool";
                    mynahUI.addChatItem(TAB_ID, {
                        type: ChatItemType.ANSWER_STREAM,
                        messageId: id,
                        body: `🔧 \`${tc.title}\` — ${tc.status ?? "pending"}`,
                        status: toolStatus(tc.status),
                    });
                }
                break;
            }
            case "tool_call_update": {
                const tcu = update;
                dbg("tool_call_update:", tcu.toolCallId, tcu.status);
                const id = toolCallMessageIds[tcu.toolCallId];
                if (id) {
                    mynahUI.updateChatAnswerWithMessageId(TAB_ID, id, {
                        body: `🔧 \`${tcu.title ?? "Tool"}\` — ${tcu.status ?? "running"}`,
                        status: toolStatus(tcu.status),
                    });
                }
                else {
                    dbgWarn("tool_call_update for unknown toolCallId:", tcu.toolCallId);
                }
                break;
            }
            default:
                dbg("unhandled sessionUpdate:", update.sessionUpdate);
        }
    },
};
function toolStatus(s) {
    switch (s) {
        case "completed":
            return "success";
        case "failed":
            return "error";
        case "running":
        case "in_progress":
            return "info";
        default:
            return undefined;
    }
}
// --- Connect ---
async function connect() {
    dbg("connecting...");
    const wsUrl = `ws://${window.location.host}/ws`;
    const ws = new WebSocket(wsUrl);
    await new Promise((resolve, reject) => {
        ws.addEventListener("open", () => {
            dbg("WebSocket open");
            resolve();
        });
        ws.addEventListener("error", (e) => {
            console.error("[gissyphus] WebSocket error:", e);
            reject(new Error("WebSocket failed"));
        });
    });
    const stream = webSocketStream(ws);
    connection = new ClientSideConnection(() => client, stream);
    dbg("initializing ACP...");
    const initResult = await connection.initialize({
        protocolVersion: PROTOCOL_VERSION,
        clientCapabilities: {},
    });
    dbg("initialized, protocol v" + initResult.protocolVersion);
    const sessionResult = await connection.newSession({
        cwd: ".",
        mcpServers: [],
    });
    sessionId = sessionResult.sessionId;
    dbg("session:", sessionId);
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER,
        body: `Connected (protocol v${initResult.protocolVersion}). How can I help?`,
    });
}
async function sendPrompt(prompt) {
    if (!connection || !sessionId || promptPending) {
        dbgWarn("sendPrompt blocked:", { connection: !!connection, sessionId, promptPending });
        return;
    }
    promptPending = true;
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.PROMPT,
        body: prompt.prompt ?? "",
    });
    streamingBody = "";
    const id = nextId("text");
    currentMessageId = id;
    currentStreamType = "text";
    dbg("sendPrompt: stream", id);
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER_STREAM,
        messageId: id,
        body: "",
    });
    try {
        const result = await connection.prompt({
            sessionId,
            prompt: [{ type: "text", text: prompt.prompt ?? "" }],
        });
        dbg("prompt done:", result.stopReason);
        if (currentMessageId) {
            mynahUI.endMessageStream(TAB_ID, currentMessageId, {
                body: result.stopReason === "cancelled" ? "*Cancelled*" : undefined,
            });
        }
    }
    catch (err) {
        console.error("[gissyphus] prompt error:", err);
        mynahUI.addChatItem(TAB_ID, {
            type: ChatItemType.ANSWER,
            status: "error",
            body: `Error: ${err}`,
        });
    }
    finally {
        currentMessageId = null;
        currentStreamType = null;
        promptPending = false;
    }
}
connect().catch((err) => {
    console.error("[gissyphus] connect() failed:", err);
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER,
        status: "error",
        body: `Failed to connect: ${err.message}. Is \`gissyphus serve\` running?`,
    });
});
