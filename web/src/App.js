import { jsx as _jsx, jsxs as _jsxs } from "react/jsx-runtime";
import { useState } from "react";
export function App() {
    const [messages, setMessages] = useState([]);
    const [input, setInput] = useState("");
    function handleSubmit(e) {
        e.preventDefault();
        const text = input.trim();
        if (!text)
            return;
        setMessages((prev) => [...prev, { role: "user", text }]);
        setInput("");
    }
    return (_jsxs("div", { className: "app", children: [_jsx("div", { className: "pane pane-top", children: _jsx("div", { className: "pane-content", children: _jsx("p", { className: "placeholder", children: "Issue details and tables will appear here." }) }) }), _jsxs("div", { className: "pane pane-bottom", children: [_jsx("div", { className: "chat-messages", children: messages.map((m, i) => (_jsx("div", { className: `message message-${m.role}`, children: m.text }, i))) }), _jsx("form", { className: "chat-input", onSubmit: handleSubmit, children: _jsx("input", { type: "text", value: input, onChange: (e) => setInput(e.target.value), placeholder: "Type a message\u2026", autoFocus: true }) })] })] }));
}
