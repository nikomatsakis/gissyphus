/**
 * Creates an ACP Stream from a browser WebSocket.
 * Each WS message is one JSON-RPC message (no ndjson framing needed).
 */
export function webSocketStream(ws) {
    const readable = new ReadableStream({
        start(controller) {
            ws.addEventListener("message", (e) => {
                try {
                    controller.enqueue(JSON.parse(e.data));
                }
                catch (err) {
                    console.error("Failed to parse WS message:", err);
                }
            });
            ws.addEventListener("close", () => controller.close());
            ws.addEventListener("error", () => controller.close());
        },
    });
    const writable = new WritableStream({
        write(msg) {
            ws.send(JSON.stringify(msg));
        },
    });
    return { readable, writable };
}
