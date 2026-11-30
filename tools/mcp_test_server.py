"""Tiny MCP tool server for testing Bot Chat's plug-in tools (stdlib only).

Tools: echo (read-only) returns its text; add_note (changes something) returns "saved: <text>".
Run on stdin/stdout:        py mcp_test_server.py          (Bot Chat starts it itself)
Run as an online server:    py mcp_test_server.py --http 0     (prints the free port it picked)
  POST http://127.0.0.1:<port>/mcp answers with JSON; /mcp?sse=1 answers as an event stream;
  /mcp-auth needs a pretend sign-in first (app registration + PKCE, client c1, code k1, token t1).
"""
import json
import sys

TOOLS = [
    {"name": "echo", "description": "Say the text back.", "annotations": {"readOnlyHint": True},
     "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
    {"name": "add_note", "description": "Save a note.",
     "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}},
]


def handle(msg):
    """The answer to one request, or None for a notification."""
    if "id" not in msg:
        return None
    method, rid = msg.get("method"), msg["id"]
    if method == "initialize":
        return {"jsonrpc": "2.0", "id": rid, "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "test", "version": "1"}}}
    if method == "tools/list":
        return {"jsonrpc": "2.0", "id": rid, "result": {"tools": TOOLS}}
    if method == "tools/call":
        p = msg.get("params", {})
        text = str(p.get("arguments", {}).get("text", ""))
        if p.get("name") == "echo":
            out, err = text, False
        elif p.get("name") == "add_note":
            out, err = "saved: " + text, False
        else:
            out, err = "no such tool", True
        return {"jsonrpc": "2.0", "id": rid, "result": {"content": [{"type": "text", "text": out}], "isError": err}}
    return {"jsonrpc": "2.0", "id": rid, "error": {"code": -32601, "message": "unknown method"}}


def serve_stdio():
    for line in sys.stdin:
        try:
            msg = json.loads(line)
        except ValueError:
            continue
        out = handle(msg)
        if out is not None:
            sys.stdout.write(json.dumps(out) + "\n")
            sys.stdout.flush()


def serve_http(port):
    from http.server import BaseHTTPRequestHandler, HTTPServer

    class H(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def base(self):
            return "http://127.0.0.1:%d" % self.server.server_address[1]

        def send_json(self, obj, status=200):
            body = json.dumps(obj).encode()
            self.send_response(status)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        # A pretend sign-in (OAuth with app registration and PKCE), for testing /mcp-auth.
        def do_GET(self):
            from urllib.parse import urlparse, parse_qs
            u = urlparse(self.path)
            if u.path.startswith("/.well-known/oauth-protected-resource"):
                return self.send_json({"resource": self.base() + "/mcp-auth", "authorization_servers": [self.base()]})
            if u.path == "/.well-known/oauth-authorization-server":
                b = self.base()
                return self.send_json({"issuer": b, "authorization_endpoint": b + "/authorize", "token_endpoint": b + "/token", "registration_endpoint": b + "/register", "code_challenge_methods_supported": ["S256"]})
            if u.path == "/authorize":
                q = parse_qs(u.query)
                ok = q.get("client_id") == ["c1"] and q.get("code_challenge_method") == ["S256"] and q.get("code_challenge")
                self.send_response(302)
                self.send_header("Location", q["redirect_uri"][0] + ("?code=k1&state=" if ok else "?error=invalid_request&state=") + q["state"][0])
                self.end_headers()
                return
            self.send_response(404)
            self.end_headers()

        def do_POST(self):
            raw = self.rfile.read(int(self.headers.get("content-length", 0)))
            if self.path == "/register":
                return self.send_json({"client_id": "c1"}, 201)
            if self.path == "/token":
                form = raw.decode()
                if ("code=k1" in form and "code_verifier=" in form) or "refresh_token=r1" in form:
                    return self.send_json({"access_token": "t1", "refresh_token": "r1", "expires_in": 3600, "token_type": "Bearer"})
                return self.send_json({"error": "invalid_grant"}, 400)
            if self.path.startswith("/mcp-auth") and self.headers.get("authorization") != "Bearer t1":
                self.send_response(401)
                self.send_header("WWW-Authenticate", 'Bearer resource_metadata="%s/.well-known/oauth-protected-resource/mcp-auth"' % self.base())
                self.end_headers()
                return
            msg = json.loads(raw)
            if msg.get("method") != "initialize" and self.headers.get("mcp-session-id") != "s1":
                self.send_response(400)
                self.end_headers()
                return
            out = handle(msg)
            if out is None:
                self.send_response(202)
                self.end_headers()
                return
            sse = "sse=1" in self.path
            body = (("event: message\ndata: " + json.dumps(out) + "\n\n") if sse else json.dumps(out)).encode()
            self.send_response(200)
            self.send_header("content-type", "text/event-stream" if sse else "application/json")
            if msg.get("method") == "initialize":
                self.send_header("Mcp-Session-Id", "s1")
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    srv = HTTPServer(("127.0.0.1", port), H)
    print(srv.server_address[1], flush=True)  # the port (useful with 0 = any free port)
    srv.serve_forever()


if __name__ == "__main__":
    if len(sys.argv) > 2 and sys.argv[1] == "--http":
        serve_http(int(sys.argv[2]))
    else:
        serve_stdio()
